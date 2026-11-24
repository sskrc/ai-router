# gVisor (runsc) は LXD のコンテナの中で、今の run_code の制限と一緒に動くか (2026-11-07)

> 2026-11-15: この調査から出た修正 (方針 [chat-product-split-2026-11-07.md](../../plan/done/chat-product-split-2026-11-07.md) の K1・K2・I1 など) は入ったので、`done/` に移した。方針の残り (V1) は [chat-product-split-remaining-2026-11-15.md](../../plan/done/chat-product-split-remaining-2026-11-15.md) が持つ。

方針 [chat-product-split-2026-11-07.md](../../plan/done/chat-product-split-2026-11-07.md) の段 K1 の試し。方針は、`run_code` の隔離の層を gVisor にすると決めた。その元の調査 [code-sandbox-oss-2026-11-07.md](code-sandbox-oss-2026-11-07.md) は、「gVisor が LXD のコンテナの中で動くか」を確かめていないことに挙げていた。

この文書は事実だけを書く。どうするかは方針が持つ。

## 1. 分かったこと

- **動いた。** `ai-router-dev` の中で、Docker のランタイムを `runsc` にして、今の制限 (`--network none`・`--read-only`・tmpfs・`--user 65534:65534`・`--cap-drop ALL`・資源の上限) を全部付けたまま、Python のコードが動いた。LXD のコンテナの設定は変えていない。
- **今の試験が通った。** Docker の既定のランタイムを `runsc` にして、`harness` の `code_sandbox_tests` (入れ物を実際に起こす 8 件を含む 20 件) を流すと、全部通った (§5)。
- **起動の遅れは無い。** `print` だけの実行は、runc で中央値 176 ms、runsc で 157 ms。日本語の図を描く実行は、runc 874 ms に対して runsc 1,205 ms で、0.33 秒遅い (§4)。
- **runc と振る舞いが違うところが 2 つある (§6)。** `--pids-limit` を超える `fork` で、入れ物が丸ごと落ちる (終了コード 2、stderr は空)。標準出力への 64 KiB を超える 1 回の書き込みが途中で切れ、今のイメージの `PYTHONUNBUFFERED=1` の下では、残りが黙って捨てられる。

## 2. 試した場所

| 項目 | 値 |
| --- | --- |
| ホスト | カーネル 7.0.0-43-generic。LXD 5.21.9 LTS (snap) |
| コンテナ | `ai-router-dev` (Ubuntu 26.04.1 LTS、12 CPU、`/dev/kvm` は無い) |
| LXD の設定 | `security.nesting=true`・`security.syscalls.intercept.mknod=true`・`security.syscalls.intercept.setxattr=true`。どれもインストーラ (`setup/host/40-lxd.sh`) が付けたもので、この試しでは変えていない。`limits.memory`・`limits.cpu` は付いていない |
| Docker | docker-ce 29.9.3・containerd.io 2.4.2・docker-buildx-plugin 0.38.1。cgroup v2・cgroup のドライバは systemd・ストレージは overlayfs |
| gVisor | runsc 20261102.0 (`runsc version release-20261102.0`、spec 1.2.1)。platform は systrap |
| イメージ | `deploy/code-sandbox` (HEAD 882d60d) から作った `rag-code-sandbox:1` (686 MB、id 5750bca69966)。ビルドは 31 秒 |

試しの前は、`ai-router-dev` に Docker も gVisor も入っていなかった。

## 3. 入れ方

コンテナの中で、root で行った。Docker は、RAG-System のインストーラ (`setup/container/10-packages.sh` の `install_docker`) と同じ取り方にした。

```sh
# Docker の apt の鍵。主鍵の指紋は 9DC858229FC7DD38854AE2D88D81803C0EBFCD88 (RAG-System のインストーラの固定値と同じ)
curl -fsSL https://download.docker.com/linux/ubuntu/gpg -o /tmp/docker.asc
install -m 0644 /tmp/docker.asc /etc/apt/keyrings/docker.asc
echo "deb [arch=amd64 signed-by=/etc/apt/keyrings/docker.asc] https://download.docker.com/linux/ubuntu resolute stable" \
  > /etc/apt/sources.list.d/docker.list
apt-get update && apt-get install -y docker-ce docker-ce-cli containerd.io docker-buildx-plugin
systemctl enable --now docker

# gVisor の apt の鍵。指紋は 6F1DF85E3A71C24918E727D56FC6D554E32BD943 (uid: The gVisor Authors <gvisor-bot@google.com>)
curl -fsSL https://gvisor.dev/archive.key | gpg --dearmor > /usr/share/keyrings/gvisor-archive-keyring.gpg
echo "deb [arch=amd64 signed-by=/usr/share/keyrings/gvisor-archive-keyring.gpg] https://storage.googleapis.com/gvisor/releases release main" \
  > /etc/apt/sources.list.d/gvisor.list
apt-get update && apt-get install -y runsc
runsc install            # /etc/docker/daemon.json の runtimes に runsc (/usr/bin/runsc) を足す
systemctl restart docker

# イメージ。/opt/ai-router はホストのリポジトリで、root はそこに書かない。写しから作る
cp -r /opt/ai-router/deploy/code-sandbox /root/k1/ && cd /root/k1/code-sandbox
docker build -t rag-code-sandbox:1 .
```

`runsc install` の後の `daemon.json` は、`runtimes` に `runsc` の 1 行があるだけで、既定のランタイムは runc のままである。

## 4. 試し方と結果

### 試し方

`harness/src/code_sandbox.rs` の `run_python` と同じことをするシェルの台本で、ランタイムだけを替えて流した。台本と試しのコードは、コンテナの `/root/k1/probe/` にある (リポジトリには入れていない)。

- 作業場所: `/tmp/rag-code-<id>/workspace` (親は 0700) に、`size=<128 MiB+コードと入力>,nr_inodes=<1024+入力の数+1>,mode=0700,uid=65534,gid=65534` で `nosuid,nodev,noexec` の tmpfs を張り、コードを `__main__.py` (0644) で置く。
- 起動: 次の `docker run`。`--runtime` のほかは、`run_python` が付けるものと同じで、数は `SandboxConfig` の既定の値である。

```sh
docker run --rm --runtime=runsc \
  --name rag-code-<id> --label rag-system.run-code=1 \
  --network none --read-only --user 65534:65534 \
  --cap-drop ALL --security-opt no-new-privileges \
  --pids-limit 128 --memory 1024m --memory-swap 1024m --cpus 1.0 \
  --tmpfs /tmp:rw,noexec,nosuid,size=64m \
  --log-driver none \
  --env HOME=/tmp --env MPLCONFIGDIR=/tmp/matplotlib \
  --volume /tmp/rag-code-<id>/workspace:/workspace --workdir /workspace \
  rag-code-sandbox:1 python3 /workspace/__main__.py
```

時間は、`docker run` の起動から終わりまでを測った。

### 起動の遅れ

| 中身 | runc | runsc |
| --- | --- | --- |
| `print('ok')` だけ (交互に 8 回ずつ) | 169〜201 ms、中央値 176 ms | 150〜181 ms、中央値 157 ms |
| 日本語の図 (5 回ずつ。下の「図」) | 828〜895 ms、中央値 874 ms | 1,194〜1,221 ms、中央値 1,205 ms |
| 　うち `import matplotlib.pyplot` (フォントのキャッシュを tmpfs に作る分を含む) | 0.50〜0.57 秒 | 0.75〜0.81 秒 |
| 　うち `savefig` | 0.093〜0.098 秒 | 0.17〜0.23 秒 |

入れ物 1 つあたりの、ホストの cgroup の量 (`time.sleep` で待っている Python): runc は `pids.current` 1・`memory.current` 3 MB、runsc は 28・12 MB。runsc の中身は `exe` 1・`gvisor_sentry` 4・`runsc-fd-parkin` 1 のプロセスだった。

### 数値計算 (numpy 2.3.4・pandas 2.3.3)

2 回ずつ流した。結果の値 (チェックサム) は、runc と runsc で全部同じだった。

| 計算 | runc | runsc |
| --- | --- | --- |
| `import numpy, pandas` | 0.33〜0.37 秒 | 0.58 秒 |
| 1500×1500 の行列の積 | 0.44 秒 | 0.12〜0.13 秒 |
| 1500×1500 の `eigvalsh` | 1.21〜1.41 秒 | 0.29 秒 |
| 2^22 点の FFT | 0.23〜0.27 秒 | 0.38〜0.41 秒 |
| 1500 元の `solve` | 0.05 秒 | 0.08〜0.09 秒 |
| 200 万行の `groupby().mean()` | 0.02 秒 | 0.04〜0.05 秒 |
| 純粋な Python のループ (1e7 回) | 0.66〜0.70 秒 | 0.69 秒 |
| 小さいファイル 300 個の作成・stat・削除 (`/tmp`) | 0.009 秒 | 0.014〜0.028 秒 |
| 同じこと (`/workspace`) | 0.008 秒 | 0.037〜0.066 秒 |
| 全体 (`docker run` の起動から) | 3.2〜3.6 秒 | 2.7 秒 |

行列の積と `eigvalsh` が runc で遅いのは、中から見える CPU の数の違いである。runc の中の `os.cpu_count()` は 12 (ホストの数) で、`--cpus 1.0` の枠に OpenBLAS のスレッドが 12 本並ぶ。runc に `OPENBLAS_NUM_THREADS=1` を渡すと、行列の積は 0.113 秒・`eigvalsh` は 0.182 秒になった。runsc の中の `os.cpu_count()` は 2 だった (`--cpus` が 0.5・1.0・2.0 で 2、4.0 で 4)。

### 図 (matplotlib 3.10.7 の日本語)

棒グラフに、題・軸の名前・目盛りを日本語で書き、`グラフ.png` に保存した。

- どちらも、`findfont` は `/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc` を返し、stderr にフォントの警告は出なかった。
- 出来た PNG (640×471、18,948 バイト) は、runc と runsc で 1 バイトも違わなかった (sha256 `4eb52a23c2099330ab234dc0010485c7c529fbb97052b6622c3c52b3f1b1360c`)。画像を開いて、日本語が豆腐にならずに描かれているのを目で見た。

### ネットワーク

どの試しも、runc と runsc で同じ結果だった。

| 試し | 結果 |
| --- | --- |
| TCP で 1.1.1.1:53 | `ENETUNREACH` (101) |
| TCP で LXD のブリッジのゲートウェイ (10.172.186.1) | `ENETUNREACH` |
| TCP で 127.0.0.1:8700 | `ECONNREFUSED`。入れ物自身のループバックで、ホストのものには届かない |
| DNS (`getaddrinfo('example.com')`) | `EAI_AGAIN` |
| UDP で 1.1.1.1:53 | `ENETUNREACH` |
| raw のソケット・packet のソケット | `EPERM` |
| 見えるインタフェース | `lo` だけ |

### 作業場所の外への書き込み

| 試し | runc | runsc |
| --- | --- | --- |
| `/workspace/../escaped.txt`・`/etc/x`・`/usr/lib/x`・`/x`・`/proc/sys/kernel/hostname` への書き込み | 5 つとも `EROFS` | 5 つとも `EACCES` |
| `/etc/shadow` を読む | `EACCES` | `EACCES` |
| `setuid(0)`・`chown(…, 0, 0)`・文字デバイスの `mknod` | `EPERM` | `EPERM` |
| `/tmp`・`/workspace` に写した `/bin/true` を実行する (`noexec`) | `EACCES` | `EACCES` |
| `/workspace` にホストのファイルを指すシンボリックリンクを作る | 作れる。ホスト側にはリンクとして残る | 同じ |
| `/workspace` に FIFO を作る | 作れる。ホスト側にも FIFO が見える | 作れる。ホスト側には何も無い |

中から見た自分は、どちらも uid・gid 65534、`CapInh`〜`CapAmb` が全部 0、`NoNewPrivs: 1` だった。`Seccomp` の欄は runc で 2、runsc の中では 0 (§6)。

### 上限

| 試し | runc | runsc |
| --- | --- | --- |
| 作業場所の大きさ (`workspace_mb` を 2 にし、3 MiB の入力を置いて 8 MiB を書く) | `ENOSPC`。書けたのは 2,093,056 バイトで、入力の 3 MiB は数に入らない | 同じ |
| 作業場所のファイルの数 (`nr_inodes`) | 1,023 個を作り、次で `ENOSPC` | 同じ |
| `/tmp` (64 MiB) に 100 MiB を書く | `ENOSPC`。書けたのは 66,060,288 バイト | 同じ |
| メモリ (64 MiB ずつ確保する) | 960 MiB の後に殺される (終了コード 137) | 同じ |
| CPU (busy なプロセス 4 つ) | cgroup の `cpu.max` は `100000 100000`。3 秒の間の CPU 時間は 2,997 ms | `cpu.max` は同じ。CPU 時間は 3,015 ms |
| 終わらない実行を `docker rm --force` で消す | 60 ms で消え、終了コード 137。入れ物は残らない | 67 ms で消え、終了コード 137。入れ物も sentry・gofer のプロセスも残らない |
| stdout に 1,001 バイトの行を 5 万行 (約 50 MB)、stderr に 1 回で 5,005,000 バイト | stdout 50,050,014 バイト・stderr 5,005,014 バイトが届く。1.0 秒 | stdout は全部届く。stderr は 65,550 バイトしか届かない (§6)。1.6〜2.1 秒 |
| スレッドを 300 本 | 127 本が起き、次で `can't start new thread` | 300 本とも起きる |
| `fork` を 300 回 | 127 回が通り、次で `EAGAIN` | 49 回が通り、次で入れ物ごと落ちる (§6) |
| `subprocess` で 20 個 | 動く | 動く |

## 5. 今の試験を runsc で流した

`apps/backend-rs/harness` の試験のバイナリ (HEAD 882d60d の木から、ホストで 19:28 にビルドされていた `ai_harness-ed97f0a9b68e84ea`。`harness/`・`core/` に未コミットの変更は無かった) をコンテナに写し、root で `ai_harness_tests code_sandbox --test-threads=1` を流した。コードは何も変えていない。

| Docker の既定のランタイム | 結果 |
| --- | --- |
| runc (`runsc install` のままの `daemon.json`) | 20 件が通り、1 件は無視 (`under_a_closed_umask`。別の試験がこれを流す)。8.30 秒。`skipped` は出ない |
| runsc (`daemon.json` に `"default-runtime": "runsc"` を足して docker を再起動) | 同じく 20 件が通る。9.25 秒。`skipped` は出ない |

runsc で流している間、0.2 秒ごとに `docker inspect -f '{{.HostConfig.Runtime}}'` で、ラベル `rag-system.run-code=1` の入れ物を見た。見えた 4 つの入れ物 (短い実行は、0.2 秒の間に消えて見えない) は、どれも `runsc` だった。試しの後、`daemon.json` は `runsc install` のままの形 (既定は runc) に戻した。

## 6. runc と違うところ

### `--pids-limit` を超える `fork` で、入れ物ごと落ちる

- runsc では、`--pids-limit` が数えるのは、ホストの cgroup の中のタスク (sentry のスレッド・systrap の stub のプロセス) である。Python が `sleep` で待っているだけで 28 を使う。
- 中のスレッドは数に入らない。300 本のスレッドが起きた。
- 中の `fork` は、1 回ごとにホストの stub のプロセスを作る。`--pids-limit 128` では、49 回の `fork` が通った後、次の `fork` で stub が作れなくなり、sentry が panic して入れ物が終わる。終了コードは 2 で、stdout はそこまでの分だけ、stderr は空である。runc なら、`fork` が `EAGAIN` を返し、コードはそれを捕まえて続けられる。
- runsc の boot のログ (`--debug` で取った) には、次の行があった。

  ```
  handlePtraceSyscallRequest failed: unable to create a stub process: creating stub process: resource temporarily unavailable
  panic: Unknown syscall 56 error: createStub: failed to get clone
  ```

### 標準出力への大きな 1 回の書き込みが、64 KiB で切れる

- runsc では、標準出力・標準エラー (Docker が渡すもの。中から見てブロックするモード) への 1 回の `write` が、65,536 バイトで短く返る。`os.write(1, 1_000_000 バイト)` は 65536 を返した。runc では 1,000,000 を返す。
- 今のイメージは `PYTHONUNBUFFERED=1` を付けている (`deploy/code-sandbox/Dockerfile`)。このとき `sys.stdout.buffer` は `FileIO` で、`TextIOWrapper` は短く返った分の残りを書き直さない。`sys.stdout.write` に 1,000,000 文字を渡すと 1,000,000 を返すが、届くのは 65,536 バイトだけで、残りは黙って捨てられる。
- `--env PYTHONUNBUFFERED=` (空にすると、Python は付いていないものとして扱う) で同じことをすると、`sys.stdout.buffer` は `BufferedWriter` になり、1,000,000 バイトが全部届いた。
- `print` の 1 回が 64 KiB を超えないかぎり、何も失われない。§4 の 50 MB の stdout は、1,001 バイトずつ書いたので全部届いた。
- `code_sandbox_tests` の `a_real_run_that_floods_its_output_comes_back_with_the_end` は runsc でも通る。この試験が見るのは、残した末尾が切り詰められていることと、最後の行 (`END OF STDERR`、別の小さい書き込み) があることだけである。

### そのほかの違い

- 作業場所の外への書き込みが返すエラーが、`EROFS` でなく `EACCES` になる。`code_sandbox_tests` の `a_real_run_computes_and_draws` は、`escape blocked` の文字だけを見るので、どちらでも通る。
- 作業場所に作った FIFO は、sentry の中だけにあり、ホストの tmpfs には現れない。シンボリックリンクと普通のファイルは、ホストの tmpfs に現れる。
- 中から見えるメモリの量 (`/proc/meminfo` の `MemTotal`) は `--memory` の値 (1,048,576 kB) で、CPU の数は `--cpus` から決まる (最小 2)。runc では、どちらもホストの値が見える。
- Docker の AppArmor のプロファイル (`docker-default`) は、runsc が使わない (ログ: `AppArmor profile "docker-default" is being ignored`)。Docker の seccomp のプロファイルも、中のプロセスには掛からない (`--oci-seccomp` が false。中の `Seccomp` の欄は 0)。sentry 自身は、ホストの上で runsc の seccomp のフィルタの下で動く。
- runsc の既定の設定 (ログの `config.go`): `--platform systrap`・`--file-access exclusive`・`--file-access-mounts shared`・`--directfs true`・`--overlay2 root:self`・`--network sandbox`・`--cpu-num-from-quota true`・`--rootless false`・`--ignore-cgroups false`。
- ログの警告のうち、LXD の中であることに関わりそうなもの:
  - `Seccomp user-space notification mechanism isn't supported by the kernel (available since Linux 5.0).` (ホストのカーネルは 7.0 である)
  - `Cannot clone children directly into cgroup "…docker-<id>.scope": CLONE_INTO_CGROUP cannot be used with systemd cgroup "docker-<id>.scope". Joining it instead. This slows down gVisor startup and checkpoint/restore.`
  - `*** SECCOMP WARNING: host filesystem enabled: syscall filters less restrictive!` (directfs が有効なため)
  - ほかに、`--allow-suid` が無効で SUID・SGID のビットは無視する、という警告と、ホストの `transparent_hugepage`・`vm.max_map_count` が推奨の値でない、という警告が出た。

## 7. 試しの後の ai-router-dev

- docker-ce と runsc が入っている。`daemon.json` は `runsc install` のままの形で、既定のランタイムは runc。`runsc` は `--runtime=runsc` で選べる。
- イメージは `rag-code-sandbox:1` だけを残した。試しに使った `hello-world`・`busybox` は消した。
- 試しの台本は `/root/k1/probe/`、イメージの元の写しは `/root/k1/code-sandbox/` にある。
- 張ったままの作業場所の tmpfs と、残った入れ物は無い。
- LXD のコンテナの設定は変えていない。

## 8. 確かめていないこと

- 本番のコンテナ (`ai-router`) と、`ai-chat-dev` での動き。
- 入れ物を同時に複数動かしたとき (`concurrent` が 2 以上)。
- 入れ物を起こすのが root でない利用者 (方針の仲立ち) のとき。
- aarch64 の機械。
- systrap 以外の platform (KVM はこのコンテナに無い)。
- 長く動かしたときの安定 (この日の試しは、合わせて数十回の起動だけ)。

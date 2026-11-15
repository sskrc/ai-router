# run_code の隔離を gVisor と仲立ちにした (段 K2、2026-11-08)

★ の段。読むだけの子のレビュー (実機での再現つき) の指摘 1〜8 を直してからコミットした (下の「レビューで直したこと」)。

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §1 の「run_code (コードの実行)」と K2 の行 (G5 の注記: `sweep_containers`・`sweep_run_directories` を誰も呼んでいない)。事実は [gvisor-in-lxd-2026-11-07.md](../research/done/gvisor-in-lxd-2026-11-07.md) (K1) と [code-sandbox-oss-2026-11-07.md](../research/done/code-sandbox-oss-2026-11-07.md)。名前は [chat-product-split-g5-2026-11-08.md](chat-product-split-g5-2026-11-08.md) のもの (`ai-chat.run-code=1`・`ai-chat-code-`・`ai-chat-code-sandbox:1`)。

## 何をしたか

- 新しいクレート `chat/apps/backend-rs/sandbox-broker` (`ai-chat-sandbox-broker`、実行ファイル `ai_chat_sandbox_broker`) を足し、チャットの workspace の members にした。チャットの中で docker を呼ぶのはこのクレートだけ。
  - いつも入る半分: ソケットの上の言葉 (`wire`) と、それを頼む側 (`client`)。ハーネスが読む。
  - 機能 `broker` (既定で入る) の半分: 仲立ちそのもの (`broker`・`config`・`docker`・`workspace`) と実行ファイル。ハーネスは `default-features = false` で読むので、チャットサーバーの実行ファイルに docker を呼ぶコードは入らない (release の `ai_chat` に `--runtime`・`no-new-privileges` の文字が 0、仲立ちの実行ファイルに 1)。
  - 機能 `test-support`: 試験の仲立ち (`Broker::for_tests`) を作れる。その実行は試験の名前 (`wire::TEST_RUNS`) を持つ。ハーネスは試験 (`[dev-dependencies]`) でだけ読む。
  - AI-Router のクレートにも、チャットのクレートにも頼らない (root で動くので、何でできているかを小さく保つ。試験 `the_broker_builds_on_no_crate_of_the_chats_or_ai_routers`)。
- ハーネスの `code_sandbox.rs` を、仲立ちに頼む側にした。残したのは、道具の層の上限 (`SandboxGate`: 全体・利用者・トークン、SR-27・RS-21)・モデルに見せる流れの切り方 (`clamp_stream`)・出力の型と MIME。docker を呼ぶコード・作業場所の tmpfs・出力の取り込み・掃除・`preflight` は仲立ちへ移した (`workspace.rs`・`docker.rs`・`broker.rs`。中身は前のまま、下の「変えたこと」を除く)。`SandboxLimits` の `image` は `broker` (仲立ちのソケット) になった。
- ハーネスの `run_code.rs`: 入力の名前 (`unique_name`) を、仲立ちが受ける名前にした。`__main__.py` (コードのファイル) は使用済みとして数え、`-2` を足すときは 128 バイトに収まるよう幹を文字の切れ目で縮め、拡張子は残す (16 バイトを超える拡張子は幹の一部として扱う)。前は `__main__.py` という名前の入力があると、仲立ちが実行全体を断った。
- チャットサーバー: `[harness.sandbox]` の `image` を消し、`broker` (既定 `/run/ai-chat-sandbox-broker.sock`、平らな絶対パス) を足した。`[turns] code_sandbox` が入っているときだけ、30 秒ごとに仲立ちに「走らせられるか」を聞く (`Turns::watch_sandbox`)。最後の答えが「はい」のときだけ `run_code` を出す (`Turns::runs_code` → `TurnSettings::code_sandbox_enabled`。ターンと `/v1/capabilities` が同じものを読む)。答えが変わったときだけログに出す。
- 像 (`chat/deploy/code-sandbox/Dockerfile`): `PYTHONUNBUFFERED=1` をやめ、`sitecustomize.py` で標準出力を行ごとのバッファにした (下の「64 KiB を超える 1 回の書き込み」)。名前は `ai-chat-code-sandbox:1` のまま。注釈に、中の `timeout` が効く範囲と `/dev/shm` を書いた。
- 仲立ちのユニットと設定の雛形 `chat/deploy/sandbox-broker/` (`ai-chat-sandbox-broker.socket`・`ai-chat-sandbox-broker.service`・`sandbox-broker.toml`)。I1 がそのまま置く。
- `chat/README.md`: 木に `sandbox-broker` (クレートと雛形) を足し、`run_code` の段落を仲立ちの形に書き直した。組み込みツールの 4 段の表の「機械」に、仲立ちの答えを書いた。「組む・試す」に、入れ物を起こす試験が試験の名前を使うことを書いた。
- 方針: K2 の行に ✅ と `Accept=no` の理由を書き、I1・I2・V1 の行に K2 の注記を書いた。

## 設計

### 前提: 仲立ちが破られれば root と同じ

仲立ちは root で動き、docker の socket を持つ。docker の socket は root と同じなので、仲立ちを乗っ取られれば、ユニットの封じ込めにかかわらず root と同じことができる。実際の守りは 2 つ:

- 要求の型が小さい: 決まった少ない欄だけで、上限は何かをする前に `[max]` と比べる。
- `docker run` の引数は全部仲立ちが決める。

ユニットの封じ込め (下の「作業場所と、仲立ちのマウントの名前空間」) が狭めるのは、仲立ちの不具合でできることで、docker を通してできることではない。

### 仲立ちの形: systemd のソケットで起こす 1 つのプロセス (`Accept=no`)

`ai-chat-sandbox-broker.socket` (`/run/ai-chat-sandbox-broker.sock`) が `ai-chat-sandbox-broker.service` を起こし、仲立ちは記述子 3 を受け取る。受け取る前に、それが待ち受け中の Unix のストリームの socket かを確かめ (`SO_DOMAIN` が `AF_UNIX`・`SO_TYPE` が `SOCK_STREAM`・`SO_ACCEPTCONN`)、違えば起動を断る。環境変数 `LISTEN_FDS` は読まない。

方針の §1 は「変換の仲立ち (`convert_broker`) と同じ形」と書く。

- 同じにしたこと: systemd のソケットで起こす・決まった形の要求だけを受ける・相手を `SO_PEERCRED` で確かめてから 1 バイトも読まない。
- 違うこと: `Accept=no` (つなぎごとのユニットでなく 1 つのプロセス) にした。理由は 3 つ (方針の K2 の行にも書いた):
  - 機械の上で同時に動く入れ物の数を、仲立ちが自分で数える (`concurrent`)。つなぎごとのプロセスでは、数を共有するものが別に要る。
  - 掃除が「いま走っている実行」を知っている必要がある (走っている入れ物と作業場所を消さない)。
  - 起動のときと周期の掃除を、同じプロセスが持つ。

`convert_broker` がつなぎごとにユニットを分けるのは、変換器 (ffmpeg・soffice) がつなぎごとのプロセスの中で動き、互いを見えなくするため (SD-62)。ここでは信用しないコードは gVisor の入れ物の中で動き、仲立ちのプロセスはバイトを運ぶだけなので、その理由は当たらない。

### 要求の型 (`wire.rs`)

1 つのつなぎで 1 つの問い。長さ (4 バイト、little-endian) と JSON の枠のあとに、枠が言った長さのバイトが続く (64 KiB を超える枠は読まない)。

| 問い | 中身 |
| --- | --- |
| `{"ask": "status"}` | 走らせられるか: docker が答える・docker が runtime `runsc` を知っていて `--oci-seccomp` を渡す・像がある。答えは `Status {ready, problem}`。5 秒は前の答えを使う (チャットサーバーは 30 秒ごとに聞き、1 回の答えで docker に 3 回聞く) |
| `{"ask": "run", "limits": …, "code_bytes": n, "inputs": [{"name", "bytes"}]}` | コード (1 MiB まで) と入力 (64 個まで、名前は平らなファイル名) のバイトが続く。答えは `Ran` (終了コード・時間切れ・stdout と stderr の末尾 (それぞれ 32,000 バイトまで)・出力の名前と長さ) か `Refused {reason}` |

`limits` は `timeout_seconds`・`memory_mb`・`cpu_millis`・`pids`・`tmpfs_mb`・`workspace_mb`・`output_files`・`output_bytes` だけ。要求の型は全部、知らない言葉を断る: 構造体は `deny_unknown_fields`、`Request` も同じで、Status は欄の無い構造体の変種 `Status {}` にした (単位の変種は、タグの後ろに何が付いていても受けてしまう)。像・旗・マウント・パスを書いた要求は「要求でない」と断る。チャットサーバーが言えるのは、コード・入力・この上限だけ。頼む側 (`client::read_ran`) も、答えを読む前に確かめる: 出力の名前が平らなファイル名か・数とバイトが頼んだ上限の中か・流れの末尾が保つ長さの中か。外れた答えは丸ごと断る。

### 認証

- ソケットはグループ `ai-chat-sandbox-clients` の 0660 (`SocketUser=root`)。
- 仲立ちは、つないだ相手の uid (`SO_PEERCRED`) を、設定の `clients` (利用者の名前。起動のときに uid に引き、無い名前なら起動を断る) と比べる。無ければ、要求を読む前に `Refused` を返して閉じる。

### 上限

- 要求の各上限は、仲立ちの設定 `[max]` を超えると断る。
  - 少なすぎるもの (メモリ 64 MiB・タスク 16・CPU 0.01 未満、時間 0、作業場所 0) も断る。
  - 理由は欄の名前を言う (`memory_mb 65536 is not within 64 to 2048 (the broker's [max])`)。チャットサーバーの `[harness.sandbox]` が仲立ちより大きいと、全部の実行が断られ、どの数かが見える。切り詰めて通すことはしない。
- 入力は、数・長さの合計 (`[max] input_bytes`)・名前を見る。名前は `wire::plain_name` (`safe_file_name` を通しても変わらない名前で、`__main__.py` でない) で、重なりも断る。
- 機械の上の入れ物は `concurrent` まで。
  - 同じ数だけが、入力を持って場所を待てる (60 秒)。それを超えるつなぎは、入力を読まずにすぐ断る (`the broker is full: …`)。
  - 本文を送らない頼み手も、本文を待つ間は待つ数に入る。`concurrent = 2` で 2 つが本文を送らなければ、3 つ目は断られる (試験 `past_its_places_a_run_is_refused_at_once`)。
  - 入力を読むのは待つ前 (待っている間に相手が切ったことを見るため)。待つつなぎの数を絞るので、持つバイトは `2 × concurrent × (input_bytes + 1 MiB)` まで。
  - 開いているつなぎは 64 まで。65 個目は答えずに閉じる。
- 場所を取ったあと、実行を始める前に Status を見直す (5 秒の覚え)。docker に runsc・`--oci-seccomp`・像のどれかが無ければ、チャットサーバーが前に何を聞いていても断る。
- 既定の `[max]`: 時間 600 秒・メモリ 2048 MiB・CPU 2.0・タスク 256・`/tmp` 256 MiB・作業場所 1024 MiB・出力 32 個と 64 MiB・入力 64 MiB。チャットサーバーの既定 (30・1024・1.0・128・64・128・8・8 MiB・32 MiB) は、どれもその中 (試験 `the_broker_is_asked_the_deployments_limits`)。

### 決まった `docker run` (`docker.rs` の `run_args`)

前の `--network none`・`--read-only`・`--user 65534:65534`・`--cap-drop ALL`・`--security-opt no-new-privileges`・`--memory`/`--memory-swap`・`--cpus`・`--tmpfs /tmp`・`--log-driver none`・`--rm` に、次を足した。

| 足したもの | なぜ |
| --- | --- |
| `--runtime runsc` | gVisor。docker が知らなければ docker が断る (exit 125) ので、runc に落ちる道は無い (dev の docker で確かめた) |
| `--pull never` | 像が無いときに、同じ名前の像をレジストリから取ってこない |
| `--ulimit nproc=<pids>` と `--pids-limit <pids×3+64>` | 下の「タスクの数」 |
| `timeout --signal=KILL <時間+15> python3 /workspace/__main__.py` | ただ回り続けるだけのコードを、仲立ちが落ちていても時間で終わらせる (下の「仲立ちが落ちたとき」の限り) |
| `--tmpfs` に `nodev` を明示 | docker の既定に頼らない |

書ける場所は、作業場所と `/tmp` のほかに docker の `/dev/shm` (既定の 64 MiB、読み書きできる) がある。

#### docker の seccomp を gVisor の中にも効かせる (`--oci-seccomp`)

gVisor (runsc) の既定では、docker の seccomp のプロファイルは中のコードに掛からない (K1 の §6)。dev で確かめた:

- 掛からないとき: コードは自分のユーザーの名前空間とマウントの名前空間を作れ、その中で tmpfs と proc をマウントできる。gVisor の核の中で閉じているが、守りを 1 層失っている。
- runsc に `--oci-seccomp` を渡すと: 中の `Seccomp:` は 2 になり、`unshare` (ユーザー・マウントの名前空間) は EPERM、`mount` は EPERM、`dmesg` も断られる。

そこで、`--oci-seccomp` を**必須**にした。

- 仲立ちの Status は、`docker info` の runtime `runsc` に `runtimeArgs` の `--oci-seccomp` が無ければ「いいえ」と答える (理由は `seccomp` と言う。`docker::runtime_problem`)。チャットサーバーはその答えで `run_code` を出さない。
- 仲立ちは実行の前にも Status を見て、無ければ断る。
- docker に渡させるのは `runsc install -- --oci-seccomp` (I1)。

#### gVisor の落とし穴 (K1 の §6) の扱い

- **タスクの数。**
  - gVisor では `--pids-limit` がホストの側のタスク (gVisor の核 26 と、コードのプロセス 1 つにつき 2) を数え、超えると入れ物ごと落ちる (exit 2・stderr は空)。
  - K2 で測った: gVisor の核はコードを `RLIMIT_NPROC` で抑え、プロセスとスレッドを runc の `--pids-limit` と同じに数える (`nproc=32` で 31 回目の次の `fork` が `EAGAIN`、スレッドは 127 本目の次で `can't start new thread`。どちらもコードは続く)。
  - そこで、要求の `pids` をコードの `nproc` にし、ホストの `--pids-limit` をその上 (`pids×3+64`) にした。`nproc=128` で 127 回 `fork` したときのホストのタスクは 284 で、上限は 448。
  - runc なら `RLIMIT_NPROC` は利用者ごとにホスト全体で数えるが、ここは gVisor だけ。
- **64 KiB を超える 1 回の書き込み。**
  - gVisor はパイプへの書き込みを 64 KiB で切って返し、`PYTHONUNBUFFERED=1` の標準出力は残りを黙って捨てる。
  - 像の `PYTHONUNBUFFERED=1` をやめ、`sitecustomize.py` で `sys.stdout.reconfigure(line_buffering=True)` にした。バッファのある標準出力 (`BufferedWriter`) は残りを書き直す (1,000,000 文字の 1 回の書き込みの最後まで届く)。
  - 行ごとにしたのは、時間切れで止めた実行でも、それまでに print した行が届くようにするため (試験 `a_real_run_is_cut_off_at_the_timeout` が見る)。標準エラーは Python 3.9 から行ごと。
- **`--rootless`・`--ignore-cgroups`・`--network=none` (runsc の旗)。** 使わない。docker の runtime として `runsc` を使い (渡すのは `--oci-seccomp` だけ)、ネットワークは docker の `--network none` で切る (中は `lo` だけ)。cgroup は効く (メモリ・CPU・タスク)。

#### runtime の名前: `runsc install` の `runsc`

docker 23 からは、設定なしで containerd の shim を名前で使える (`--runtime io.containerd.runsc.v1`)。これも dev で試した。入れ物は動くが、標準出力も標準エラーも docker に届かない (`docker logs` も空。`print` だけで終了コードは 128)。この shim は runsc の旗を docker から受け取れない (`--oci-seccomp` も渡せない)。

そこで、K1 と同じく `runsc install` が `daemon.json` に書く名前 `runsc` にした。I1 は `runsc install -- --oci-seccomp` のあと `systemctl reload docker` にする。docker は reload で runtime の表を読み直し、走っている入れ物は止まらない。restart にすると、`PartOf=docker.service` の SearXNG ごと止まる。

#### `runsc` を直に呼ばない理由

仲立ちが OCI の束を作って `runsc run` を呼べば、docker の socket は実行のときにも要らなくなる。採らなかった理由:

- 像の展開と OCI の設定 (マウント・cgroup・rlimit・像の環境変数の写し) を、仲立ちが自分で持つことになる。
- K1 が確かめた形 (docker の runtime) から離れる。方針の §5 の表も「Docker と gVisor」。

複数の機械で動かすことになり OpenSandbox を見直すとき (方針の §1) に、一緒に見る。

### 作業場所と、仲立ちのマウントの名前空間

作業場所は前と同じ、大きさの上限つきの tmpfs (`nosuid,nodev,noexec`、持ち主 65534 の 0700)。置き場は仲立ちの `runs_dir` (既定 `/run/ai-chat-sandbox`、ユニットの `RuntimeDirectory`、root の 0700、再起動をまたいで残す)。前の `/tmp` (誰でも入れる場所の下の 0700) より閉じている。

**仲立ちのユニットにマウントの名前空間を持たせない。**

- 仲立ちが張った tmpfs を入れ物に bind するのは docker の daemon で、daemon は機械のマウントを見る。仲立ちの名前空間の中に張ると、daemon には空のディレクトリに見える。
- そこで、名前空間を作る指定 (`ProtectSystem=`・`PrivateTmp=`・`ReadOnlyPaths=`・`PrivateDevices=` ほか) は書かない。
- `PrivateNetwork=` も書かない。dev で、雛形と同じ指定に `PrivateNetwork=yes` を足した一時のユニットは、PID 1 と違うマウントの名前空間を持った (`mnt:[4026535330]`、PID 1 は `mnt:[4026533433]`)。足さないユニットは、PID 1 と同じマウントとネットワークの名前空間だった。
- 試験 `the_units_say_what_the_broker_goes_by` が、これらの指定が無いことを見る。

封じ込めは、名前空間を作らない指定で行う: 権限 (`CapabilityBoundingSet=CAP_SYS_ADMIN CAP_DAC_OVERRIDE`)・`NoNewPrivileges`・`RestrictAddressFamilies=AF_UNIX`・`IPAddressDeny=any`・`RestrictNamespaces`・`MemoryDenyWriteExecute`・`SystemCallArchitectures=native` ほか。

- `CAP_DAC_READ_SEARCH` は外した。`CAP_DAC_OVERRIDE` があれば、65534 のファイル (0600) を読むことも、0700 のディレクトリを見ることもできる。足すのは `open_by_handle_at` だけ。dev で、権限をこの 2 つにした root で、ハーネスの入れ物の試験 25 件が通った (出力を 0600 にする試験を含む)。
- `SystemCallFilter=` は入れない (docker のクライアントも、このユニットの下で動く)。
- `systemd-analyze security` は 5.1 (MEDIUM)。この数は `PrivateMounts=` を ✓ と数えているが、実際はこのユニットはマウントを張る。

### 掃除

- 仲立ちが起動のときと `sweep_seconds` (既定 300 秒) ごとに `Broker::sweep` を呼ぶ。
  - 入れ物: `docker ps --all --filter label=ai-chat.run-code=1` に出た名前のうち、`ai-chat-code-` で始まり、いま走っている実行のものでないものを `docker rm --force`。
  - 作業場所: `runs_dir` の `ai-chat-code-` で始まる、root の持ち物のディレクトリのうち、いま走っている実行のものでないもの。マウントを外してから消す。
  - 「走っている」は、実行が作業場所と入れ物を作る前に登録し、両方が消えてから外す。掃除は 1 つずつ、見つけたときに聞く (一覧を撮ってから比べると、間に始まった実行のものを消す)。
- 実行が終わったとき: `docker run` のクライアントが終わったら (`--rm` で入れ物を持っていくはず)、その後でも入れ物の削除を必ず呼ぶ (無ければ消えたと数える)。クライアントが `--rm` の削除を待たずに終わった・殺されたときも、場所と作業場所を返す前に入れ物が消える (試験 `a_run_whose_docker_client_dies_takes_its_container_with_it`)。
- チャットサーバーが落ちたとき・ターンが止められたとき: つなぎが切れる (頼む側は自分の側を閉じる) と、仲立ちはその実行の入れ物をすぐ止めて消し、そのあとでつなぎを閉じる。頼む側の場所 (`SandboxSlot`) は、仲立ちが閉じるまで返らない (`client::run` の `Held`)。前の「入れ物が消えてから場所を返す」(SR-27) と同じ。
- 仲立ちが止められたとき (SIGTERM): 新しいつなぎを受けず、場所を待つ実行には答えずに閉じ、走っている実行の入れ物を止めて消してから終わる (60 秒待つ)。
- **仲立ちが落ちたとき。** 受け皿は、次に仲立ちが起きたときの掃除。起きるきっかけは 3 つ:
  - `Restart=on-failure` (5 秒)。
  - チャットサーバーの 30 秒ごとの Status (ソケットが仲立ちを起こす)。
  - 機械の起動 (ユニットは enable)。
- 入れ物の中の `timeout` は、ただ回り続けるだけのコードの受け皿にとどまる。**悪意のあるコードには効かない:** gVisor は PID 1 への SIGSTOP を中からでも届けるので、コードが PID 1 (`timeout`) を止めれば、止まった `timeout` は何も殺さない。dev で再現した: 3 秒の `timeout` の入れ物で PID 1 を SIGSTOP すると、12 秒後も `running` だった (レビュー役は、仲立ちと docker のクライアントを SIGKILL して 26 秒後も `Up` を見た)。
- 試験の仲立ち (`Broker::for_tests`) は、試験の名前 (ラベル `ai-chat-test.run-code=1`・接頭辞 `ai-chat-test-code-`) で入れ物と作業場所を作り、掃除する。
  - チャットの名前とはラベルの鍵が違い、接頭辞も互いの頭にならない。動いている仲立ちのある機械の root で `cargo test` を流しても、互いの入れ物を消さない。
  - 掃除の試験は、チャットの名前の入れ物が残ることも見る。
  - 本物の名前を見る試験 (一覧の引数・作業場所の掃除・G5 の番人) は、本物の名前のまま。

### 仲立ちが無い機械

`run_code` を**出さない** (C3 の `Turns::confines_children` と同じ流儀: 呼べば必ず失敗する道具は出さない)。

- チャットサーバーは、仲立ちに聞いた答えで出し分ける。次のどれでも「いいえ」: ソケットが無い・仲立ちが答えない・docker が無い・gVisor が無い・`--oci-seccomp` が無い・像が無い。
- 答えは 30 秒ごとに聞き直すので、運用者が像を作れば、再起動なしで出るようになる。
- 出した後で仲立ちが答えなくなったら、その実行は「仲立ちに繋がりません」と道具の誤りを返す。
- **docker を直に呼ぶ道は残していない** (番人)。

### 設定

- チャットサーバー (`/etc/ai-chat/ai-chat.toml`): `[harness.sandbox] broker` と、実行が頼む上限 (今の欄のまま)。環境変数は読まない。
  - **像の名前は消した。** 像は仲立ちの定数 (`wire::IMAGE`) で、設定にも要求にも無い。`image` を書いた古い設定は、知らない鍵として起動を断る (移行のコードは書かない)。
- 仲立ち (`/etc/ai-chat/sandbox-broker.toml`、root の): `clients`・`runs_dir`・`concurrent`・`sweep_seconds`・`[max]`。知らない鍵・範囲の外は起動を断る。環境変数は読まない。

## 番人

- `only_the_sandbox_broker_reaches_docker` (ハーネスの `guards.rs`、新):
  - 仲立ちのクレートのほかは、製品のコードと文字列 (注釈と試験を除く) で、docker・runsc・containerd・podman の実行ファイルの名前・`docker.sock`・`containerd.sock`・`DOCKER_HOST` を名指さない。
  - ほかのクレートは、仲立ちのクレートを `[dependencies]` で `default-features = false` でだけ読む (機能 `broker` を持ち込まない。試験の `[dev-dependencies]` は除く)。
  - 見つけるべきもの・見つけないものの見本つき。
  - 見ないもの (V1 に送った): 組み立てた名前・設定から来る名前・`[target.*.dependencies]`。
- `a_program_is_started_through_the_converter`: 例外から `code_sandbox.rs` を外した (残りは `mcp.rs` の `setpriv` だけ)。
- `a_static_that_changes_is_the_process_s_and_listed`: `ACTIVE` を外した (走っている実行は仲立ちの状態になった)。
- `the_sandboxs_names_are_neither_ai_routers_nor_rag_systems`・`the_sweep_at_the_start_…`: 仲立ちのクレートの名前 (`wire::CONTAINER_LABEL`・`RUN_PREFIX`・`IMAGE`) と掃除 (`workspace::sweep_run_directories`) を読む。`chat_members` は `sandbox-broker` を要る名前に足した。
- 仲立ちのクレートの試験:
  - 要求の型が知らない言葉を断る (Status の後ろの言葉も)。上限は欄ごとに見る。
  - `docker run` の引数 (旗ごとに 1 回、像の後はコマンドだけ、ゆるめる旗が無い)・掃除の一覧の引数・試験の名前がチャットの名前と離れていること。
  - runtime と `--oci-seccomp` の確かめ。
  - ユニットと設定の雛形が定数と同じであること (名前空間を作る指定が無い・権限は 2 つだけ、を含む)。
  - AI-Router とチャットのクレートに頼らない。

## 試験の件数

| | 前 | 後 |
| --- | --- | --- |
| base | 75 | 75 |
| harness | 229 (+1 ignored) | 236 (+0 ignored) |
| host-contract | 21 | 21 |
| server | 221 | 222 |
| sandbox-broker (新) | — | 27 (+1 ignored) |

ハーネスから仲立ちへ移した試験は 5 (+ignored 1): 起動のときの作業場所の掃除・流れの末尾の読み取り・取り込みがリンクをたどらない・作業場所の大きさ・umask 0077 の写し。

ハーネスに足した試験は 11 と番人 1:

- 入れ物を起こすもの:
  - `a_real_run_is_under_gvisor` (`/proc/version` だけを見る。`dmesg` は seccomp が断る)
  - `a_real_run_makes_no_namespace_and_mounts_nothing` (`Seccomp: 2`、ユーザー・マウントの名前空間の `unshare` と、tmpfs・proc の `mount` が EPERM)
  - `a_real_run_reaches_nothing_of_the_host`
  - `a_real_run_that_forks_past_its_tasks_is_told_so`
  - `a_fork_bomb_costs_its_container_alone`
  - `a_real_run_writes_more_than_64_kib_at_once`
  - `a_run_whose_docker_client_dies_takes_its_container_with_it`
- 入れ物を起こさないもの: `the_broker_is_asked_the_deployments_limits`・`without_a_broker_a_run_says_so`・`the_broker_holds_the_settings_to_its_maxima`・`an_inputs_name_is_one_the_broker_takes`。

サーバーに足したのは 1 (`run_code_is_offered_only_while_the_broker_says_a_run_can_start`)。

仲立ちのクレートの 27 のうち、レビューで足したのは 11:

- リンクと FIFO を読まない・root でしか読めないファイルへのリンクを root でも読まない・リンクや既にあるファイルの上に書かない・ほかの利用者の作業場所を掃除しない (root)。
- `--oci-seccomp` の確かめ・Status が「いいえ」の機械で実行を断る。
- 場所が埋まると、すぐ断る (本文を送らない頼み手 2 つの場合も)・止めると待つ実行を放して `drained` になる・`REQUEST_WAIT`/`BODY_WAIT`・つなぎ 64 の縛り。
- 頼む側が答えの名前と数とバイトを確かめる。

入れ物を起こす試験と root の試験は、root・docker・runtime `runsc` (`--oci-seccomp` つき)・像のどれかが無ければ `skipped: <理由>` で戻る (ホストの `cargo test` では戻る)。

- `a_run_dropped_midway_takes_its_container_with_it` は締めた: 実行の時間を 300 秒にし、場所が 30 秒以内に返ることを見る。前は 30 秒の時間切れの後でも 60 秒の待ちで通り、止めずに時間切れまで走らせる誤りを見逃した。
- `a_real_run_cannot_export_a_host_file_through_a_symlink` は、出力を 0600 にして、仲立ちが中身を読めることも見る。

## 確かめたこと

ホスト (`chat/apps/backend-rs`、重いコマンドは flock と `systemd-run --scope -p MemoryMax=9G`):

- `cargo test --workspace --locked --all-features --no-fail-fast`: base 75・sandbox-broker 27 (+1 ignored)・server 222・harness 236・host-contract 21、失敗 0。
- `cargo clippy --workspace --all-targets --all-features --no-deps --locked -- -D warnings`: 警告 0。
- クレートごとの feature なしの `cargo check -p …` (5 つ) と、`cargo check -p ai-chat-sandbox-broker --no-default-features` (頼む側の半分だけ)。
- `cargo build -p ai-chat-server --release --locked` と `-p ai-chat-sandbox-broker --release`。サーバーだけで作った `ai_chat` に、docker の旗の文字が無い。
- `cd apps/backend-rs && cargo check --workspace --locked --all-targets`・`scripts/check-pack-crates.sh`・`python3 -m unittest discover -s scripts/tests` (24)・`python3 -P scripts/check-doc-links.py`・`python3 -P scripts/check-code-doc-refs.py`。

`ai-router-dev` (root):

- **gVisor**: dev は K1 の後に作り直されていて、gVisor が無かった。gVisor の apt (鍵の指紋 `6F1DF85E3A71C24918E727D56FC6D554E32BD943`、K1 と同じ) から `runsc` (release-20261102.0) を入れた。`runsc install` はしていない。
- **自分の docker**: 機械の docker の設定を変えずに `runsc` を使うため、`unshare -m -n` の中で、自分の containerd と dockerd を立てた。
  - データ・ソケット・設定は `/root/k2/private` の下。`daemon.json` は `runsc` を `runtimeArgs: ["--oci-seccomp"]` つきで登録し、ブリッジは無し。
  - その名前空間の中だけで、`/run/docker.sock` をそれのソケットに重ねた。
  - 像はこのリポジトリの `chat/deploy/code-sandbox` から機械の docker で作り、`docker save` で写した。
- **レビュー役の事実の再現**:
  - `--oci-seccomp` が無いとき: 中で `Seccomp: 0`。`unshare(CLONE_NEWUSER|CLONE_NEWNS)` が通り、tmpfs と proc の `mount` が 0 を返した。
  - あるとき: `Seccomp: 2`、`unshare` は EPERM、`dmesg` は EPERM。
  - 3 秒の `timeout` の入れ物で、中から PID 1 を SIGSTOP すると、12 秒後も `running`。
- **試験**: 直した後、ハーネスの `code_sandbox` の試験 25 件 (入れ物を起こす 14 件を含む) と、仲立ちの試験 25 件 (ホストのパスを読む 2 件を除いた) を、`--oci-seccomp` つきで root で 3 回流した。全部通り、`skipped` は仲立ちの `a_run_is_refused_where_no_run_can_start` (docker が走らせられる機械では見えない) の 1 つだけ。終わった後に、ラベルの入れ物・作業場所・マウントは残らない。
  - 中から: カーネルは `4.19.0-gvisor`・uid 65534・`CapEff` 0・`Seccomp: 2`。
  - ネットワーク: `1.1.1.1:53`・`10.0.0.1:80`・`127.0.0.1:8710` に繋がらず、名前は引けず、インタフェースは `lo` だけ。
  - 見えないもの: `/run/docker.sock`・`/var/run/docker.sock`・containerd のソケット・仲立ちのソケット。`/proc` の数字のディレクトリは 4 以下 (ホストのプロセスは見えない)。
  - 断られるもの: `/etc/shadow`・`setuid(0)`・`/etc`・`/usr/lib`・`/var/tmp` (像の中で 1777) への書き込み・`chown`・`mknod`・名前空間を作る `unshare`・`mount` (tmpfs と proc)。
  - 作業場所の外 (`/workspace/..`) に書けない。作業場所のシンボリックリンク (`/etc/hostname`・`/etc/shadow`) は出力として戻らない。0600 の出力は戻る。
  - 上限: 作業場所 2 MiB に 8 MiB は `ENOSPC` (入力 3 MiB は数えない)。時間 5 秒で止まる。
  - `pids=32` で `fork` は `EAGAIN` (errno 11)、スレッドは `can't start new thread` で、コードは続いて終了コード 0。fork 爆弾は時間切れで終わり、入れ物は残らない。
  - 流れ: stdout 50 MB と stderr 5 MB は末尾だけが戻る。1 回 1,000,000 文字の書き込みは最後 (`BIG-END`) まで届く。
  - 止める: ターンを止めると (future を落とす)、入れ物は数秒で消え、場所はその後で返る。`docker run` のクライアントを SIGKILL すると、答えは時間切れでない終わり方で返り、入れ物は残らない。
- **権限を 2 つにして**: `setpriv --bounding-set -all,+sys_admin,+dac_override --inh-caps -all` (`CapEff` は `cap_dac_override,cap_sys_admin`) の root で、ハーネスの `code_sandbox` の 25 件が通った。
- **仲立ちの実行ファイル** (release。レビューの前と後の版で 1 回ずつ、同じ結果。`systemd-socket-activate` で記述子 3 を渡した。同じ自分の docker で、後の版は `--oci-seccomp` つき):
  - 起動の前に置いたもの (ラベルつきの入れ物 1 つ・マウントしたままの作業場所 1 つ) を起動のときの掃除が消し、ラベルの違う入れ物は残した。
  - `clients` に無い利用者 (`ai-convert`) は `uid 992 may not ask the sandbox broker`。ある利用者 (`ai-mcp`) の status は `ready`。
  - 日本語の図と CSV と入力の JSON の実行は exit 0 で、出力が 2 つ戻った。上限を超える要求と `image` の欄を書いた要求は断られた。
  - 走っている実行の間に SIGTERM を送ると、入れ物 (runtime `runsc`) が消え、頼む側のつなぎが閉じ、何も残らなかった。
- **ユニットの封じ込め**:
  - `systemd-run --socket-property=ListenStream=…` で、雛形の service と同じ指定の一時のユニットとして起こし、機械の docker (`runsc` を知らない) に向けた。
  - レビューの前: status は `docker has no runtime "runsc"`、実行は docker の `unknown or invalid runtime name: runsc` で exit 125 (runc に落ちない)。
  - レビューの後 (権限 2 つ): status は `… (runsc install -- --oci-seccomp)`。仲立ちは PID 1 と同じマウントとネットワークの名前空間で、`CapBnd` は 2 つ。
  - 一時のユニットは止めて消した。
- 雛形のユニット 2 つは `systemd-analyze verify` を通る (実行ファイルが `/usr/local/bin` に無いことだけを言う)。

### dev で起きたこと (直した)

最初に自分の dockerd を立てたとき、ネットワークの名前空間を分けず (`unshare -m` だけ)、`daemon.json` に `"bridge": "none"` を書いていた。

- その dockerd が、機械の docker の既定のブリッジ `docker0` を消した (同じネットワークの名前空間だったため)。
- SearXNG は自分のネットワーク (`ai-searxng`) なので止まらなかった。既定のブリッジを使う `docker build` は失敗した。
- `docker0` を同じ形 (`172.17.0.1/16`・MTU 1500・up) で作り直した。既定のブリッジの入れ物が動くこと、nftables と iptables の `docker0` の規則 (5 つずつ) が残っていることを確かめた。
- 以後の自分の dockerd は `unshare -n` の中で立てた。docker は再起動していない。

### 片付け

- 消したもの: `runsc` の package (と `/etc/containerd/runsc.toml`)・gVisor の apt の源と鍵と一覧・像 `ai-chat-code-sandbox:1`・作ったときの build cache・`/root/k2` (自分の containerd と dockerd のデータ・台本・試験の実行ファイル)・レビュー役が見つけた `/tmp/ai-chat-k2-*` (変異で落ちた試験の残りの、空の `runs`)。
- 後に確かめたこと:
  - `ip -br link`・docker の入れ物と像と build cache・`docker`・`containerd`・`ai-router`・`ai-searxng` の状態は、2 回目の始めに撮ったものと同じ。SearXNG は 200。containerd の名前空間は `moby` と `moby_history` だけ。
  - `nft list ruleset` の指紋は一致しなかった。始めに撮った指紋が数え (28 の `counter`) を含んでいて、その値は時間で動くため (例: `docker0` の masquerade の 42 packets は、この回に像を作ったときの外への取得)。数えを除いた形 (`nft -s list ruleset`) では、表と chain は docker と AI-Router (`ai_loopback_guard`・`ai_own_*`・`ai_guard_*`) のものだけ、`docker0` の規則は 5 つ (1 回目に見た数と同じ)、試験や `/root/k2` のものは無い。次に比べるための、数えを除いた指紋は `378a9a7b…4acc`。
- 触らずに残したもの: `/run/containerd/runsc/moby/{.shim-rootfs-cleanup,null-netns}` (17:21)。機械の containerd で `io.containerd.runsc.v1` を試したときの shim の残りと見られる。機械の containerd の状態なので触っていない。
- 台本は scratchpad に残した (`private-docker.sh`・`run-tests.sh`・`broker-check.sh`・`unit-check*.sh`・`client.py`・`probe-review.sh`・`caps.sh`・`mutate*.py`)。

## 変異

戻すたびに `touch` してから流した。

### レビューの前の 25 個 (全部落ちた)

| 変異 | 落ちた試験 |
| --- | --- |
| `--network none` を `bridge` に | `the_run_holds_the_fixed_restrictions` |
| `--read-only` を外す | 同上。dev で `a_real_run_reaches_nothing_of_the_host` (`/var/tmp` に書けた) |
| `SO_PEERCRED` の確かめを外す | `only_the_clients_are_answered` |
| 上限を `[max]` と比べずに通す | `a_run_past_the_maxima_is_refused_whatever_it_sends`・ハーネスの `the_broker_holds_the_settings_to_its_maxima` |
| `RunRequest` の `deny_unknown_fields` を外す | `the_wire_carries_what_it_knows_and_nothing_else` |
| 像を定数でなく別の名前に | `the_run_holds_the_fixed_restrictions` |
| 掃除の一覧のラベルを替える・絞りを `status=created` に | `the_sweep_lists_the_chats_label_alone` |
| 掃除が名前の接頭辞を見ない・走っている実行を見ない | dev で `the_sweep_removes_only_the_containers_runs_left` |
| 作業場所の掃除が `-code-` を含む名前を全部取る | `the_sweep_at_the_start_leaves_the_other_sandboxes_run_directories_alone` |
| ハーネスが、仲立ちが無いとき docker を直に呼ぶ | `only_the_sandbox_broker_reaches_docker`・`a_program_is_started_through_the_converter` |
| ハーネスが仲立ちの機能 `broker` を読む | `only_the_sandbox_broker_reaches_docker` |
| `--runtime runsc` を外す | `the_run_holds_the_fixed_restrictions`。dev で `a_real_run_is_under_gvisor` |
| `--ulimit nproc` を外す | 同上。dev で `a_real_run_that_forks_past_its_tasks_is_told_so` (入れ物ごと落ちる) |
| `--pull never` を外す | `the_run_holds_the_fixed_restrictions` |
| 入力の名前にパスを許す | `a_request_past_the_maxima_is_refused` |
| 頼む側が切れても入れ物を止めない | dev で `a_run_dropped_midway_takes_its_container_with_it` |
| `PYTHONUNBUFFERED=1` を渡す | dev で `a_real_run_writes_more_than_64_kib_at_once` |
| `run_code` をスイッチだけで出す | `run_code_is_offered_only_while_the_broker_says_a_run_can_start` |
| ユニットと定数がずれる (ソケットの場所) | `the_units_say_what_the_broker_goes_by` |

### レビューで直した所の 24 個 (22 が落ちた。残る 2 つは、同じ働きの変異が 1 つと、断られて `skipped` を言うことの確かめが 1 つ)

| 変異 | 落ちた試験 |
| --- | --- |
| クライアントが終わった後に入れ物を消さない | dev で `a_run_whose_docker_client_dies_takes_its_container_with_it` |
| runtime の `--oci-seccomp` を見ない | `docker_must_give_gvisor_its_seccomp_profile` |
| 同じ変異と、`--oci-seccomp` を渡さない docker | dev で `a_real_run_makes_no_namespace_and_mounts_nothing` (名前空間が作れた) |
| (見る所はそのままで) `--oci-seccomp` を渡さない docker | 実行は断られ、入れ物の試験は `skipped: docker's runtime "runsc" is not given --oci-seccomp …` で戻る |
| 実行の前に Status を見ない | `a_run_is_refused_where_no_run_can_start` |
| 入力の名前で `__main__.py` を使用済みと数えない・128 バイトに縮めない | `an_inputs_name_is_one_the_broker_takes` |
| 出力を読むときリンクをたどる | `reading_an_output_never_follows_a_link_or_waits_on_a_fifo` |
| コードと入力を、既にあるものの上に書く | `the_code_and_the_inputs_are_never_written_through_what_is_there` |
| 書くときの `O_NOFOLLOW` だけを外す (`create_new` は残す) | 落ちない。`O_CREAT|O_EXCL` は、名前にあるものが何でも (シンボリックリンクも) 開くのを断るので、同じ働き。念のための重ねとして残した |
| 待つ実行の数を縛らない | `past_its_places_a_run_is_refused_at_once` |
| つなぎの数を縛らない | `past_its_connections_a_connection_is_closed_unanswered` |
| 要求・本文の待ちを外す | `what_does_not_arrive_in_time_is_refused` |
| 止めても待つ実行を放さない・受け付けを止めない・`drained` がすぐ「はい」 | `a_stopped_broker_takes_no_more_and_lets_its_waiting_runs_go` |
| 作業場所の掃除が持ち主を見ない | dev (root) で `as_root_the_sweep_leaves_another_users_directories` |
| 頼む側が出力の名前・数を見ない | `the_client_takes_only_what_it_asked_for` |
| Status を単位の変種に戻す | `the_wire_carries_what_it_knows_and_nothing_else` |
| 試験の仲立ちがチャットの名前を使う | dev で `the_sweep_removes_only_the_containers_runs_left` (チャットの名前の入れ物が消えた) |
| ユニットに `CAP_DAC_READ_SEARCH`・`PrivateNetwork=yes` を足す | `the_units_say_what_the_broker_goes_by` |

## レビューで直したこと

1. **中の `timeout` を、悪意のあるコードの受け皿と書いていた。** gVisor では中から PID 1 を SIGSTOP で止められるので、成り立たない (dev で再現した)。`docker.rs`・`Dockerfile`・README・この記録を事実に直した。受け皿は次に仲立ちが起きたときの掃除で、`timeout` は回り続けるだけのコードの受け皿。加えて、クライアントが終わった後にも入れ物の削除を必ず呼ぶようにした (`remove_until_gone`)。試験を 1 つ足した。
2. **gVisor の中に docker の seccomp が掛からず、コードが名前空間を作ってマウントできた。** `--oci-seccomp` を必須にした (Status と実行の前の確かめ)。試験の自分の dockerd にも付けた。`a_real_run_is_under_gvisor` は `/proc/version` だけを見る。名前空間とマウントの試験を足した。「`mount` (EPERM)」の書き方を事実に直した。I1 に `runsc install -- --oci-seccomp` を送った。
3. `__main__.py` という名前の入力で、実行全体が断られた → `unique_name` を直した。
4. 試験の穴 → 上の「レビューで直した所の変異」の試験を足した (root でしか効かないものは、root で見て、ほかでは `skipped`)。
5. 文書: 仲立ちが破られれば root と同じという前提 (この記録と service の注釈)。`systemd-analyze security` の `PrivateMounts=` の ✓ が実際と合わないこと。ユニットから `CAP_DAC_READ_SEARCH` を外した (実機で確かめた)。`PrivateNetwork=yes` は、実機でマウントの名前空間ができたので入れず、理由を書いた。`SystemCallFilter=` は入れない。
6. Status を `Status {}` にした (知らない言葉を断る)。場所が埋まったときの断りの文を実際に合わせた。`/dev/shm` を Dockerfile と README に書いた。試験は試験の名前で入れ物を作るようにし、README に書いた。出力の名前の bidi 文字は V1 に送った。
7. 方針の K2・I1・I2・V1 の行。
8. dev の残り `/tmp/ai-chat-k2-*` を消した。`/run/containerd/runsc/moby/…` は触らず、上の「片付け」に書いた。

## I1・I2・V1 に送ったこと

方針の各行に書いた。

- I1: `runsc install -- --oci-seccomp` と `systemctl reload docker`・グループ `ai-chat-sandbox-clients` を socket のユニットより先に作る・`sandbox-broker.toml` を 0600 で置き `clients` にチャットサーバーの利用者・`[harness.sandbox]` を仲立ちの `[max]` 以下に・チャットサーバーを `docker` のグループに入れない。
- I2: チャットサーバーのユニットが `docker` のグループに居ないこと・ターンを通した `run_code`・本物のユニットと機械の docker の組み合わせ。
- V1: 仲立ちが破られれば root と同じ・番人の抜け道・bidi 文字・`/dev/shm`。

## 親の判断 (レビューの指摘の中で決まったこと)

- 像の名前は仲立ちの定数で、`[harness.sandbox] image` は消したまま。
- `Accept=no` の理由は方針の K2 の行に書いた。
- 像の名前は `:1` のまま。
- dev の `docker0` は手で作り直したまま。docker は再起動していない。

## 残したこと

- チャットサーバーの実行ファイルからターンを通した `run_code` (モデルを呼ぶターン) は流していない。ハーネスの `run_python` から仲立ち・`runsc` までは試験が通し、サーバーの出し分けは試験と仲立ちの模擬で見た。I2 で見る。
- 本当のユニット (`/etc/systemd/system` に置いたもの) と、`runsc` を登録した機械の docker の組み合わせは、dev の docker の設定を変えずには試せないので、I1・I2 で見る。
- 入れ物を同時に複数 (`concurrent` 2 以上) で長く動かしたときの安定・aarch64・systrap 以外の platform (K1 の §8) は見ていない。
- 仲立ちの断りの文は英語 (運用者のログと同じ)。モデルには「コードを動かせませんでした (仲立ちが断りました): …」の後ろにそのまま出る。

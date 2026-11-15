# 埋め込みを常駐から外す E4 (セットアップ)

方針は [embedding-not-resident-2026-11-15.md](../plan/open/embedding-not-resident-2026-11-15.md) の §4.7 と §7 の E4、
サービスの契約は [E1・E2 の記録](embedding-not-resident-e1-e2-2026-11-15.md)。2026-11-15。
`ai-embedding.service` を `embedding_service` の実行に替え、**埋め込みサーバーの鍵を廃止**した (利用者の決め 2)。
dev のコンテナには触っていない (E6)。まだ配備していない。

## 変えたもの

| 項目 | 中身 |
| --- | --- |
| ユニット (`setup/container/95-units.sh`) | `ExecStart=…/release/embedding_service` (引数なし)。`ExecStartPost` は `GET /api/ai/status` が 200 になるまで (最大 60 秒。`/v1/models` は無い)。**`+` で root が流す** (番はサービスの口を root にしか開けないので、利用者のまま `curl` すると断られる)。`After=`・`Requires=ai-loopback-guard.service` を足した (鍵が無いので、番が無いと起こさない。whisper と同じ) |
| ユニットの `ExecStartPre` | `embedding.nft` (子の口、新設) と `owner-embedding.nft` (サービスの口の待ち受け、前からある) の 2 つを毎回読む |
| `embedding.env` (`40-env-files.sh`) | **`LLAMA_API_KEY` を書かない**。サービスが読む `AI_EMBEDDING_NATIVE_{MODEL,THREADS,CONTEXT,BATCH,UBATCH,GPU_LAYERS}`・`AI_EMBEDDING_MODEL_IDLE_TIMEOUT` を書く (下の「見つけたこと」1) |
| 設定の表 (`10-settings.sh`) | 足した: `AI_EMBEDDING_MODEL_IDLE_TIMEOUT` (既定 600)。消した: `LLAMA_CPP_EMBEDDING_SERVER_API_KEY` (`!secret:36`)・`LLAMA_CPP_EMBEDDING_SERVER_HOST`・`LLAMA_CPP_EMBEDDING_SERVER_PORT` (サービスはもう読まない。口は `deploy/ai-services.json` の 1 つ)・`AI_EMBEDDING_NATIVE_BIN` (下の「決めたこと」2)。`AI_EMBEDDING_NATIVE_{MODEL,THREADS,…}` の送り先に `l` (embedding.env) を足した |
| 鍵の生成・保管・配布 | 生成 (表の `!secret`) を消した。`resolve_setup_secrets` は、表に秘密が無いとき**ホストの `<設定名>.secrets.env` を消す** (前のセットアップの鍵が残らない)。`write_setup_secrets_copy` は、秘密が無いとき**コンテナの `system/setup-secrets.env` を消す**。AI-Router の最初の表 (`92-ai-router.sh`・`ai_router_default_endpoints`) は**どの行にも `api_key` を付けない** (環境に `AI_ROUTER_EMBEDDING_KEY` が残っていても読まない)。完了の表示の「Generated secrets (the embedding server's key)」を消した |
| ビルド (`60-builds.sh`) | `core_bins` が `--bin embedding_service` (常に)。`llama-native-launcher` は消した |
| `llama-native-launcher` | `core/src/bin/llama-native-launcher.rs` を消し、`converter.rs` の `every_program_the_crate_starts_is_accounted_for` の許可の行・コメントの参照 (`backend_runtime.rs`・`contract/src/ai_services.rs`) を直した。`http.rs`・`ai_service_client/mod.rs` の許可の一覧には、この行は元から無かった (E2 が `embedding_service` の行を足してある) |
| 口の重なり検査 (`20-config.sh`) | `SEARXNG_PORT` が重なってはいけない口に、一覧の `llama-server` (埋め込み) を足した (設定 `LLAMA_CPP_EMBEDDING_SERVER_PORT` が消えたので、一覧から取る) |
| `deploy/ai-services.json` | `$comment` を今の姿に (「既定の表に載らない」という古い文を直した)。`runtime` は `llama-server` のまま (決めたこと 3) |
| `docs/setup.md` | ユニットの表・ビルドの一覧・「秘密」(SearXNG の `secret_key` だけ)・新しい節「埋め込みのサービスの守り」 |

## ループバックの番 (★ 鍵が無くなったので、守りはここだけ)

埋め込みの 2 つの口を、whisper (`whisper.nft`・`owner-whisper.nft`・`static.nft`) と同じ作りで守る。

| 口 | 守り | 場所 |
| --- | --- | --- |
| サービスの口 (一覧の 6900) | つなげるのは root だけ | `static.nft` の AI サービスの口の規則。**一覧の `llama-server` の行を `ai_local_service_ports` が出す** (埋め込みは `install` が無いので、それまでこの規則に入っていなかった。鍵が最後の守りだった) |
| サービスの口の待ち受け | このユニットの cgroup のソケットだけ | `owner-embedding.nft` (前からある。`write_owner_guards` の一覧に入れた。口は一覧から) |
| **子の `llama-server` の口** (起動ごとのランダム) | つなげるのは root と `ai-service` の利用者だけ。cgroup のどの口でも、それ以外の接続を `reject` (サービス自身の口は除く) | **新設 `embedding.nft`** (`ai_guard_embedding`・印 `0x80000000`・`system.slice/ai-embedding.service`)。ユニットが起きるたびに読む。`start_loopback_guard` が動いているユニットの分を読み直す。`apply-config` が `embedding.nft` の変更で `ai-embedding` を再起動する |

口がランダムで規則に書けないので、**口でなく cgroup で張る** (whisper の SD-17 と同じ道。nft の `socket cgroupv2` は子のソケットがユニットの cgroup に居ることを使う。`KillMode=control-group` の同じユニット)。
`nft -c -f` で、新しい `embedding.nft`・`static.nft` が whisper の同じ形の規則と同じように文法を通ることを確かめた (cgroup の道がこの機械に無いという同じ誤りだけが出る)。実際に断られるか (別の利用者の接続・子の口) は **E6 で実機**。

### 残る穴 (事実)

1. **`ai-service` の利用者で動く別のユニット** (AI ワーカーの各モード・whisper とその子) は、子の口まで届く (uid の一覧に居る。whisper の子と同じ穴)。子は起動ごとの鍵 (E2: メモリの中だけ・環境変数で渡す) を要求するので、鍵を知らない限り使えない。鍵はユニットの PID 名前空間 (`PrivatePIDs=yes`・`ProtectProc=invisible`) の中の環境にあり、同じ利用者の別ユニットは `/proc/<pid>/environ` を読めない。
2. **ポートを先に取る競争**: サービスが空きポートを選んでから子が待ち受けるまでの間に、同じ利用者の別プロセスがその口を取りうる。番は「口を待ち受けてよい持ち主」を、口が決まらないので張れない。E2 は、答えたソケットが子のものであること (`listener_belongs_to`) を確かめてから使い、子の応答の持ち主も見る。
3. 子の口へ**ほかの利用者**が行く道は番が断る (上の表)。ユニットの利用者**だけ**に限ることは、nft の uid では他の AI ユニットと見分けられず、`IPAddressAllow`・`SocketBindAllow` は口がランダムなので書けない。専用の network namespace は子が AI-Router (root) や他と同じ loopback を共有する前提を崩すので行っていない。

## 決めたこと

1. **鍵の廃止の範囲**: サービスは照合しない・子には起動ごとの使い捨ての鍵 (E2)・設定の鍵と AI-Router の行の鍵はなくす。**既存のインストールが残した値**は、ホストの `.secrets.env`・コンテナの写し・`embedding.env` は次のセットアップで消えるが、AI-Router のデータベースの埋め込みの行の `api_key` は消えない (最初の表は `--if-empty` なので書き直さない)。サービスはヘッダを見ないので害は無いが、管理画面で行を直すと消せる (E6 で dev の行を確かめる)。
2. **`AI_EMBEDDING_NATIVE_BIN`**: **設定から消した**。`native_binaries` が読むのは `llama-embedding` (CLI) の探索の候補で、`embedding_service` が探すのは `llama-server` (`LLAMA_CPP_BIN`・`LLAMA_CPP_BACKEND`・`LLAMA_CPP_LIBRARY_PATH`)。E2 の記録の「サービスの探索はそれを通る」は**誤り**だった。CLI を使う所はコードに無い (起動時の `warm_resolution_cache` と試験だけ)。**`native_binaries.rs` の `NativeBinaryKind::LlamaEmbedding`・`resolve_llama_embedding_*`・その試験 (6 か所) は、この段では消していない** (使い手の無い死んだコードだが、試験が候補の選び方の一般の性質の確かめに使っていて、LlamaServer へ載せ替える変更が大きい。別の段にするか、E5 の文書の整理と一緒に)。
3. **`runtime` は `llama-server` のまま**: 一覧の `runtime` は「このリポジトリが動かすプログラム」だが、`ollama` と同じく動かすエンジンの名前で足りる。名前を替えると `contract` の `Runtime` の列挙・試験・セットアップの 5 か所が動き、E3 の段と衝突しうる。意味 (口の規則・ユニット・ビルド) はすべて `llama-server` の行で引く。
4. **`ExecStartPost` を root (`+`) で流す**: 利用者のまま流すと、口が root だけの規則で断られ、ユニットが起きない。`sh -lc` の `-l` は外した。
5. **残した秘密の仕掛け**: 表の `!secret:N`・`resolve_setup_secrets`・`write_setup_secrets_copy` は、使い手が 0 になったが消していない (空の秘密で動くことを試験が見ている)。次に秘密を足す日のための汎用の仕掛けとして残すか、消すかは親の判断。

## 見つけたこと

1. **embedding.env に、サービスが読む値が入っていなかった**。今までは ExecStart の引数 (`${AI_EMBEDDING_NATIVE_MODEL}` など) をインストーラが展開していたので、設定の送り先は `c` (コンテナ) だけで足りた。サービスが環境変数で直接読むようになると、`AI_EMBEDDING_NATIVE_{MODEL,…,GPU_LAYERS}` が env ファイルに無く、モデルが見つからず `enabled: false` のままになる。描画の試験が env ファイルの 8 つの名前を全部確かめる。
2. `docs/ai-router.md` 191 行に「セットアップの `LLAMA_CPP_EMBEDDING_SERVER_PORT` の既定もここから」と残っている (設定は消えた)。E5 の文書の段で直す (このファイルは共有なので触っていない)。
3. `embedding_mb = 0` を使う試験 (`router/src/setup_files.rs`・`core/src/setup_script.rs` の `the_router_does_not_see_docker`) は、設定 `[arbiter] embedding_mb` を消す E3b が直す。この段は触っていない。

## 試験

- `core/src/setup_script.rs`: 新しい `the_embedding_service_holds_no_key_and_is_guarded_in_its_stead` (ユニットの `ExecStart`・`Requires`・`ExecStartPre` の 2 本・`ExecStartPost` が root の `/api/ai/status`・env に鍵が無く 8 つの名前が全部ある・アイドルの設定が効く・`embedding.nft` の中身・口が root だけ・セットアップに鍵の語と launcher が残らない・`llama-native-launcher.rs` が無い)。変えた: `only_the_callers_of_the_ai_services_may_connect_to_them` (一覧の `llama-server` の口を数える)・`the_loopback_guard_covers_every_port_of_the_services_it_guards` (`embedding.nft`)・秘密が無いこと (`settings_secret_names` が空・秘密を持つファイルは SearXNG の設定だけ)・`apply_config_knows_what_reads_each_file` (`embedding.nft`・`embedding.env` は `ai-embedding`)・`the_setup_reads_the_ai_services_from_the_list` (どの行にも鍵が無い)。
- `router/src/setup_files.rs`: 最初の表の埋め込みの行に鍵が付かない・`SEARXNG_PORT` に一覧の埋め込みの口を書くと断られる (設定で口を動かす道は無い)。

## 検証 (写し `~/nb-E4`・共有 target は使わず `~/nb-E4-target`)

- `cargo test --workspace --locked --no-fail-fast` (1 回): 全部通った (ai-router 408・ai-router-core 412 (E2 の 411 + 新しい 1 件)・llm-wire 102・ai-contract 10・ai-router-client 11・image 系 7+9)。`every_program_the_crate_starts_is_accounted_for` は launcher の行を消した後も通る。
- `cargo clippy --workspace --locked -- -D warnings` と `--all-features --all-targets` の両方: 警告なし。
- `python3 -I -m unittest discover -s scripts/tests` 23 件 OK・`check-settings-example.py` OK・`check-doc-links.py` 0 件の壊れ・`check-code-doc-refs.py` OK。
- `bash -n` を `ai-router-setup.sh`・`setup/*/*.sh`・`setup/bundle-container.sh` の出力に流した (通る)。**`shellcheck` はこの機械に無く、`scripts/check-shell.sh` は流せていない** (CI に任せる)。
- `unshare -rn nft -c -f` で `embedding.nft`・`static.nft` の文法を確かめた (上記)。

## 変異試験 (安全に関わる 4 件。ビルド済みの試験バイナリに、シェルの方を壊して流した。直したあとは元に戻して 22 件通る)

| 変異 | 落ちた試験 |
| --- | --- |
| 埋め込みの口を `ai_local_service_ports` から外す (口が誰にでも開く) | `only_the_callers_of_the_ai_services_may_connect_to_them`・`the_embedding_service_holds_no_key_and_is_guarded_in_its_stead` |
| ユニットが `embedding.nft` を読まない (子の口の番が外れる) | `the_loopback_guard_covers_every_port_of_the_services_it_guards`・`the_embedding_service_holds_no_key_and_is_guarded_in_its_stead` |
| `embedding.env` に鍵 (`LLAMA_API_KEY`) が戻る | `the_embedding_service_holds_no_key_and_is_guarded_in_its_stead`・`a_setup_file_holding_a_secret_is_made_private_before_it_is_written` |
| `AI_EMBEDDING_NATIVE_MODEL` の送り先から `l` を外す (サービスがモデルを読めない) | `the_embedding_service_holds_no_key_and_is_guarded_in_its_stead` |

## 見られなかったこと

- 実機の番 (別の利用者・変換用 uid・同じ利用者の別ユニットが、サービスの口と子の口に断られるか。`ExecStartPost` を root で流して通るか。`apply-config` の再起動) は E6。
- 実際のユニットの起動・`nvidia-smi`・冷たい起動の秒数は E6。
- 既存のインストール (dev) の `ai-router.toml` の `embedding_mb`・DB の埋め込みの行の `api_key` の残りは E6 / E3b。

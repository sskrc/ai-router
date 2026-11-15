# チャットの基盤を `ai-chat-base` に写し、`ai-router-core` への依存を外した (段 B1、2026-11-08)

★ の段。読むだけの子のレビューの指摘 (下の「レビューで直したこと」の A〜H) を直してからコミットした。親の判断で承認: uid の束 3,100,000〜3,104,095・cgroup の上限を設定の欄にするかは I1・AI-Router の側の指紋の番人は親が別の子に足させる (`apps/` は変えない)。

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §6 の「写す基盤」と B1 の行 (C1・C2a・C3・C6 の注記)。写す基盤の決めごとは RAG-System を分けたときの D2 の (3) ([ai-router-remaining-2026-11-02.md](../plan/done/ai-router-remaining-2026-11-02.md)) と同じで、写してそれぞれのリポジトリで直し、ずれて困るものには同じ形の試験を両方に置く ([repo-split-2026-11-02.md](repo-split-2026-11-02.md) の「ずれの恐れがある写し」)。先に済んだ段は [chat-product-split-c0-2026-11-07.md](chat-product-split-c0-2026-11-07.md) (番人の例外 `ai-router-core`)・[chat-product-split-c1-2026-11-07.md](chat-product-split-c1-2026-11-07.md) (サーバー自身は環境変数を読まない)・[chat-product-split-c2a-2026-11-08.md](chat-product-split-c2a-2026-11-08.md) (`FOUNDATIONS` と、基盤が裏で読む `arbiter::media`・`config::BackendConfig`・`convert_broker`・`source_scan`)・[chat-product-split-c3-2026-11-08.md](chat-product-split-c3-2026-11-08.md) (ffmpeg の入力の守り・`CONVERT_FORMATS`・変換の子は root のときだけ封じ込められる)・[chat-product-split-c6-2026-11-08.md](chat-product-split-c6-2026-11-08.md) (`logging::init` の `RUST_LOG`・`FS_LOG_FORMAT`)。

写し元は AI-Router の `apps/backend-rs/core/src/` (`ai-router-core`)。読んだだけで、`apps/` は何も変えていない。

## 何をしたか

- `chat/apps/backend-rs/base` (クレート `ai-chat-base`) を足し、チャットの workspace の members にした。
- harness と server の `Cargo.toml` から `ai-router-core` (本体と dev の `test-support`) を外し、`ai-chat-base` (dev は `features = ["test-support"]`) を足した。host-contract は前から `ai-router-core` を読んでいない。
- チャットのソースの `ai_router_core::…` を `ai_chat_base::…` にした。名前の替わるものは下の「呼び手の側で変えたこと」。
- `cargo tree -p ai-chat-server -e normal,dev` に `ai-router-core` は無い。`chat/` が AI-Router の木から読むのは `ai-contract`・`ai-router-client`・`llm-wire` だけ (と、画面の `@sskrc/ui-kit`)。

## 写した部品

どれも `core/src/<同じ名前>.rs` から。持ち込んだのはチャットが使う分だけ。

| `base/src/` | 持ち込んだもの | 持ち込まなかったもの |
| --- | --- | --- |
| `env.rs` | `env_raw` (名前で 1 つ読む)・`environment_names`・`environment_matching` (子の環境)・`set_for_test` | 型つきの読み手 (`env_opt_in`・`env_u64` ほか)・読んだ値の覚え (読むのはログの 2 つだけで、起動のとき 1 回) |
| `http.rs` | `Clients` (`ai`・`support`・`external`、`egress`・`egress_with`)・`EgressClient`・上限つきの読み取り (`read_capped`・`read_text_capped`・`read_json_capped`・`read_json_as_capped`・`read_error_body`・`join_url`・`body_too_large`) | 内部トークンと `backend`・`office`・`identity` のクライアント・`RowServer`・`with_api_key`・`drive_client`・`probe_status`・`ByteRange`・`endless_server`・`Clients::llm` (下)。`Clients::new()` は引数なし (クライアントは鍵を持たない) |
| `egress_proxy.rs` | 全部 (試験ごと、そのまま。冒頭の注釈に 1 段落足しただけ) | — |
| `process.rs` | `RunError`・`forbid_inspection`・プロセスの群れ (SD-60)・`run_capped`・`run_blocking`・`run_blocking_capped`・`run_blocking_with_input_capped`・`child_keeps_variable` | `arbiter::media` の順番待ちを取る走らせ方 (`run_media_*`・`run_holding`)・`stop_requested`・`GroupedChild`・`for_each_line`・`read_tail`・`contained`・`clear_environment` |
| `scratch.rs` | `ScratchPath` | `prepare_private_dir`・`work_dir`・`clear_work_dir` (アプリのデータの置き場 `AI_ROUTER_DATA_DIR` を読む)・`free_bytes` |
| `converter.rs` | 変換の子の全部の封じ込め (uid の束と別のプロセスとの取り合い・空のネットワーク・cgroup・rlimit・`no_new_privs`・名前空間・seccomp・作業場所・`sweep_workspaces`)・`Converter` の作り方 (`new`・`with_network`・`in_workspace`・`input`・`output`・`stdin_file`・`copy_in`・`limit_stdout`・`limit_address_space`・`run`・`run_blocking`)・`create_output`・`rewind_output` | `arbiter::media` (`run_media`・`run_media_blocking`)・変換の仲立ち (`use_broker`・`through_broker`・`Brokered`。チャットは root で動くか、封じ込められない子を動かさない (C3))・GPU (`with_gpu`・利用者の補助のグループ)・`run_blocking_with_input`・`can_start`・cgroup の上限を環境変数 (`FS_CONVERTER_*`) で読むこと |
| `converter_sandbox.rs` | マウントの名前空間・IPC の名前空間・自分の `/dev`・誰でも書ける置き場への作業場所の重ね・seccomp・`hide_data_dir_from_converters` | `config::BackendConfig` と `hide_from_converters` (アプリの FUSE の口・プール・Google のキャッシュ・データベースのファイル)・`hidden_for`・覆うファイル (`Hidden::files`)・`keep` (高解像度化のプログラムの置き場を `AI_IMAGE_UPSCALE_*` から読む)・GPU の子の `/dev` |
| `ffmpeg.rs` | `DEMUXERS`・`LEFT_OUT` (試験)・`fd_input_args`・`Converter::ffmpeg_input`・`Converter::ffmpeg_output`・`concat_list_beside_a_blob` (`test-support`)・変換の形式の表 `CONVERSIONS` (下) | `ffmpeg()`・`ffmpeg_in`・`ffprobe` の作り方・`generated_input_args`・`ffmpeg_input_file` (チャットは何も probe しない) |
| `language.rs` | `Language` (`from_tag`・`tag`・serde) | `Accept-Language` の読み方・`resolve`・`of_request`・`og_locale`・ts-rs の導出 (サーバーの型は `ts(type = …)` で書く) |
| `util.rs` | `read_capped_path` | アプリのパスワード・クッキー・ページ |
| `setup_constants.rs` | チャットの利用者と置き場 (下の「名前」) | AI-Router の `setup/constants.json` の読み込み (`include_str!` は `chat/` の外を読む)・仲立ちの socket と group・Caddy の口・GPU のファイル |
| `logging.rs` | `init` | `RUST_LOG`・`FS_LOG_FORMAT` (下) |
| `source_scan.rs` (試験だけ) | `classify`・`production_lines` と、行の文字と注釈を空ける読み手 | 木の全部のクレートを歩く道・型の書き出し先 |

持ち込まなかったモジュール: `config`・`data_dir`・`convert_broker` と `bin/ai_convert_run`・`loopback_owner`・`arbiter`・`settings`・`ai_backends`・GPU の部品・順番待ちの部品・`music_score` ほか。`keyed_locks` は `llm-wire` にある (チャットは基盤から読まない)。

### `arbiter`・`BackendConfig` の切り直し (C2a の注記)

- **`arbiter::media`。** `process`・`converter` の `run_media*` は、AI-Router の media の枠を取ってから子を動かす口だった。チャットは使っておらず (C3 は `Converter::run` とチャットの数 `[turns] media_runs`・`media_runs_per_token` で抑える)、写さなかった。`converter` は `arbiter` を名指さない。
- **`config::BackendConfig`。** `converter_sandbox` の `hide_from_converters` と `hidden_for` が、アプリの保存先の設定 (fs の口・プール・Google のキャッシュ) とデータベースのファイルを覆っていた。チャットが覆うのは、サーバーが渡すデータの置き場と `hide_paths` (とファイルの置き場がデータの置き場の外のとき、それ) だけなので、`hide_data_dir_from_converters(data_dir, also)` だけを持ち込み、`hidden_for` を使わずに書き直した。データの置き場が覆えない場所 (`/tmp` の下など) のときも、`also` と同じくログで言う (前は黙って覆わなかった)。
- **`convert_broker`・`source_scan`。** 仲立ちは root でないプロセス (AI-Router の Whisper のサービス) のためのもので、チャットは使わない。`source_scan` は試験だけが読み、`base` の `src/` だけを歩く形にした。

### 変換の形式の表 (C3 の `CONVERT_FORMATS`)

サーバーの `turns/media.rs` の `CONVERT_FORMATS` (名前・種類・型・muxer) と AI-Router の `output_format_args` (muxer) の 2 つの写しを、`base` の `ffmpeg::CONVERSIONS` (`Conversion { name, made, mime, muxer }`、12 行) の 1 つにした。サーバーの `ffmpeg_convert` は道具の定義の `enum`・型・muxer をこの表から読み (`ffmpeg::conversion(name)`)、`Made` をファイルの種類にするだけ (`kind_made`)。`output_format_args` という読み手は作らなかった (表の行を名前で引く `conversion` 1 つ)。

## 呼び手の側で変えたこと

- `Clients::new(None)` → `Clients::new()` (ハーネスの `testing.rs`、サーバーの `server.rs`・`testing.rs`・`turns/mod.rs`)。
- `clients.llm()` (core の `Clients` が `llm-wire` の `LlmHttp` を作っていた) → ハーネスの `ai_harness::llm_http(&clients)` (`llm_calls.rs`)。`base` を `llm-wire` に頼らせないため (`base` は AI-Router のクレートにもチャットのクレートにも頼らない、番人)。サーバーの `liveness.rs`・`capabilities.rs` もこれを呼ぶ。
- ハーネスの `mcp.rs`: MCP の子の利用者と置き場は `ai_chat_base::setup_constants::{MCP_USER, MCP_HOME}`。`expand_user_path` (`~` を家に) は、`ai_router_core::data_dir::home()` (環境変数 `HOME`) をやめ、実行している利用者の家をパスワードのデータベースから読む (`users::get_user_by_uid(geteuid())`)。ハーネスは環境変数を読まない (前は番人の目を `data_dir` が抜けていた)。`User=` のある systemd の単位では `HOME` と同じ値になる。`User=` の無い root の単位 (systemd は `HOME` を置かない) では、前は `~` を展開せずそのまま残し、今は `/root` になる。
- サーバーの `Cargo.toml` の `axum` に `features = ["multipart"]` を足した。`/v1/files` の multipart は、前は `ai-router-core` の `axum` の feature を共有して組めていた (C4 の記録の「`axum` の `multipart` は lock に前からある」)。
- サーバーの番人 `the_server_reads_no_environment_variable` に、環境変数を読むのは基盤 (ログの 2 つ、MCP の子の名前) であることを書き、libc の `getenv`・`environ` と、`env` や読み手の別名 (`use std::env as e`) も見るようにした。`env_raw`・`environment_matching` は基盤の `pub(crate)` で、ほかのクレートからは呼べない。
- サーバーの `Turns::new` は、変換の子が封じ込められるか (`confines_children`) を「root であること」に加えて「変換の子が起こせること」(`ai_chat_base::converter::can_start`: 変換の利用者がある。core の `can_start` に倣った) で決める。インストーラが利用者を作る前の root の機械で、ffmpeg と yt-dlp の道具が出て、呼ぶと必ず失敗していた (レビューの D)。

## 環境変数

チャットが環境変数から読むのは、ログの 2 つだけになった (`base` の `logging`)。HTTP のクライアントは環境の proxy (`HTTP_PROXY`・`HTTPS_PROXY`・`ALL_PROXY`・`NO_PROXY`) を読まない (`http::base_builder` の `.no_proxy()`、レビューの A。前は reqwest が自分で読んでいた)。

| 名前 | 中身 | 前 (core) |
| --- | --- | --- |
| `AI_CHAT_LOG` | ログの絞り (`EnvFilter` の書き方)。無ければ `info`。読めない指示は捨てる | `RUST_LOG` |
| `AI_CHAT_LOG_FORMAT` | `json` なら JSON、ほかは人の読む形 | `FS_LOG_FORMAT` |

`RUST_LOG` は読まない (同じ機械の AI-Router と変数を分けない)。`EnvFilter` に環境を読ませず、`env::env_raw` で読んだ文字列を渡す (`parse_lossy`)。読まなくなったもの: `FS_CONVERTER_TASKS_MAX`・`FS_CONVERTER_MEMORY_MAX` (変換の子の cgroup の上限。2048・8G の定数にした。運用者が変えたいなら設定の欄にする)・`AI_IMAGE_UPSCALE_*`・`AI_ROUTER_DATA_DIR`・`XDG_DATA_HOME`・`FS_SYSTEM_CONFIG_DB`・`FS_INTERNAL_API_TOKEN`・`FS_COLLABORA_ACCEPT_INVALID_CERTS`・`HOME` (上)。

## 名前 (G5 の前倒し)

`base` に持ち込んだ名前は、この段でチャットの名前にした。AI-Router と同じ機械に両方を入れても、利用者・置き場・uid が重ならない。

| 前 (AI-Router の `ai-router-core`) | 後 (`ai-chat-base`) |
| --- | --- |
| 変換の子の利用者 `ai-convert` (`AI_ROUTER_CONVERT_USER`) | `ai-chat-convert` (`setup_constants::CONVERTER_USER`) |
| 作業場所 `/var/lib/ai-convert` (`AI_ROUTER_CONVERT_WORKSPACES`) | `/var/lib/ai-chat-convert` (`CONVERTER_WORKSPACES`) |
| uid の取り合いの置き場 `/run/ai-router/converter-uids` | `/run/ai-chat/converter-uids` (`CONVERTER_UID_CLAIMS`) |
| 変換の子の uid の束 3,000,000〜3,004,095 | 3,100,000〜3,104,095 (`CONVERTER_UID_BASE`) |
| 作業場所の名前 `ai-convert-<uuid>` | `ai-chat-convert-<uuid>` |
| 自分の `/dev` を組む場所 `.ai-router-dev` | `.ai-chat-dev` |
| 覆わない置き場 `/opt/ai-router` | `/opt/ai-chat` |
| MCP の子の利用者 `ai-mcp` (`RAG_MCP_USER`)・家 `/var/lib/ai-mcp` | `ai-chat-mcp`・`/var/lib/ai-chat-mcp` (`MCP_USER`・`MCP_HOME`) |
| ログ `RUST_LOG`・`FS_LOG_FORMAT` | `AI_CHAT_LOG`・`AI_CHAT_LOG_FORMAT` |

- **uid の束を分けた理由 (C3 の注記の解消)。** 作業場所が終わると、その uid の全部のプロセスを `kill -9 -1` で殺す。取り合いの置き場 (`/run/…/converter-uids`) が 2 つのプロダクトで別なら、同じ束では、片方が貸した uid をもう片方も貸し、終わるときに相手の子を殺しうる。束を別にした (試験 `the_pool_is_not_ai_routers`。AI-Router の束は数で書いた)。
- **I1 に要ること。** AI-Router のインストーラは、変換の子の uid を `meta skuid 3000000-3004095 oifname != "lo" drop` で loopback に閉じ込める (RS-5、`setup/container/90-loopback-guard.sh`)。チャットの束はこの範囲の外なので、チャットのインストーラが同じ規則を 3,100,000〜3,104,095 に書く。利用者 `ai-chat-convert`・`ai-chat-mcp`、置き場 `/var/lib/ai-chat-convert` (root の 0711)・`/var/lib/ai-chat-mcp` を作る。
- **I1 までの隙間 (レビューの C)。** チャットの束が AI-Router の規則の外にあるので、I1 で `meta skuid 3100000-3104095 oifname != "lo" drop` が入るまで、チャットの yt-dlp の子 (ネットワークを持つ唯一の変換の子) は、egress proxy を使わずに LAN や `169.254.169.254` に直に出られる (yt-dlp が `--proxy` を守るかに頼る)。I1 までは `[turns] yt_dlp` を切るか、運用者が同じ規則を手で足す。
- **G5 に残る名前** (ハーネスの、`base` の外のもの): `CONTAINER_LABEL` (`rag-system.run-code=1`)・`code_sandbox.rs` の `rag-code-sandbox` と入れ物の名前 `rag-code-<run_id>` (506・674・685・817 行)・`deployment.rs` の `rag_ai_chat_trace.log` (60 行) と像の名前 `rag-code-sandbox:1` (81 行)・`chat/deploy/code-sandbox/pyproject.toml` の `rag-code-sandbox`・MCP の子の `RAG_MCP_HIDE` と `/run/rag-mcp-dev.XXXXXX`・`rag-mcp-dev`・`rag-mcp-hide-`・`mcp.rs` の注釈の `rag-mcp` と `ai-convert@`・`AI_MCP_*`・`testing.rs` の `rag-mcp-probe-`・yt-dlp の uv のプロジェクトの名前 `rag-yt-dlp`・試験の文字列 (`AI_ROUTER_TEST_SR69_INTERNAL_TOKEN`・`AI_ROUTER_TEST_SD64_INTERNAL_TOKEN`・`rag-sc49`・`/var/lib/ai-router`)。**`CONTAINER_LABEL` と `rag-code-*` は G5 で必ず変える**: AI-Router の `router/turns-frozen` と同じ名前なので、同じ機械では、`sweep_containers` と起動のときの掃除が、互いの走っている `run_code` の入れ物を消す。

## ずれの恐れがある写し (表に足した行)

[repo-split-2026-11-02.md](repo-split-2026-11-02.md) の表に、`base` と `ai-router-core` の対応を 5 行足し、C3 の `CONVERT_FORMATS` の行を `base` の表に向け直した。

両方に置く試験は、写したときの本体のまま (`ai-router-core` の同じ名前の試験と、行を trim して空行を除いた本文が同じ) にし、`base/src/guards.rs` の `the_tests_shared_with_ai_routers_copies_keep_their_bodies` が本文の指紋 (SHA-256 の先頭 16 桁) で固定する。リポジトリをまたいで相手のファイルを読む番人にはしなかった (D1 の後は `chat/` から AI-Router の木が見えない)。24 の試験:

| ファイル | 試験 | 指紋 |
| --- | --- | --- |
| `http.rs` | `a_capped_read_keeps_to_its_limit_and_says_so` (AI-Router の 3 つの写しも同じ) | `c619f309e62390a7` |
| `http.rs` | `a_body_is_read_only_up_to_its_limit` | `d4a5f09ee94cbfa9` |
| `scratch.rs` | `a_scratch_path_goes_when_dropped_unless_kept` | `c9dc415fe7875f98` |
| `egress_proxy.rs` | `only_public_addresses_are_public`・`the_public_policy_refuses_what_is_not_the_public_web`・`an_allowed_destination_is_carried`・`a_redirect_to_a_refused_destination_does_not_get_through`・`dropping_the_proxy_stops_it` | `efa66353621484a8`・`2f12624b3b4ad065`・`6b8511dad8e2586e`・`68e663a4a35ce6b0`・`2db43df1d703d7f6` |
| `converter.rs` | `a_converter_uid_is_claimed_against_other_processes`・`a_converter_has_no_network`・`each_workspace_runs_as_a_uid_of_its_own`・`without_the_converter_user_nothing_starts`・`a_converter_starts_with_an_emptied_environment`・`only_the_descriptors_handed_over_reach_the_converter`・`the_data_directory_is_out_of_the_converters_reach`・`the_workspace_is_read_without_following_links`・`the_workspace_is_removed_when_done`・`the_workspace_is_the_converters_alone`・`an_output_file_is_made_anew`・`what_a_converter_leaves_in_tmp_goes_with_its_workspace`・`what_a_converter_leaves_in_ipc_goes_with_it`・`a_converter_cannot_make_a_user_namespace`・`the_filter_is_a_program_the_kernel_takes` | `base/src/guards.rs` の表 |
| `converter_sandbox.rs` | `a_world_writable_directory_is_found_wherever_the_search_reaches` | `e4eb41a99c2042d8` |

concat の攻撃を止める本体 (ffmpeg の入力の守り) と、変換の子の seccomp の拒否表は、試験でなく宣言そのものを同じ読み方で固定する (レビューの E。`the_declarations_shared_with_ai_routers_copies_keep_their_text`: `const <名前>:` か `fn <名前>(` から、その行が `;` で終われば 1 行、ほかは同じ字下げの `];` か `}` の行まで。行を trim し、空行と注釈の行を除く):

| ファイル | 宣言 | 指紋 |
| --- | --- | --- |
| `ffmpeg.rs` | `DEMUXERS` (ffmpeg が選んでよい demuxer) | `9c6d0db8621547d8` |
| `ffmpeg.rs` | `LEFT_OUT` (外した demuxer。ほかのファイルや URL を開くもの) | `ac636d7c8212ebb5` |
| `ffmpeg.rs` | `fd_input_args` (入力を記述子と `fd` の protocol だけで開く引数) | `87201777931d2d78` |
| `converter_sandbox.rs` | `DENIED` (変換の子が `EPERM` で断られるシステムコール) | `15915a574e721180` |
| `converter_sandbox.rs` | `NO_USER_NAMESPACE` (`CLONE_NEWUSER` で断る `clone`・`unshare`) | `8b76eba1d90346fe` |
| `converter_sandbox.rs` | `program` (アーキテクチャの検め・`clone3` の `ENOSYS` を含むフィルタの本体) | `257be03d6c4ae7bb` |

**AI-Router の側は親が足す (`apps/` はこの段で変えない)**: `ai-router-core` に、同じ 24 の試験と 6 つの宣言の (ファイル・名前・指紋) と同じ読み方の番人を置く。今の `core/src/http.rs` の `the_copies_of_the_capped_read_keep_one_test` は 3 つの写しを読むだけで、`base` の写しは見ない (同じ指紋 `c619f309e62390a7` が 4 つ目)。

→ 11-08 に足した ([ai-router-copies-guard-2026-11-08.md](ai-router-copies-guard-2026-11-08.md)): `core/src/guards.rs` が同じ表と同じ読み方で `core` の写しを固定し、試験が `#[ignore]`・`#[cfg]` で止まっていないことも見る (下の V1 の (v) の属性の穴。チャットの側の写しの属性を見るのは、AI-Router の側が直に読める D1 まで)。D1 までは、チャットの写しも直に読んで比べる。

本体が同じにならなかった試験 (GPU を外した・`/dev` の試験・cgroup の上限・`hidden_for` を使う試験) は、同じ名前か同じ中身でチャットの形に書いた (下の「試験」)。

## 番人

`base/src/guards.rs` (新しい境界の番人)。どれも 1 つのソースを読む関数 (`*_findings`) で、`the_guards_find_what_they_look_for` が、どの規則も破る形の見本 (別名を含む 37) を見つけ、許す形の見本 (10) を見逃すことを見る (レビューの B):

- `the_base_reads_the_environment_only_in_env_and_the_log`: `std::env` に触れるのは `env.rs` だけ (`std::env::temp_dir` は除く。`use std::env`・`env::var`・`env::{`・`set_var`・`remove_var`・`var_os`・`vars_os` も)、libc の `getenv`・`secure_getenv`・`environ` はどこにも無い、`env_raw` を名指すのは `logging.rs` だけで引数は `LOG_ENV`・`LOG_FORMAT_ENV` (`AI_CHAT_LOG`・`AI_CHAT_LOG_FORMAT`)、`environment_matching` は `converter.rs` だけ、`environment_names`・`set_for_test` は `env.rs` の外に無い。`env` と読み手を別名で持ち込むこと (`use std::env as e`・`use std::{env as e}`・`use crate::env::env_raw as read_it`) も見つける。`env_raw`・`environment_matching` は `pub(crate)` (レビューの F。`environment_names` はサーバーが MCP の子のために読むので `pub`)。
- `the_base_builds_on_no_crate_of_ai_routers_or_the_chats`: 依存に path も git も無く、`ai-*`・`llm-wire` が無い。
- `the_base_names_no_user_or_place_but_the_chats`: 本番のコードと文字列 (注釈と試験を除く) に `ai-router`・`AI_ROUTER`・`ai-convert`・`ai-mcp`・`FS_`・`RUST_LOG`・`RAG`・`rag-` ほかが無い。
- `a_program_is_started_by_the_converter_alone` (core の `every_program_the_crate_starts_is_accounted_for`): `converter.rs` の外に `Command::new(`・`Command::from(`・`Command as` (と `Command` の別名)・`libc::exec*`・`libc::fork`・`libc::vfork`・`posix_spawn`・`libc::system(`・`libc::clone(` が無い。
- `no_media_command_bypasses_the_input_guard` (core の同じ名前。`"ffmpeg"`・`"ffprobe"`・`"-i"` は `ffmpeg.rs` だけ、`ffmpeg_input` は `fd_input_args` を通す)。
- `clients_are_made_and_replies_read_in_http_alone` (core の `clients_are_made_here…` と `no_reply_is_read_without_a_limit_anywhere`): reqwest の既定のクライアント (`Client::new(`・`Client::default(`・`reqwest::get(`・`reqwest::blocking`、別名も) はどこにも無く、`Client::builder(` は `http.rs` の `base_builder` の 1 つだけで、そこに `.no_proxy()` とリダイレクトを追わない決まりがある。返事を `.json()`・`.text()`・`.bytes()` で丸ごと読まない。
- `the_base_prints_nothing` (core の `logging` の試験): `print!`・`println!`・`eprint!`・`eprintln!`・`dbg!` (空白を挟んでも、別名でも)・`io::stdout`・`libc::printf` が無く、`io::stderr` はログの書き先 (`logging.rs`) だけ。
- `the_tests_shared_with_ai_routers_copies_keep_their_bodies`・`the_declarations_shared_with_ai_routers_copies_keep_their_text` (上)。

Rust の字句の読み手 (`source_tokens`) は、ハーネスから基盤の `test-support` に移した (ハーネスは `ai_harness::source_tokens` として同じものを読む)。基盤は AI-Router のクレートにもチャットのクレートにも頼らないので、基盤の番人が使うには基盤に置くしかない。製品のコードだけを字句で書き出す `production` (`#[cfg(test)]` の項目をどの深さでも除く) を足した。

ハーネスの `guards.rs`:

- `the_chat_reads_only_the_crates_it_is_allowed_of_ai_router`: `ALLOWED` から `apps/backend-rs/core` を消した (一時の例外はもう無い)。要るメンバーに `base` を足した。
- `the_chat_names_none_of_ai_routers_queue`: `FOUNDATIONS` を消した。`ai-router-core` の部品はどれでも見つかる (`queue_findings(…, &[])`)。加えて、`ai_chat_base` を通して順番待ちの部品と表の行 (`QUEUE`) を名指すのも見つける (`base_queue_findings`)。見本の試験に、その形 5 つと通る形 1 つを足した。
- `the_harness_reads_no_environment_variable_itself`: 字句で読む形に書き直した (`harness_environment_findings`)。製品のコードを `source_tokens::production` で読み、`ai_chat_base` の `env` を (どの名前の crate からでも、`use` のまとめでも) 名指すこと・`env` と読み手の別名・読み手の名前 (`var`・`var_os`・`getenv`・`environ`・`env_raw`・`set_for_test` ほか) を見つける。`deployment.environment_names()` (アプリに聞く) だけを許す。見本 9 つと許す形 3 つ。前の形は、`use ai_chat_base::{env::env_raw as read_it}` を見逃し (レビューの B)、行で読む `code_lines` が最初の `#[cfg(test)]` から後を読まないので `mcp.rs` は 32 行目までしか見ていなかった。

サーバーの `guards.rs`: `the_server_reads_no_environment_variable` に libc の `getenv`・`environ` と、`env` と読み手の別名を足した。

## 試験の件数

| クレート | 前 (C6 の後) | 後 |
| --- | --- | --- |
| `ai-chat-base` | — | 75 |
| `ai-chat-server` | 209 | 210 |
| `ai-harness` | 220 (ignore 2) | 217 (ignore 2。字句の読み手の試験 3 つが基盤へ移った) |
| `ai-host-contract` (`--all-features`) | 17 | 17 |

合わせて 513 → 519。`ai-chat-base` の 75 件の内訳:

- **写したもの 54 件。** 本体が同じ 24 (上の表)。チャットの形に直した 30: `converter` 4 (`a_converter_runs_as_the_converter_user` は自分のグループだけ・`a_converter_runs_under_limits` は cgroup の定数・`a_converter_has_mounts_of_its_own` はデータの置き場の `chat.db` を覆う・`a_converter_has_a_dev_of_its_own` は GPU の子の無い形)、`converter_sandbox` 3、`process` 7 (5 は本体が同じ、2 は一時のファイルの名前だけ違う)、`ffmpeg` 5 (`concat_list_beside_a_blob` の concat の一覧・普通のメディア・12 形式の記述子 (`every_conversion_target_is_written_through_a_descriptor`、表の全部の行)・`LEFT_OUT`・入っている ffmpeg の demuxer)、`language` 1、`source_scan` 3、`http` 2 (資格を持たないクライアント・どのクライアントもリダイレクトを追わない: core の 3 つをまとめた)、`env` 1 (core の読んだ値の覚えの試験の代わり)、`logging` の番人 1 (`the_base_prints_nothing`)、ほかの番人 3 (環境変数・プログラム・ffmpeg・クライアントと読み取りのうち core にあったもの)。
- **ハーネスから移したもの 3 件。** `source_tokens` の `a_use_is_found_however_it_is_written`・`a_call_is_found_and_nothing_else_of_the_name`・`the_test_modules_files_are_found`。
- **足したもの 18 件。** `the_pool_is_not_ai_routers`・`the_egress_client_goes_through_its_proxy`・`the_clients_read_no_proxy_from_the_environment` と、その別のプロセスの半分 `the_clients_in_an_environment_with_a_proxy` (レビューの A)・`the_wire_says_the_primary_subtag`・`the_log_is_set_by_its_own_variables`・`a_child_keeps_no_secret_by_its_name`・`a_scratch_path_removes_a_link_and_not_what_it_leads_to`・`the_users_and_places_are_the_chats_own`・`a_file_is_read_whole_only_up_to_its_cap`・`the_table_of_conversions_is_one_row_a_format`・`the_production_code_leaves_the_test_items_out` (`source_tokens::production`)・番人 6 (`the_base_reads_the_environment_only_in_env_and_the_log`・`the_base_builds_on_no_crate_of_ai_routers_or_the_chats`・`the_base_names_no_user_or_place_but_the_chats`・`the_tests_shared_with_ai_routers_copies_keep_their_bodies`・`the_declarations_shared_with_ai_routers_copies_keep_their_text`・`the_guards_find_what_they_look_for`)。
- **写さなかった試験** (持ち込まなかった部品のもの): `the_media_slot_is_held_until_the_child_is_gone` (`arbiter`)・`no_media_tool_is_waited_on_without_a_limit` (core の作り方と ImageMagick)・`only_yt_dlp_keeps_the_network` (`with_network` を呼ぶのはサーバーの `ytdlp.rs` で、`base` には無い)・`the_storage_the_admin_set_is_covered`・`a_directory_holding_the_converters_own_program_is_not_covered`・`what_a_converter_needs_is_not_covered` (`hidden_for`。覆わない置き場は `the_workspace_is_never_covered` に)・内部トークンの 2 つ・`byte_ranges_follow_the_rfc`・core のファイルの表を読む 4 つ・`the_copies_of_the_capped_read_keep_one_test` (指紋に置き換え)・`data_dir` の 1 つ・`env` の 4 つ (読み手を持ち込まない)・`util` の 1 つ・`Accept-Language` の 2 つ。

サーバーに足した 1: `the_media_programs_are_confined_only_where_converters_start` (レビューの D)。ハーネスの `the_harness_reads_no_environment_variable_itself` と `the_queues_guard_finds_what_it_looks_for` には見本を足した (件数は変わらない)。

## 確かめたこと

重いコマンドは、どれも `flock /tmp/claude-heavy.lock systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0` で包み、流す前に空きのメモリ (15 GB 以上) を見た。

- `cd chat/apps/backend-rs && cargo test --workspace --locked --all-features --no-fail-fast` を 3 回: base 75・server 210・harness 217 (ignore 2)・host-contract 17、失敗 0、揺れなし (レビューの前も 3 回: base 67・server 209・harness 220・host-contract 17)。変異のあと `cp -a` で戻したソースは時刻が古く、cargo が変異の成果物を使い続けた (root での 1 回目がそれで落ちた) ので、`touch` で組み直してから流し直した。
- `cargo clippy --workspace --all-targets --no-deps --locked --all-features -- -D warnings`: 警告 0。`cargo check -p <各クレート> --locked` (feature なし) も通る (feature の統一に頼っていない)。
- `cargo build -p ai-chat-server --release --locked`: 通過。`cargo tree -p ai-chat-server -e normal,dev` に `ai-router-core` は 0。
- `Cargo.lock`: `ai-chat-base` が増え、`ai-router-core` と、それだけが引いていた 11 (`argon2`・`password-hash`・`blake2`・`base64ct`・`byteorder`・`tungstenite`・`tokio-tungstenite`・`data-encoding`・`utf-8`・`thiserror` 1.x と `-impl`) が消えた。版の動いたものは無い (`axum` の `multipart` を一度外したときに `spin` が 0.9.9 に上がったので、`cargo update -p spin --precise 0.9.8` で戻した)。
- **root で base の試験** (`ai-router-dev` に試験の実行ファイルを置き、root で `guards` と `source_scan` の 13 件を除く 62 件): 全部通過、`skipped` は 0 (変換の子が利用者 `nobody` を土台に束の uid になる・空のネットワーク・マウントと IPC の名前空間・自分の `/dev`・seccomp・作業場所の権限・群れごと殺す・ffmpeg の入力の守りと 12 形式・環境の proxy を読まないクライアント)。置いたもの (`/root` の実行ファイル・`/run/ai-chat`・`/tmp/ai-chat-convert-tests`) は消した。
- **変異** (1 つずつ入れて試験を流し、戻した。どれも落ちる):

  | 変異 | 落ちた試験 |
  | --- | --- |
  | `ffmpeg_input` を `-i <パス>` に (demuxer と protocol の許可リストなし) | `a_concat_list_naming_another_blob_is_refused`・`no_media_command_bypasses_the_input_guard` |
  | demuxer の許可リストに `concat` を足す | `the_list_leaves_out_the_demuxers_that_open_other_files`・`the_declarations_shared_with_ai_routers_copies_keep_their_text` (concat の一覧は protocol の許可リスト `fd` でまだ断られる) |
  | `egress_proxy` の公開の方針が内部のアドレスも通す | `the_public_policy_refuses_what_is_not_the_public_web` |
  | 上限つきの読み取りの上限を外す | `a_capped_read_keeps_to_its_limit_and_says_so` (`a_body_is_read_only_up_to_its_limit` は終わらない本文を読み続け、包みの上限で止まる) |
  | 作業場所を 0755 で作る | `the_workspace_is_the_converters_alone` |
  | `ScratchPath` がディレクトリを残す | `a_scratch_path_goes_when_dropped_unless_kept` |
  | `converter` が `env_raw` で設定を読む | `the_base_reads_the_environment_only_in_env_and_the_log` |
  | `http` が `std::env::var` を読む | 同上 |
  | ログが `RUST_LOG` を読む | 同上・`the_log_is_set_by_its_own_variables`・`the_base_names_no_user_or_place_but_the_chats` |
  | 本体を固定した試験 (`only_public_addresses_are_public`) の 1 行を変える | `the_tests_shared_with_ai_routers_copies_keep_their_bodies` |
  | `base_builder` から `.no_proxy()` を外す (レビューの A) | `the_clients_read_no_proxy_from_the_environment` (と、その別のプロセスの半分)・`clients_are_made_and_replies_read_in_http_alone` |
  | `http.rs` で `use std::env as e; e::args()` | `the_base_reads_the_environment_only_in_env_and_the_log` |
  | `converter.rs` で `libc::getenv` | 同上 |
  | `http.rs` で `reqwest::Client::default()` | `clients_are_made_and_replies_read_in_http_alone` |
  | `process.rs` で `dbg!` | `the_base_prints_nothing` |
  | `egress_proxy.rs` で `use std::process::Command as Cmd` | `a_program_is_started_by_the_converter_alone` |
  | ハーネスの `http_request.rs` で `use ai_chat_base::{env::environment_names as names_now}` | `the_harness_reads_no_environment_variable_itself` |
  | サーバーの `confines_children` が `can_start` を聞かない (レビューの D) | `the_media_programs_are_confined_only_where_converters_start` |

  番人に足した語は、どれも `the_guards_find_what_they_look_for` (基盤) と `the_harness_reads_no_environment_variable_itself` (ハーネス) の見本で、破る形が見つかり、許す形が見逃されることを確かめている。ハーネスの `use ai_chat_base::{env::env_raw as read_it}` は、`env_raw` が `pub(crate)` になったので組めない。
- **実行ファイル** (レビューの前、release を、手元の模擬の AI-Router (Python の stdlib。capabilities と `/v1/messages` を AI-Router の形で答え、届いた鍵・道具・利用者を記録する) につないだ。root でない):
  - `token create` (方針: 接続 `router`・`builtin:media`・`builtin:web`・`builtin:agent`・`files_bytes`)、`/healthz`。
  - ターン (`end_user: さくら`): `turn_started`・`content` (模擬の答え)・`turn_end`。模擬に届いたのは結び付けた鍵だけ、`metadata.user_id` は `さくら`、道具は `web_search`・`todo_write`・`ask_user`・`tool_search`。`/v1/capabilities` の `tools.names` に `ffmpeg_convert`・`video_frames`・`yt_dlp_*` は無い (`[turns] yt_dlp = true` でも、root でないので出ない: C3 の `confines_children`)。
  - ファイル: `表.csv` を `X-AI-End-User` (percent-encode の `さくら`) で上げ、`input.files` の `chat:<id>` でターンが最後まで流れた。`bob` は 404、`さくら` は中身を読めた。データの置き場は 0700、`chat.db` は 0600。
  - ログ: `AI_CHAT_LOG=debug AI_CHAT_LOG_FORMAT=json RUST_LOG=error` で全部の行が JSON、`DEBUG` が出た。変数なし・`RUST_LOG=debug` では人の読む形で `INFO` まで (`DEBUG` は 0)。ログにトークン・利用者の名・ファイルの名は出ていない。データの置き場を `/tmp` の下に置いたので、覆えないことが `WARN` で 1 行出た (上の「切り直し」)。
- `cd apps/backend-rs && cargo check --workspace --locked --all-targets`: 通過 (`apps/` は変えていない)。
- `scripts/check-pack-crates.sh`: 通過 (crate の tarball の host-contract は `base` に頼らない。スクリプトは変えていない)。
- `python3 -P scripts/check-doc-links.py`・`python3 -P scripts/check-code-doc-refs.py` (`git ls-files` を読むので、まだ追跡していない `base/` は、同じ検査に `git ls-files --others` の `base/` を足して流した)・`python3 -m unittest discover -s scripts/tests`: 通過。

## レビューで直したこと

| 指摘 | 直したこと | 試験・変異 |
| --- | --- | --- |
| A (重い。`base_builder` に `.no_proxy()` が無く、reqwest が `HTTP_PROXY` ほかを読んでいた。`HTTP_PROXY` を立てて起こすと、AI-Router への結び付けたトークンつきの要求が環境の proxy に平文で届いた) | `base_builder` に `.no_proxy()`。`EgressClient` は自分の `Proxy::all` を足す (`proxy` は `no_proxy` の後に効く)。これで「環境変数から読むのはログの 2 つだけ」が事実になる。**AI-Router の `core/src/http.rs` にも同じ穴がある (親が直す)** | `the_clients_read_no_proxy_from_the_environment` (変数は過程のものなので、同じ試験の実行ファイルを proxy の変数を立てた別のプロセスで動かし、3 つのクライアントと egress のクライアントが尋ねた先に届き、変数の名指す待ち受けには何も届かない)。番人が `.no_proxy()` を見る |
| B (番人の部分一致の抜け道) | 上の「番人」。語を足し、別名を字句で読む (`source_tokens` を基盤へ移した)。ハーネスの番人を字句で書き直した | 見本 (基盤 37・10、ハーネス 9・3) と上の変異 |
| C (I1 までの隙間) | 書いた (上の「名前」、方針の I1・V1) | — |
| D (`confines_children` が root だけで決まる) | `can_start` を足し、`root && can_start()` | `the_media_programs_are_confined_only_where_converters_start` |
| E (`DEMUXERS`・`LEFT_OUT`・`fd_input_args`・seccomp の拒否表) | 宣言の指紋 (上の表) と repo-split の行 | `the_declarations_shared_with_ai_routers_copies_keep_their_text` |
| F (`env_raw`・`environment_matching` が `pub`) | `pub(crate)`。サーバーの番人の文と、ハーネスの番人を合わせた | 組めない |
| G (G5 に残る名前の列挙) | 上の「名前」と方針の G5 の行。`CONTAINER_LABEL` と `rag-code-*` は G5 で必ず変える (重大) | — |
| H | `ci.yml` の注釈に `ai-chat-base`・HOME の文 (`User=` の無い root の単位)・V1 の (iii) の「起動を止めない点が同じ」・`http.rs` の注釈の文書名 (repo-split の表・`SD-72` は `security-review-fixes-2026-10-10.md`)・repo-split の「`output_format_args` の 12 形式のうち試験は 9」 | — |

## C7・I1・D1・V1・G5 に送ること (方針の各行に書いた)

- **I1**: 上の「名前」の I1 に要ること (利用者 2 つ・置き場 2 つ・uid の束 3,100,000〜3,104,095 の loopback の規則・`/run/ai-chat` は root が作る)。**I1 までは `[turns] yt_dlp` を切るか、運用者が `meta skuid 3100000-3104095 oifname != "lo" drop` を手で足す** (レビューの C)。`/var/lib/ai-chat-mcp` は持ち主 `ai-chat-mcp` の 0700。チャットサーバーのユニットに `Delegate=yes` (変換の子の cgroup、`prepare_cgroup`)。cgroup の上限 (2048・8G。8G は小さな機械では実質上限なし) を `[turns]` の欄にするか。`AI_CHAT_LOG`・`AI_CHAT_LOG_FORMAT` をユニットの環境に (書かなければ `info` と人の読む形)。起動のときの `sweep_workspaces` を呼ぶ所 (C3 の注記のまま、まだ誰も呼ばない)。同じ機械の RAG-System の `AUTHENTIK_LDAP_GID_START` が 3,000,000 以上だと、LDAP の gid が束の gid (uid と同じ番号) と重なりうる。
- **D1**: `base` は `chat/` の中だけで閉じている (依存に path も AI-Router のクレートも無い、番人)。`Cargo.lock` の AI-Router のクレートは `ai-contract`・`ai-router-client`・`llm-wire` だけ。`base` の注釈が AI-Router の文書の名前 (`security-review-*`・`repo-split-2026-11-02.md` ほか) を指す所を、分けたリポジトリでどう扱うか (写すか、AI-Router の文書と書くか)。
- **V1**: (i) ハーネスの `~` は `HOME` でなくパスワードのデータベースの家 (`sudo -E` のような起動では違いうる。`User=` の無い root の単位では `/root`)。(ii) 変換の子の cgroup の上限は定数。(iii) データの置き場が覆えない場所 (`/tmp` の下など) なら覆わず、ログで言うだけで起動を止めない点が AI-Router と同じ。(iv) AI-Router の側の同じ指紋の番人が入るまで、`ai-router-core` の変更は `base` に届かない。(v) 番人の穴の残り: 指紋は属性 (`#[test]` が無くなる・`#[ignore]` が付く) を見ない、試験の補助 (`closed_directory`・`tempfile` ほか) は指紋の外、CI は root でないので converter の試験のうち 8 つが中身を流さずに通る。(vi) `std::env::temp_dir()` (`TMPDIR`) が、root でないときの変換の子の作業場所と、ハーネスの `run_code` の置き場を決める。`parse_lossy` は読めない指示を stderr に出す。(vii) `Workspace::open` の `O_NOFOLLOW` を外しても落ちる試験が無い (root で確かめられた。変換の uid 自身のファイルへのリンク `ln -s out.png l2` が断られる試験)。指紋が変わるので、AI-Router と同時に足す。(viii) I1 までの yt-dlp の子 (上)。(ix) MCP の SSE・streamable HTTP の口 (`rust-mcp-transport` 0.9.1) は自分で `reqwest::Client::new()` を作るので、環境の proxy を読み、リダイレクトを追う (`client_sse.rs`・`client_streamable_http.rs`)。基盤の外で、この段では直していない。(x) **core にも同じ穴がある (親が直す)**: AI-Router の `core/src/http.rs` の `base_builder` にも `.no_proxy()` が無く、環境の proxy を読む (レビューの A)。
- **G5**: 上の「G5 に残る名前」(`CONTAINER_LABEL` と `rag-code-*` は必ず)。
- **C7**: 無し (サーバーの試験の土台は変えていない。`Clients::new()` と `ai_harness::llm_http` だけ)。

## 残したこと

- **AI-Router の側の番人と `.no_proxy()`**: `apps/` の変更なので親が足す (指紋の表は上、穴は A)。足すまでは、指紋はチャットの側だけが見る。
- **ハーネスのほかの番人の `code_lines`**: 最初の `#[cfg(test)]` から後を読まない (`mcp.rs` は 32 行目まで)。この段では環境変数の番人だけを字句の読み方に替えた。ほかの番人 (`static`・プログラム・返事の読み方・出力・アプリの言葉) は前のまま。
- **cgroup の上限を定数にしたこと**: 設定の欄にするかは I1 (親の判断)。

## 同じコミットに入れたもの (W9 の後、親の依頼)

- [repo-split-2026-11-02.md](repo-split-2026-11-02.md) の SearXNG の行に、W9 ([ai-router-web-search-w9-2026-11-08.md](ai-router-web-search-w9-2026-11-08.md)) でルーターの側がハーネスと違うようになった点 (制御文字を空白にする・答え・情報の箱・候補を固定の版の形で読む・その上限) を書いた。
- 方針の C7 の行に、ハーネスの `searxng.rs` の残り (答えをオブジェクトの JSON の文字列で渡す・情報の箱の題を `infobox` から読まない・`router_search_payload` を `search_answer` に替えれば AI-Router を通す検索でも同じ要約になる) を書いた。直すのは C7。

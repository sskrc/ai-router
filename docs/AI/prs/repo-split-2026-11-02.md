# AI-Router のリポジトリを RAG-System から分けた (2026-11-02)

RAG-System (`sskrc/RAG-System-2`、非公開) の `main` の `1ee600dc87b69d1a1079937dcc4bd13b849adf7a` から、AI-Router の部分を履歴ごと写して、このリポジトリ (`sskrc/ai-router`、非公開) にした。元のリポジトリの履歴は変えていない (`git filter-repo` は `--no-local` の作業用の写しにだけ行った)。元の側の記録は、RAG-System の `docs/AI/prs/ai-router-split-2026-11-02.md` (段 1 の詳しい経緯と、試験の振り分けの台帳) と `docs/AI/plan/open/ai-router-remaining-2026-11-02.md` (D2 の行)。

## 何を持ってきたか

`git filter-repo --paths-from-file` に渡した一覧 (分けた時点のパス。履歴はこのパスのものだけが残る):

- Rust: `apps/backend-rs/` の `Cargo.toml`・`Cargo.lock`・`.cargo/`・`router/` (サーバーとクライアント)・`harness/`・`host-contract/`・`contract/`・`core/` (`rag-core`)
- 画面とパッケージ: `apps/{ai-router-admin,ai-router-sdk-ts,example-minimal-chat,chat-ui,ui-kit,ai-types,e2e-kit}/`
- AI ワーカー: `apps/ai-worker/`
- 配るもの: `deploy/ai-services.json`・`deploy/code-sandbox/`・`deploy/yt-dlp/`
- 文書: `docs/{ai-router,ai-features,AI_Chat,ai-service-protocols}.md`・`docs/ai-service-lifecycle.json`
- 道具: `scripts/{hashed-locks.py,audit-deps.sh,check-doc-links.py,setup/gpu_probe.py,tests/test_gpu_probe.py}`・`setup/constants.json`
- 直下: `.gitignore`・`.npmrc`・`package.json`・`pnpm-workspace.yaml`・`pnpm-lock.yaml`・`README.md`・`CLAUDE.md`
- 記録: `docs/AI/` の `ai-router*`・`ai-harness*` と、コードの注釈が名指す文書 (写しの一覧は `docs/AI/imported-from-rag-system.txt`)

履歴は 527 コミット (元は 1,785。パスで絞ったので、AI-Router に触れたものだけ残る)。パスは元のまま (`apps/backend-rs/…`) で、Cargo の workspace の根は `apps/backend-rs/` のままにした (`include_str!` と試験が `../../../` で読む場所を変えないため)。

## 分けた後に、このリポジトリで直したこと

どれも「RAG-System にだけあるものを読む」所を外す直しで、AI-Router の挙動は変えていない。

- **workspace の根** (`apps/backend-rs/Cargo.toml`): `fs` のパッケージ (と、その依存・`yrs` の差し替え・`[dev-dependencies]`) を外し、メンバーを `core`・`contract`・`host-contract`・`router`・`router/client`・`harness` にした (仮想の workspace、`resolver = "2"`)。`Cargo.lock` は、元の版のまま使われないものを落とした (版は 1 つも動いていない: 454 → 329 の名前と版の組)。`pnpm-lock.yaml` も同じ (1,158 → 684 のパッケージ、版は動かない)。
- **`package.json`**: 名前を `ai-router` に。`pnpm.overrides` は、このリポジトリのロックに無いパッケージのものを落とし (`tinyglobby>picomatch` だけ残る)、`auditConfig` (webtorrent の勧告) を外した。4 つのパッケージ (`ui-kit`・`chat-ui`・`ai-types`・`ai-router-sdk`) の版を `0.1.0` にした。
- **インストーラを読む試験を外した**: `rag-core` の `setup_script.rs` (試験 32 件。`async-setup.sh` と `setup/` を読む)・`router/src/setup_files.rs` (試験 12 件。インストーラが書く設定が AI-Router の読めるものであること) は、インストーラが RAG-System にあるので外した。これらを使っていた試験も、使う所だけ外した: `setup_constants` の `the_installer_carries_the_constants`・`converter` の `the_setup_makes_the_user_named_here`・`convert_broker` の `the_setup_makes_the_broker_named_here` と `the_units_of_rag_ai_do_not_see_each_other_in_proc` (全体)・`a_run_outside_a_pid_namespace_of_its_own_is_refused` (インストーラの確認の 4 行だけ)・`settings` の `the_setup_table_writes_the_defaults_of_the_settings`・harness の `mcp` の `the_setup_makes_the_mcp_user_named_here`。**これらの試験は RAG-System の側では続けて動く間は残る**。インストーラを AI-Router へ移すとき、ここに戻す (持ち越し)。
- **RAG-System の画面の型を書く試験を外した**: `settings` の `the_frontend_types_are_generated_from_the_settings` (`apps/frontend-web/src/types/settings.generated.ts` を書く・突き合わせる)。
- **`fs` の `src/` を歩く番人の調整**: `rag-core` の番人のうち `src/` (RAG-System のバックエンド) のファイルを名指す表を持つもの (`logging` の `println!` の許可表・`http` の `BOUNDED_READ_FILES`) は、あるファイルだけを見る形にした。`source_scan` は元から、あるディレクトリだけを歩く形にして持ってきた。
- **文書のリンク**: `docs/ai-router.md` ほかの `setup.md`・`architecture.md` へのリンクは、RAG-System の同じ文書の URL にした (インストーラの手順は向こうにある)。`scripts/check-doc-links.py` は、写した記録 (`docs/AI/imported-from-rag-system.txt`) を読まない。`scripts/check-code-doc-refs.py` を足した。`scripts/dead-pub-scan.sh` (バックエンドの `src/` の道具) は持ってこなかった。
- **`apps/ai-worker/tests`**: 試験が `setup/host/10-settings.sh` の表から、ワーカーの env の既定値を読んでいた (`table_env.py`)。表はインストーラの持ち物なので、`a` の印の 10 行の写し (`tests/worker-settings-rows.txt`) を読むようにし、同じ指紋を両側の試験が持つ (下の表)。
- **`.cargo/audit.toml`**: `rsa` (このリポジトリには無い) の除外を落とし、`users` の除外の理由を `core/src/converter.rs` のものに書き直した。
- **CI** (`.github/workflows/ci.yml`)・`README.md`・`CLAUDE.md`・`docs/AI/README.md`・`scripts/pack-packages.sh` (Release に載せるパッケージの tarball と `SHA256SUMS`)。

## ずれの恐れがある写し

片方を直したら、もう片方も直す。「試験」は、両側に同じ形で置いた、同じ内容であることを見る試験。

チャットの基盤 (`ai-chat-base`、B1) の行は、両側が同じ表 (ファイル・試験か宣言の名前・本文の指紋) を持つ。チャットの側は `chat/apps/backend-rs/base/src/guards.rs`、AI-Router の側は `apps/backend-rs/core/src/guards.rs` で、本文の読み方 (`test_body`・`declaration`・`fingerprint`) も同じ字句にしてある。AI-Router の側の表が落ちたら、その行の写しを見て、同じ変更を `chat/apps/backend-rs/base` に入れてから、両方の表の指紋を替える。指紋は試験の属性を見ないので、AI-Router の側は、その試験が `#[test]` か `#[tokio::test]` で、`#[ignore]` や `#[cfg]` で止まっていないことも見る。D1 で `chat/` が別のリポジトリになるまでは、AI-Router の側の `the_chats_copies_are_this_crates` がチャットの写しを直に読み、本文・宣言・表・読み方が同じで、チャットの側の試験も走ることを見る。`chat/` が無ければ `skipped` と言って戻り、表だけが残る ([ai-router-copies-guard-2026-11-08.md](ai-router-copies-guard-2026-11-08.md))。

| こちら | あちら (RAG-System) | 何の写しか | 試験 |
| --- | --- | --- | --- |
| `apps/backend-rs/router/client/src/body.rs`・`core/src/http.rs`・`llm-wire/src/http.rs` (L1 で足した) の上限付きの読み取り | 同じファイル (`rag-core` の `http.rs`) | 上限付きの本文の読み取り | `a_capped_read_keeps_to_its_limit_and_says_so` がどれの `mod tests` にも |
| `apps/e2e-kit/chrome.mjs` | `apps/frontend-web/e2e/lib.mjs` の汎用の半分 | headless Chrome の道具 | 25 個の宣言の指紋 (`ff5345c40dea3a76`): `ai-router-admin/src/e2eKitCopy.test.ts` と、向こうの `e2eLibCopy.test.ts` |
| `chat/apps/e2e-kit/chrome.mjs` (P4 で足した、[chat-product-split-p-2026-11-08.md](chat-product-split-p-2026-11-08.md)) | `apps/e2e-kit/chrome.mjs` (AI-Router の管理画面の e2e が使う) と RAG-System の `apps/frontend-web/e2e/lib.mjs` の汎用の半分 | headless Chrome の道具 | 同じ 25 個の宣言の指紋 (`ff5345c40dea3a76`): `chat/apps/chat-ui/src/__tests__/e2eKitCopy.test.ts` |
| `apps/chat-ui/src/__tests__/sourceGraph.ts` の `specifiersOfText` | `apps/frontend-web/src/__tests__/sourceImports.ts` | import の読み取り | 同じ 12 形の事例: `sourceGraphCopy.test.ts` と向こうの `sourceImportsCopy.test.ts` |
| `apps/backend-rs/router/src/speech_text.rs` の `parse`・`seconds` | `src/services/speech/wav.rs` (RAG-System) | PCM の WAV のヘッダー | 同じ試験が両方に元からある。向こうが `seconds` だけを使うので、AI-Router の返答に長さを持たせて向こうの写しを消せる (持ち越し) |
| `apps/backend-rs/router/src/db.rs` の `PRAGMAS` | `src/stores/db.rs` の `CONNECTION_PRAGMAS` | SQLite の接続の PRAGMA | 足していない (値が違ってよい)。3 行を変えるときは両方を見る |
| `apps/ai-worker/tests/worker-settings-rows.txt` | `setup/host/10-settings.sh` の `a` の印の 10 行 | ワーカーの env の既定値の表 | 指紋 `e3e6f44971488e91`: `tests/test_worker_settings_rows_copy.py` と、向こうの `scripts/tests/test_worker_rows_copy.py` |
| `setup/constants.json`・`scripts/setup/gpu_probe.py` | 同じパス (インストーラの原本) | `rag-core` が `include_str!` で読む値と GPU の検出 | 足していない。インストーラを移すまで、向こうが原本で、ここは写し。向こうで変えたらここへも |
| `apps/backend-rs/router/src/search/searxng.rs` (W1 で足した、[ai-router-web-search-w1-2026-11-07.md](ai-router-web-search-w1-2026-11-07.md)) | RAG-System でなく、チャットのハーネスの `chat/apps/backend-rs/harness/src/searxng.rs` (D1 で ai-chat のリポジトリへ。AI-Router を使わないチャットサーバーのために残る) | SearXNG の JSON の読み方と、文の整え (`clean_text`・`engine_text`・`field_clean_any`) | `a_searxng_answer_is_read_and_tidied` が両方に (ハーネスの側は C3 で足した、[chat-product-split-c3-2026-11-08.md](chat-product-split-c3-2026-11-08.md))。`thumbnail_src` もどちらも読む W9 ([ai-router-web-search-w9-2026-11-08.md](ai-router-web-search-w9-2026-11-08.md)) から、ルーターの側はハーネスと違う: 文の制御文字を空白にする (`clean_text`)・答え・情報の箱・候補を、インストーラが固定する SearXNG の版の形 (答えはオブジェクトの `answer`、情報の箱の題は `infobox`) で読む・その上限 (答え 3・240 字、情報の箱 3・題 120 字・本文 220 字、候補 5・160 字。数はハーネスのもの)。ハーネスは制御文字を通し、答えを `clean_text_value` (オブジェクトの JSON の文字列) で、情報の箱の題を `label`・`title` から読む (C7 で揃える。方針の C7 の行)。同じ試験は両方で通るが、この違いを見る試験はまだ無い |
| `chat/apps/backend-rs/base/src/ffmpeg.rs` の変換の形式の表 `CONVERSIONS` の muxer の列 (C3 でサーバーの `turns/media.rs` の `CONVERT_FORMATS` に写し、B1 で `base` の 1 つの表にまとめた、[chat-product-split-c3-2026-11-08.md](chat-product-split-c3-2026-11-08.md)・[chat-product-split-b1-2026-11-08.md](chat-product-split-b1-2026-11-08.md)) | `apps/backend-rs/core/src/ffmpeg.rs` の `output_format_args` (チャットは `ai-router-core` を読まない) | 変換の形式ごとの、記述子に書く muxer | 同じ名前の試験 `every_conversion_target_is_written_through_a_descriptor` が両方に (AI-Router の試験は `output_format_args` の 12 形式のうち 9 (`mkv`・`m4a`・`opus` が無い)、チャットは表の 12 形式の全部を書いて読み戻す。サーバーの `turns/media.rs` にも同じ名前で、`run_ffmpeg` を通す試験がある)。片方の形式や muxer を変えたら、もう片方も見る |
| `chat/apps/backend-rs/base/src/ffmpeg.rs` の `DEMUXERS`・`LEFT_OUT`・`fd_input_args` と、`base/src/converter_sandbox.rs` の seccomp の `DENIED`・`NO_USER_NAMESPACE`・`program` (B1、[chat-product-split-b1-2026-11-08.md](chat-product-split-b1-2026-11-08.md)) | AI-Router の `apps/backend-rs/core/src/ffmpeg.rs`・`converter_sandbox.rs` の同じ名前の宣言 | ffmpeg の入力の守り (選んでよい demuxer・外した demuxer・入力を記述子と `fd` の protocol だけで開く引数) と、変換の子が断られるシステムコール。concat の一覧で別のファイルを読ませる攻撃を止める本体なので、いちばんずれて困る写し。ずれると、片方だけが別のファイルを開く demuxer を許し、片方だけが新しいユーザー名前空間や io_uring を許す | 宣言の本文 (`const <名前>:`・`fn <名前>(` から終わりまで、行を trim し、空行と注釈の行を除く) の SHA-256 の先頭 16 桁: `9c6d0db8621547d8`・`ac636d7c8212ebb5`・`87201777931d2d78`・`15915a574e721180`・`8b76eba1d90346fe`・`257be03d6c4ae7bb` (チャットの側は `base/src/guards.rs` の `the_declarations_shared_with_ai_routers_copies_keep_their_text`、AI-Router の側は `core/src/guards.rs` の `the_declarations_shared_with_the_chats_copies_keep_their_text`。11-08、[ai-router-copies-guard-2026-11-08.md](ai-router-copies-guard-2026-11-08.md)) |
| `chat/apps/backend-rs/base/src/http.rs` の上限付きの読み取り (B1 で足した 4 つ目の写し) | RAG-System でなく、AI-Router の `apps/backend-rs/core/src/http.rs`・`router/client/src/body.rs`・`llm-wire/src/http.rs` (上の 1 行目) | 上限付きの本文の読み取り。ずれると、片方だけが上限を超えて読む (終わらない本文でメモリを使い切る) | `a_capped_read_keeps_to_its_limit_and_says_so` (指紋 `c619f309e62390a7`、4 つの写しで同じ)・`a_body_is_read_only_up_to_its_limit` (`d4a5f09ee94cbfa9`)。チャットの側は `base/src/guards.rs` の `the_tests_shared_with_ai_routers_copies_keep_their_bodies` が本文 (行を trim して空行を除いたもの) の SHA-256 の先頭 16 桁で固定する。AI-Router の側は、`core/src/http.rs` の `the_copies_of_the_capped_read_keep_one_test` が AI-Router の中の 3 つの写しを比べ、`core/src/guards.rs` の `the_tests_shared_with_the_chats_copies_keep_their_bodies` が `core` の写しを同じ表で固定する (11-08、[ai-router-copies-guard-2026-11-08.md](ai-router-copies-guard-2026-11-08.md))。環境の proxy を読まない決まり (`base_builder` の `.no_proxy()`、B1 のレビューの A) は両方にある。AI-Router の側は 11-08 に足した ([ai-router-no-proxy-2026-11-08.md](ai-router-no-proxy-2026-11-08.md)。Drive の blocking のクライアントにも)。試験は別々に書いた (`the_clients_read_no_proxy_from_the_environment` が両方にあるが、クライアントの数が違うので指紋は取らない) |
| `chat/apps/backend-rs/base/src/egress_proxy.rs` (B1) | AI-Router の `apps/backend-rs/core/src/egress_proxy.rs` | モデルの要求と yt-dlp が通る、公開のアドレスの 80/443 だけを通す proxy (写したまま。冒頭の注釈だけ違う)。ずれると、片方だけが内部のアドレスやほかのポートに出られる | `only_public_addresses_are_public`・`the_public_policy_refuses_what_is_not_the_public_web`・`an_allowed_destination_is_carried`・`a_redirect_to_a_refused_destination_does_not_get_through`・`dropping_the_proxy_stops_it` を同じ本文で (指紋は `base/src/guards.rs` の表と、AI-Router の側の `core/src/guards.rs` の同じ表) |
| `chat/apps/backend-rs/base/src/scratch.rs` の `ScratchPath` (B1) | AI-Router の `apps/backend-rs/core/src/scratch.rs` | 落ちると消える一時のファイルと置き場。ずれると、片方だけが失敗や取り消しの道で一時のものを残す | `a_scratch_path_goes_when_dropped_unless_kept` を同じ本文で (`c9dc415fe7875f98`。両側の `guards.rs` の表) |
| `chat/apps/backend-rs/base/src/converter.rs`・`converter_sandbox.rs` (B1) | AI-Router の `apps/backend-rs/core/src/converter.rs`・`converter_sandbox.rs` | 変換の子の封じ込め (束の uid・空のネットワーク・cgroup と rlimit・マウントと IPC の名前空間・自分の `/dev`・seccomp・作業場所)。チャットは GPU・変換の仲立ち・`arbiter::media`・アプリの保存先の覆いを持たず、利用者・置き場・uid の束はチャットの名前 (束は 3,100,000〜3,104,095 で、AI-Router の 3,000,000〜3,004,095 と重ねない: `the_pool_is_not_ai_routers`)。ずれると、片方の封じ込めの穴がもう片方に残る | `converter.rs` の 15 (`a_converter_has_no_network`・`each_workspace_runs_as_a_uid_of_its_own`・`a_converter_starts_with_an_emptied_environment`・`the_data_directory_is_out_of_the_converters_reach`・`what_a_converter_leaves_in_ipc_goes_with_it`・`a_converter_cannot_make_a_user_namespace` ほか) と `converter_sandbox.rs` の `a_world_writable_directory_is_found_wherever_the_search_reaches` を同じ本文で (指紋は `base/src/guards.rs` の表)。root のときだけ動くものが多い (`ai-router-dev` で root で流す)。AI-Router の側は `core/src/guards.rs` の同じ表。束が重ならないことは両側が見る (チャットの `the_pool_is_not_ai_routers`、AI-Router の `the_pool_is_not_the_chats`。AI-Router の側は、D1 まではチャットの `base/src/converter.rs` の定数も読む)。`Workspace::open` の `O_NOFOLLOW` だけが断る形 (変換の uid 自身のファイルへのリンク) の試験 `a_link_to_the_converters_own_file_is_not_followed` は、11-08 に AI-Router の側にだけ足した。チャットの側に同じ本文で足すとき (V1)、両方の表に行を足す |
| `apps/backend-rs/core/` の基盤 (`env`・`http`・`process`・`scratch`・`converter*`・`ffmpeg`・`language`・`config` ほか。RN3 で消した写しは [ai-router-rag-remnants-rn3-2026-11-07.md](ai-router-rag-remnants-rn3-2026-11-07.md)) | 同じ `rag-core` | 2 つのリポジトリで別々に直される基盤 | 上の `http` が最初の例。ずれて困るもの (`converter`・`scratch`・`http`) は、同じ形の試験を 1 つずつ足すか、共通のクレートにする (持ち越し) |

## 確かめたこと (2026-11-02、分けた直後の `main`)

- `cargo test --workspace --locked`: 1,011 件が通る (失敗 0)。`cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`・`cargo check --workspace --bins --locked`: 警告 0。
- `pnpm install --frozen-lockfile`、`ui-kit`・`chat-ui` の ESLint・tsc・vitest、`chat-ui` の `build`・`build:bundle`、`ai-types` の tsc、管理画面・SDK の ESLint・tsc・vitest・`build`、最小の例の ESLint・tsc: 全部通る。`chat-ui` の `check:example` (headless Chrome)・最小の例の `check:example` (本物の `ai_router`)・管理画面の e2e (本物の `ai_router` と `dist/`) も通る。
- `apps/ai-worker/tests`: 143 件が通る (飛ぶのは 10 件で、元と同じ)。`scripts/tests`・`scripts/hashed-locks.py check` (uv 0.13.1)・`scripts/check-doc-links.py`・`scripts/check-code-doc-refs.py`: 通る。
- `cargo audit`: 勧告が 16 件出る (`zstd-safe`・`rustls`・`quinn-proto`・`zip` ほか、2026-10 に出たもの)。元の RAG-System は同じ勧告で 17 件 (`fuser` が 1 件多い) で、分けたこととは関係ない。CI の `audit` のジョブは、直すまで落ちる。直し方は別の依頼にする。
- GitHub の Actions は課金の都合で動かせない間は走らない。`.github/workflows/ci.yml` は、手元で流したものと同じコマンドで書いてある。

## 持ち越し

- **インストーラ** (`async-setup.sh`・`setup/`) の AI-Router の部分 (`setup/host/65-ai-router.sh`・`setup/container/92-ai-router.sh`・`setup/lib/ai-services.sh`)、AI-Router の設定ファイルを検査する試験 (上の外した試験)、`ai-worker` の venv の組み立て、AI の束 (llama.cpp・whisper.cpp・モデル) の配布は、RAG-System に残っている。AI-Router を入れるには、RAG-System のインストーラの `INSTALL_AI_ROUTER` の道を使う。移すときに、外した試験をここへ戻す。
- `speech_text.rs` と `wav.rs` の写しを消す (AI-Router の返答に長さを持たせる)。
- 基盤 (`rag-core`) の写しの扱い (共通のクレートにするか)。
- `cargo audit` の勧告 (上)。
- 元のリポジトリの open の記録のうち AI-Router のもの (`ai-router-security-fixes-remaining-2026-11-02.md` ほか) は、向こうが正。ここへ動かすときに、この文書の名前を指す。

# AI-Router から RAG-System の名残を取る (2026-11-07)

> 注 (2026-11-15): ui-kit (`sskrc/ui-kit`・`@sskrc/ui-kit`) は **2026-11-14 に解体した** ([ui-kit-dissolution-2026-11-14.md](../done/ui-kit-dissolution-2026-11-14.md))。ai-chat の chat-ui は自己完結し (`--chat-*` の色と自分のソースだけ)、AI-Router の管理画面・RAG-System も自分の部品を持つ。`sskrc/ui-kit` はアーカイブした (読み取り専用)。以下の ui-kit の記述は、書いた日の決めと事実で、直していない。

元の調査: [rag-system-remnants-2026-11-07.md](../../research/open/rag-system-remnants-2026-11-07.md) の §2。
チャットの側の名残は、チャットを分ける方針 [chat-product-split-2026-11-07.md](chat-product-split-2026-11-07.md) の段 G が持つ。
実行するエージェントへのプロンプト (サブエージェントへの分け方を含む): [ai-chat-split-prompts-2026-11-07.md](ai-chat-split-prompts-2026-11-07.md)。

## 前提 (2026-11-07、利用者)

AI-Router は多くの呼び手が使う基盤であり、RAG-System はそのうちの 1 つに過ぎない。そこで、**AI-Router のコード・設定・インストーラ・文書は、特定のアプリを知らない**ことにする。RAG-System は、文書の中で「つなぐアプリの例」として出てよい。

移行の道は作らない (古い名前を読む互換・置き場の引っ越しの処理を書かない)。dev のコンテナは作り直す。利用者の方針 (2026-10-16) のとおりである。

## 1. 名前の決め方

| 今 | これから | 理由 |
| --- | --- | --- |
| クレート `rag-core` | `ai-router-core` | RAG-System にも別の中身の `rag-core` がある。同じ名前のクレートが 2 つ 1 つのビルドに入る形を、名前から無くす |
| 環境変数 `RAG_*` | `AI_ROUTER_*` | セットアップの値は既に `AI_ROUTER_*` (`AI_ROUTER_URL` など)。1 つの接頭辞にそろえる |
| `/opt/rag-system`・`/var/lib/rag-system`・`/etc/rag-system`・`/run/rag-system` | `/opt/ai-router`・`/var/lib/ai-router`・`/etc/ai-router`・`/run/ai-router` | 設定ファイル (`/etc/ai-router/ai-router.toml`) とビルドの場所 (`/opt/ai-router`) は、既にこの名前 |
| 利用者・グループ `rag-convert`・`rag-data`・`rag-ai`・`rag-native-*` ほか | `ai-router-` を付けた名前 | 同じ機械に RAG-System も入れると、今は同じ名前の利用者と置き場を 2 つのプロダクトが分け合う。RS-4 (子から隠す範囲) の前提も、名前が分かれれば単純になる |
| Python のプロジェクト `rag-ai-worker` | `ai-router-worker` | |
| 試験の旗 `RAG_WRITE_GENERATED`・`RAG_TEST_*` | `AI_ROUTER_WRITE_GENERATED`・`AI_ROUTER_TEST_*` | |

チャットに移るもの (`RAG_MCP_*`・`rag-mcp`・`rag-code-sandbox`・`rag-yt-dlp`・`CONTAINER_LABEL`) は、この方針では変えない。チャットの方針の段 G5 が、チャットの名前に替える。

## 2. インストーラが RAG-System を知らないようにする

- RAG-System 用のトークン `rag-system`・`rag-index` を既定で作るのをやめる (`setup/host/65-tokens.sh` の `RAG_SYSTEM_TOKEN_NAMES`・`ai-router-deploy.toml.example` の問い)。
- 代わりに、アプリのトークンを作る一般の手順を置く。名前は運用者が付け、方針は型 (`app`・`index` など、今の 2 つの方針を一般の名前にしたもの) から選ぶ。
- `setup/host/70-summary.sh` は「アプリをつなぐには」を出す。
- `docs/connect-rag-system.md` は、RAG-System のリポジトリへ移す。RAG-System のつなぎ方は、つなぐ側が持つ文書だからである。ここには「アプリをつなぐ」の一般の文書を置き、RAG-System はその例として名前だけ出す。

## 3. 使われていない写しを消す

調査 §2 の「外から読まれない部品」を 1 つずつ確かめ、AI-Router が使わないものを消す。RAG-System の本体を指すコード (`rag-backend`・`RAG_BACKEND_ENV`・`/etc/rag-system/backend.env`) も、同じ段で消すか、AI-Router のものに直す。

確かめ方: 消してから、`cargo build --workspace`・`cargo test --workspace`・clippy を通す。調査の一覧はまとめた import を拾っていないので、一覧だけを見て消さない。

コードを読み直して分かった違い (RN3、2026-11-07):

- `RAG_BACKEND_ENV` (`core/src/native_binaries.rs`) は RAG-System の本体ではない。中身は `RAG_NATIVE_BACKEND` で、native バイナリの計算バックエンド (cuda・vulkan ほか) の既定を読む。セットアップの設定の表にある、AI-Router の変数である。消さずに、RN4 で名前を替える。
- `core/src/backend_runtime.rs` の `rag-backend-runtime-` は、試験の一時的なディレクトリの名前 (`backend_runtime` の前に `rag-`) で、RAG-System の本体を指していない。
- 調査の候補のうち `audit`・`external_services`・`text_tokens`・`loopback_owner` は、一覧に無い RAG-System の部品 (設定の表 `settings!` の行・`transcription::moment_for_query_ms`・`arbiter::media::RemoteGate`) か、AI-Router が使う部品 (`loopback_owner::is_loopback_url` を読む `arbiter::local_group`) が読むので残した。`inode` は大半を消して、`config::BackendConfig::acl` が読む `Permission` だけを残した。何が残ったかは [ai-router-rag-remnants-rn3-2026-11-07.md](../../prs/ai-router-rag-remnants-rn3-2026-11-07.md) の「残したこと」で、持ち越しは RN13。

## 4. 番人

AI-Router のコード・設定・インストーラが、アプリの名前を言わないことを試験で守る。ハーネスの `the_harness_says_nothing_of_the_app` (`harness/src/guards.rs:168`) と同じ形にする。

- 語: `RAG-System`・`rag-system`・`rag-`・`RAG_`・`rag_core`
- 範囲: `apps/backend-rs` (チャットに移る `harness`・`router/src/turns`・`chat/` は、チャットの方針の A1 まで外す)・`apps/ai-worker`・`setup`・`deploy`・`scripts`
- `docs/AI` は記録なので見ない

## 5. 画面のパッケージ

- **`ui-kit` の置き場 (U-1)。** `ui-kit` は AI-Router のプロダクトではない。RAG-System の画面 (213 ファイル)・chat-ui・チャットの管理画面・AI-Router の管理画面の 4 つが使う、部品の集まりである。AI-Router のリポジトリに置くと、RAG-System とチャットは、見た目を直すたびに GPU の基盤の Release を待つことになる。チャットのハーネスを AI-Router から出したのと同じ理由で、**独立のリポジトリ `sskrc/ui-kit` (非公開) に移す** (U-1)。手元は `~/Desktop/ui-kit`。
- RN9 で分かった違い (2026-11-07): キットを読むのは管理画面だけでなく chat-ui もで、どちらも Release の tarball (`ui-kit-assets.manifest.json`、`vendor/ui-kit/`) を `pnpm.overrides` の `file:` で読み、依存は版 (`0.2.0`) で書く (chat-ui の tarball が取る側に言う形を変えないため)。キットにあった試験の道具 `testing/routerSource` (AI-Router の Rust を読む) は、キットがアプリを知らないので `@sskrc/ai-router-types` に移した。`scripts/hashed-locks.py` の `PROJECTS` には ui-kit の行が元から無かった。インストーラも、管理画面の組み立てのために tarball を送る形にした。詳しくは [RN9 の記録](../../prs/ai-router-rag-remnants-rn9-2026-11-07.md)。
- **パッケージの scope (U-2)。** 今の `@rag-system` は、ui-kit・chat-ui・ai-types・SDK のすべてに付いている。どのプロダクトにも合わない。scope は **`@sskrc`** にそろえる (U-2)。3 つのリポジトリの持ち主の名前で、どのプロダクトにも偏らない。パッケージは npm に出さず Release の tarball で配るので、持ち主の名前で足りる。名前は `@sskrc/ui-kit`・`@sskrc/ai-router-types` (今の ai-types のうち AI-Router の分)・`@sskrc/chat-ui`・`@sskrc/chat-sdk`・`@sskrc/chat-types` になる。

## 6. 順番

チャットを分ける方針とは、同じファイルを触る。そこで、**名前の段 (RN1〜RN7) を、チャットの方針の C0 より前に済ませる**。理由は 3 つある。

1. チャットの分割では基盤を写す (チャットの方針の B1)。先に名前を変えておけば、写すものが最後の名前になる。
2. RAG-System の切り替え (scope の import・資産の表) が、チャットの切り替え (チャットの方針の S2) と一緒に 1 回で済む。そのため、`ui-kit` を移す段 (RN9) は、チャットの方針の D1 より前に済ませる。
3. 分割の作業と名前の変更が、同じファイルを同時に変えない。

チャットの方針の R1〜R4 (互換 API の拡張) は、名前の段と並べて進めてよい。L1 (`llm-wire` を切る) は RN2 の後にする。

## 7. 決めたこと (2026-11-07、推奨のとおり)

利用者が「推奨で良い」とした。リポジトリを作ることだけは、実行の直前に改めて確かめる。

| 番号 | 決めたこと | 実行の前に確かめること |
| --- | --- | --- |
| U-1 | `ui-kit` は独立のリポジトリ `sskrc/ui-kit` (非公開) に移す。手元は `~/Desktop/ui-kit` | リポジトリを作ることと push (RN9 の直前) |
| U-2 | パッケージの scope は `@sskrc` (チャットの方針の N-1 の名前 ai-chat と合わせて決めた) | なし |

## 8. 段と進捗

✅ は、検証が通ってから付ける。RAG-System の段 (RN12) は RAG-System のリポジトリで行い、記録はそちらの `prs/` に書く。

| 番号 | 内容 | 先に要る | 状態 |
| --- | --- | --- | --- |
| RN1 | インストーラが RAG-System を知らないようにする (§2)。`docs/connect-rag-system.md` を RAG-System へ移し、「アプリをつなぐ」の一般の文書を置く | | ✅ 2026-11-07。`cargo test --workspace --locked` 全部通過・`scripts/check-shell.sh` OK (shellcheck 0.11)・`unittest` 16 件 OK・`check-settings-example.py` OK・`check-doc-links.py` 0 broken・`check-code-doc-refs.py` OK。実機 (LXD での作成) は RN11。RAG-System 側へ移す元は [ai-router-rag-remnants-rn1-2026-11-07.md](../../prs/ai-router-rag-remnants-rn1-2026-11-07.md) |
| RN2 | クレート `rag-core` → `ai-router-core` | | ✅ 2026-11-07。`cargo test --workspace --locked` 全部通過・clippy (`-D warnings`) 警告 0・`check-pack-crates.sh` OK・`check-shell.sh` OK・`unittest` 16 件 OK・`check-doc-links.py` 0 broken・`check-code-doc-refs.py` OK。記録は [ai-router-rag-remnants-rn2-2026-11-07.md](../../prs/ai-router-rag-remnants-rn2-2026-11-07.md) |
| RN3 | 使われていない写しと、RAG-System の本体を指すコードを消す (§3) | RN2 | ✅ 2026-11-07。`cargo build --workspace --locked` OK・`cargo test --workspace --locked` 全部通過・clippy (`-D warnings`) 警告 0・`check-pack-crates.sh` OK・`check-shell.sh` OK (shellcheck 0.11)・`check-doc-links.py` 0 broken・`check-code-doc-refs.py` OK。残したものは RN13。記録は [ai-router-rag-remnants-rn3-2026-11-07.md](../../prs/ai-router-rag-remnants-rn3-2026-11-07.md) |
| RN4 | 環境変数 `RAG_*` → `AI_ROUTER_*` (試験だけの名前も。チャットに移るものは除く) | RN3 | ✅ 2026-11-07。`AI_ROUTER_WRITE_GENERATED=1 cargo test --workspace --locked` 全部通過・clippy 警告 0・`check-shell.sh` (shellcheck 0.11)・`unittest discover -s scripts/tests`・`check-settings-example.py`・`check-doc-links.py`・`check-code-doc-refs.py` OK。`RAG_DATA_DIR` は既存の `AI_ROUTER_DATA_DIR` に 1 つにまとめた。記録は [ai-router-rag-remnants-rn4-2026-11-07.md](../../prs/ai-router-rag-remnants-rn4-2026-11-07.md) |
| RN5 | 置き場のパスを `ai-router` の名前にする | RN3 | ✅ 2026-11-07。setup・deploy は既に `ai-router` の名前で、残っていたコードの既定値・試験の期待・コメントを替えた。`cargo test --workspace --locked`・clippy・`check-shell.sh`・`scripts/tests`・`check-settings-example.py` OK。記録は [ai-router-rag-remnants-rn5-2026-11-07.md](../../prs/ai-router-rag-remnants-rn5-2026-11-07.md) |
| RN6 | 利用者・グループ・Python のプロジェクトの名前。書き出した一覧 (`locks/*.txt`)・nftables の持ち主の表も | RN5 | ✅ 2026-11-07。利用者・グループ・ユニット・nftables の表は既に `ai-` 接頭辞 (`CLAUDE.md` の約束) で、`ai-router-` には替えなかった (理由は記録)。`rag-ai-worker` → `ai-router-worker` (`uv.lock`・`locks/*.txt`)・`rag_convert_run` → `ai_convert_run`・`rag-convert-` → `ai-convert-`・注と試験の `rag-index`・`rag-ai` (RN13 の ⑨ は済み)。`cargo test --workspace --locked`・clippy・`check-shell.sh`・`scripts/tests`・`check-settings-example.py`・`hashed-locks.py --uv 0.13.5 check` rc 0。語の残りの数えは記録に。記録は [ai-router-rag-remnants-rn6-2026-11-07.md](../../prs/ai-router-rag-remnants-rn6-2026-11-07.md) |
| RN7 | 番人 (§4) | RN1・RN4〜RN6 | ✅ 2026-11-07。`router/src/guards.rs` の `ai_router_says_nothing_of_the_app_that_calls_it`。`cargo test --workspace --locked` 全部通過・clippy 警告 0・`check-shell.sh` OK・`scripts/tests` OK・`check-settings-example.py`・`check-doc-links.py`・`check-code-doc-refs.py` OK。わざと語を入れると落ちることを 3 か所で確かめて戻した。例外 (G5・A1・RN8 で外れる) と言い換えは [記録](../../prs/ai-router-rag-remnants-rn7-2026-11-07.md) |
| RN8 | パッケージの scope を `@sskrc` に替える (`@sskrc/ui-kit`・`@sskrc/ai-router-types`。管理画面の import も) | | ✅ 2026-11-07。ui-kit・ai-types の ESLint・tsc・vitest・build (ui-kit 216・chat-ui 310・管理画面 47・SDK 71 件)・`cargo test --workspace --locked`・clippy・`check-pack-crates.sh`・`pack-packages.sh` (tarball の名前と中身)・`check-doc-links.py`・`check-code-doc-refs.py` 通過。番人の例外 `@rag-system/` 2 件は外した。チャットの 3 つの名前 (chat-ui・SDK・例) は P1・P2 まで `@rag-system` のまま。[記録](../../prs/ai-router-rag-remnants-rn8-2026-11-07.md) |
| RN9 | `ui-kit` を独立のリポジトリ `sskrc/ui-kit` へ移す (`filter-repo` で履歴ごと。作る前に利用者に確かめる)。v0.1.0 の Release を出し、AI-Router の管理画面はその Release から読む | RN8 | ✅ 2026-11-07。`sskrc/ui-kit` (非公開) を作り、`v0.1.0` の Release (`sskrc-ui-kit-0.2.0.tgz`) を出した。ui-kit を別の場所に clone して `pnpm install --frozen-lockfile`・ESLint・tsc・vitest 217 件・`pack.sh`。AI-Router は `ui-kit-assets.manifest.json` の tarball を読む: `pnpm install --frozen-lockfile`・ESLint・tsc・vitest (管理画面 47・chat-ui 310・SDK 71)・build (管理画面・chat-ui・束・SDK)・chat-ui の `check:example`・管理画面の e2e・`pack-packages.sh`・`scripts/tests` 21 件・`check-shell.sh`・`check-doc-links.py`・`check-code-doc-refs.py`・`cargo test --workspace --locked`。Release の URL・sha256・sha512 と、ui-kit を直して届ける手順は [記録](../../prs/ai-router-rag-remnants-rn9-2026-11-07.md) |
| RN10 | 文書: `README.md`・`docs/ai-router.md`・`setup.md`・`ai-features.md`・`ai-service-protocols.md` で、RAG-System を「つなぐアプリの例」にとどめる。`docs/AI_Chat.md` はチャットのリポジトリへ (チャットの方針の V2) | RN1〜RN9 | ✅ 2026-11-08。RAG-System を例に出すのは `connect-apps.md` の「つなぐアプリの例」・`README.md` の歴史の 1 文・`ai-features.md` の案内だけにした (`ai-router.md` の「RAG-System からつなぐ」は「アプリからつなぐ」に)。持ち越しの古い記述 (`@sskrc/chat-ui`・チャットの型・`rate_per_minute`・`X:` の行・楽譜の `warnings`・`llm-wire` と拡張の見出し・`apps/ui-kit`・`AI_CONTAINER_DATA_DIR` の 0700・`turns-frozen`) も直した。`check-doc-links.py` 0 broken・`check-code-doc-refs.py` OK・`scripts/tests` 24 件・`cargo test -p ai-router --lib -- guards` 6 件 (RN7 の番人を含む)・`rg` の残りはチャットに移るもの (`rag-code-sandbox`・`rag-mcp`・`@rag-system/ai-router-sdk`) だけ。`ai-features.md` の前半は呼ぶ側の説明の写しで、外すかは親が決める。記録は [ai-router-rag-remnants-rn10-2026-11-08.md](../../prs/ai-router-rag-remnants-rn10-2026-11-08.md) |
| RN11 | dev: `ai-router-dev` を作り直して確かめる (名前が変わるので、上書きでなく作り直す)。RAG-System の dev から `/v1/capabilities`・埋め込み・窓が通ること | RN4〜RN6 | ✅ 2026-11-07。古いコンテナを消して HEAD (a92f9d6) の clean な clone から `--dev` で作り直し、全部の段が rc=0 (2 回目も通り、トークンは残る)。`AI_ROUTER_APP_TOKENS` で作ったトークンを `rag-system-dev` の `backend.env` に入れ直し、そこから `/v1/capabilities`・`/v1/embeddings` (1024 次元)・窓 (開く・更新・返す)・RAG-System の `/ai/status` と `/system/services` (ai-router が up) が通る。変換の仲介 (`ai-convert@`) は文字起こしで動いた。管理画面は 8700 の `/ui/` が 200。直したのは tmux の表示名 `rag async` と `docs/setup.md`。残り (RAG-System の `rag-dev.toml` の古いトークン・vite の警告) は [記録](../../prs/ai-router-rag-remnants-rn11-2026-11-07.md) |
| RN12 | RAG-System: `ui-kit`・`ai-types` の import を `@sskrc` の scope に替え、資産の表を合わせる (チャットの方針の S2 と一緒に)。RAG-System の `rag-core` (`apps/backend-rs/core/src/http.rs` の `base_builder` と `drive_client`) にも、環境の proxy を読む穴がある (AI-Router の `bcd9fb2` と同じ。`.no_proxy()` を足す)。RN12 で直す。v0.3.0 の注記 (2026-11-09): 取り込む AI-Router の Release `v0.3.0` ができた (`ai-router-crates-v0.3.0.tar.gz`・`sskrc-ai-router-types-0.3.0.tgz`・`SHA256SUMS`。chat-ui・host-contract は入らない。取り方と v0.2.0 から壊れる点は [ai-router-release-v0.3.0-2026-11-09.md](../../prs/ai-router-release-v0.3.0-2026-11-09.md))。 | RN8・RN9 | ✅ 2026-11-13 (RAG-System `fd84169f`。`rag-core` の `base_builder` と `drive_client` に `.no_proxy()`・`@sskrc` の scope・資産の表。S2 と一緒に。記録は RAG-System の `docs/AI/prs/ai-assets-s2-rn12-2026-11-13.md`) |
| RN13 | RN3 で残したものの持ち越し。どれも AI-Router が読まないか、RAG-System の道だけが読む (詳しくは [RN3 の記録](../../prs/ai-router-rag-remnants-rn3-2026-11-07.md) の「残したこと」)。① `core/src/settings.rs` の設定の表 (`Settings`・`SettingsLayer`・`SETTINGS`・`Environment`) の `FS_*` の RAG-System の行 (`instance_name` の既定は RN7 で `"AI-Router"` にした)と、それだけが読む `audit`・`external_services` ② `config::BackendConfig` (保存先の設定) と、それだけが読む `inode::Permission` (`BackendConfig` を消すと `inode.rs` も消える) ③ 呼ぶ所の無い `converter_sandbox::hide_from_converters` と、それだけが読む `data_dir::system_config_db_path`・`metadata_db_path` ④ `arbiter::media::use_backend_gate`・`RemoteGate` と、それだけが読む `loopback_owner::require_listener_owner` ⑤ `transcription` の 4 関数 (`moment_for_query_ms`・`media_transcription_payload`・`transcription_from_stored`・`extract_audio_for_transcription`) と、それだけが読む `text_tokens` ⑥ `http.rs` の `internal_api_token_from_env`・`Clients::from_env`・`INTERNAL_TOKEN_HEADER`・`Clients::backend`・`Clients::office` と、番人の一覧 `AI_SERVICE_FILES` (RAG-System の `src/…`) ⑦ AI-Router のコードが読む `FS_` の環境変数 (`FS_CONVERTER_TASKS_MAX`・`FS_CONVERTER_MEMORY_MAX`・`FS_LOG_FORMAT`・`FS_MEDIA_JOB_SLOTS`。RN4 の `RAG_*` の対象外) と、RAG-System の `FS_` を読むコード (`FS_COLLABORA_ACCEPT_INVALID_CERTS`・`FS_SHARE_COOKIE_SECRET` の `util::cookie_signing_secret`・`FS_SYSTEM_CONFIG_DB`) ⑧ `ffmpeg::output_format_args` を表にし、試験がその表を回して、router の `CONVERT_FORMATS` (12 形式) と 1 か所にする案 (今は試験に 9 形式の写しがある) ⑨ 注の中の `rag-index` (`converter.rs`・`convert_broker.rs`・`bin/rag_convert_run.rs`。RN6 が見る) と、`arbiter/models.rs` の試験の持ち主の名前 `rag-index-worker` ⑩ `core/src/lib.rs` と `core/Cargo.toml` の冒頭の注の「fs のクレートが `common` で読み直す」。RN7 の番人の語 (`RAG-System`・`rag-system`・`rag-`・`RAG_`・`rag_core`) では、`FS_*`・`use_backend_gate`・`X-Internal-Token` を捕まえられない。実行する段は親が決める ⑪ `docs/ai-features.md` の前半は、呼ぶ側 (RAG-System) の実装の説明の写しで、AI-Router のコードの説明ではない (インデックスのパイプライン・写真 AI・字幕・吹き替え・設定の画面など)。RN10 は事実を消さずに言い方と案内だけを直した。**RAG-System の文書へ移して AI-Router の文書から外す**。外す前に、RAG-System 側に無い AI でない 3 項目 (変換の詳細モード・`.ani`・シークバーの場面) を RAG-System 側へ移す (RAG-System のリポジトリの変更。S3・RN12 と一緒に行う)。⑫ `docs/ai-service-protocols.md` の「バックエンド」の一部は呼び手のする仕事 (カバーの音の切り出し・画像の大きさを切るなど) を指す。行ごとの書き分けをする。`docs/ai-router.md` の「ファイルのジョブ」の表の「呼び手がすること」の列は前の RAG-System の説明のまま。 | RN3 | |

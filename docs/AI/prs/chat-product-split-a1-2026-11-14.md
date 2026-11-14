# AI-Router からチャットの機能を外した (段 A1・A2、2026-11-14)

方針 [chat-product-split-2026-11-07.md](../plan/open/chat-product-split-2026-11-07.md) の §9 の A1。前提の S4 (RAG-System の dev の実機でチャットサーバーへの切り替えを確かめた) は [RAG-System の記録](https://github.com/sskrc/RAG-System-2) `ai-chat-dev-s4-2026-11-14.md` にある。
A2 (管理画面のトークンの編集から、移った欄を外す) は、親の指示で A1 に続けて同じ変更の中で行った (下の「A2」)。
進捗表の ✅ は親が付ける (この記録の時点ではコミットしていない。レビューの後。A1 と A2 は一緒にコミットする)。

AI-Router は、互換 API・窓・ジョブ・埋め込み・AI サービス・Web 検索・GPU の順番待ちだけになった。エージェント (ハーネス・組み込みツール・MCP・ターン API・短いトークン) は持たない。消すだけで、新しい機能・別名・移行のコードは書いていない (誰にも配布していない: 方針)。

## 消したもの

| 消したもの | 中身 |
| --- | --- |
| `router/src/turns/` (17 ファイル) | ターン API の 5 つの道 (`/v1/turns`・`/stream`・`/stop`・`/host-results`・`/decisions`)・呼び手のツールの中継・メディア・生成・yt-dlp の道具 |
| `router/turns-frozen/` (harness と host-contract の凍結の写し 73 ファイル) | `ai-harness` への依存 (`router/Cargo.toml` の依存と dev-dependency) も |
| `router/src/session_tokens.rs`・`session_tokens/tests.rs` | 短いトークン (`airs_`)・`POST /v1/session-tokens`。`api.rs` の認証の `airs_` の枝は、普通のトークン (`tokens::authenticate`) だけに替えた。`Db::session_key`・`session_signing`・`rotate_session_key`・`TokenRecord::end_user`・`end_user_for`・`tokens::live_by_id`・`Limits::issue_short_token`。管理 CLI の `token rotate-session-key` と `POST /admin/session-key/rotate` |
| `chat/` の木 (415 ファイル) | ハーネス・host-contract・チャットサーバー・chat-ui・chat-types・SDK・最小の例・`deploy/code-sandbox`・`deploy/yt-dlp`・`deploy/sandbox-broker`。履歴は ai-chat の `filter-repo` の側にある。手元に残っていた git の外の `target` (約 17 GB) と `node_modules` は、親の許しを得て消した (消す前に、追跡ファイルが手元に 1 つも無いこと (index の 415 件は全部 `git ls-files -d` に出る) と、残りが cargo の `target` と pnpm の `node_modules` だけで、ほかの追跡外のものが無いことを確かめた)。`chat/` は無い。番人 `the_chat_is_not_in_ai_router` は `chat/` が在ること自体を断る |
| 設定 `[turns]`・`[harness]` | `HarnessConfig`・`SandboxConfig`・`TraceConfig`・`TurnsConfig`・`HarnessConfig::deployment`。`Config` は `deny_unknown_fields` なので、書いてあるファイルは `unknown field \`turns\`` で起動を断る (黙って読み飛ばさない) |
| トークンの方針の欄 | `tools`・`mcp_servers`・`skip_confirmation`・`session_tokens_per_user`・`cors_origins` (`Policy`)。`BUILTIN_PROVIDERS`・`ToolPolicy` (router の `policy.rs`) も。書いた方針・DB の行は `unknown field` |
| `capabilities` の `tools`・`mcp_servers` | `ai-router-client` の `Capabilities`・`ToolsInfo` と、`capabilities::build` の引数 |
| CORS | `cors_origins` を挙げる欄が無くなったので、`cors.rs` は「`Origin` が AI-Router 自身のものでない要求は 403 `origin_not_allowed`・事前確認はどの出どころにも 403」だけにした (欄を持たない既定の動きと同じ)。管理画面の自分の出どころ (`Host` と同じ) は通す |
| `ai-contract` の `tool_policy` | `ToolProvider`・`ToolPolicy`・`mcp_provider` (`builtin:files`・`builtin:photos` を含む) |
| `ai-router-core` の `tool_policy` | 再エクスポートと `check_tool_policy`。設定の表の `ai_tool_policy` (`AI_TOOL_POLICY`) とその `SettingValue` |
| `ai-router-client` の `turns`・`session_tokens` | `start_turn` ほか・`create_session_token`。`futures` の依存、`send_untimed` (ターンの流れ専用) |
| DB のスキーマの `cards` 表 | 確認待ちのカード。スキーマが変わるので、前の `router.db` は開くときに `SchemaMismatch` で止まる (運用者が消す。移行しない) |
| `apps/ai-types` の `turn`・`chatTools`・`hostTools` | 生成の型 3 つと `package.json` の `exports` |
| 番人 RN7 の除外 | `LEFT_OUT` の `turns`・`turns-frozen`、`ALLOWED` の `rag-code-sandbox` (A1)、`chat/` が在ることの確かめ |
| 文書・道具・CI | 下の「変えたもの」 |

### 方針に書いていなかったが、消えた機能と一緒に消したもの

- `llm-wire` の `Drafted::harness_files` と、組を渡さない口の既定 (`build_chat_body`・`convert_tools`・`StreamAccumulator::new`・`LlmClient::new`) がハーネスの 3 つの道具 (`write_file`・`edit_file_replace`・`edit_file_lines`) を下書きにする動き。L2a・L2b の記録が「A1 で消す」と言っていた (頼っていたのは凍結の写しと互換 API)。今は組を渡さなければ**何も下書きにしない**。ai-chat は `with_drafted` で自分の組を渡す (`harness/src/llm_calls.rs`) ので、ai-chat の動きは変わらない。互換 API (`completion.rs` の `convert_tools`) は下書きを頼まない形になった。
- `files::owner_of`・`holder_of`: 持ち主はトークンだけになった (短いトークンの利用者が持ち主になる道が無い)。`completion.rs` の `end_user_of` は、見出しと本文の名乗りだけ (`X-AI-End-User` は残る。公平な順番の拡張で、チャットサーバーが使う)。
- `ai-router-core` の `guards.rs`・`converter.rs` の `the_pool_is_not_the_chats`: `chat/` の木を読む道 (`chat_base*`、試験 `the_chats_copies_are_this_crates`) を消した。木が無いので、写しは指紋の表だけで守る (表を守る 2 つの試験は残している)。
- インストーラ: `AI_ROUTER_YT_DLP` (設定の行・検証)・`[turns] yt_dlp` と `[harness] searxng_url` を書く所・yt-dlp を入れる段 (`install_yt_dlp`・`99-main.sh` の段・`10-packages.sh` の節)・`ai_router_runs_code` (ユニットは Docker と containerd の socket をいつも隠す)・アプリのトークンの方針 (`ai_router_app_policy`) の `tools`・`skip_confirmation`、`ai_router_index_policy` の説明。`hashed-locks.py` の `PROJECTS` と `audit-deps.sh` の一覧から `chat/deploy/*`、`vendor-packages.py` の `WORKSPACES` から `chat/`。

## 使い手の確認

`rg` で、ai-router の中・`~/Desktop/ai-chat`・`~/Desktop/RAG-System-2` (`vendor/` の取り込み・Cargo の依存を含む) を探した。

| 消したもの | 使い手 | 結果 |
| --- | --- | --- |
| `ai-contract::tool_policy` | ai-chat: `ai_contract::tool_policy` を名指しするのは、`harness/src/guards.rs` の番人の**文字列** (「チャットは使わない」ことを確かめる側) だけで、コードの `use` は無い。チャットは `ai_host_contract::tool_policy` を使う。RAG-System: 無い (`core/src/tool_policy.rs` は自分の定義を持ち、`ai_contract` を読まない) | 取り込む側は壊れない |
| `ai-router-core::tool_policy`・`ai_tool_policy` | AI-Router の中だけ (`settings.rs`)。ai-chat・RAG-System は `ai-router-core` を読まない (RAG-System の `rag-core` は別の写しで、`ai_tool_policy` を自分で持つ) | 壊れない |
| `ai-router-client::turns` | ai-chat: 使わない (`ai_router_client::{self, Extensions, Wait}`・`Capabilities`・`RouterClient`・検索・ジョブ・サービスだけ)。RAG-System: `src/` に使い手なし (チャットは `services/chat_server/` の自前の線) | 壊れない |
| `ai-router-client::session_tokens` | **RAG-System の `apps/backend-rs/src/ai_chat/router_user.rs`**: 音声入力 (`voice.rs`) と画像の説明 (`router_vision.rs`) を、利用者ごとの `airs_` (`create_session_token`) で AI-Router に頼む。`services/fake_router.rs` (試験の偽物) にも `/v1/session-tokens` と `airs_` がある | **壊れる** (下の「取り込む側への影響」) |
| `Capabilities.tools`・`mcp_servers`・`ToolsInfo` | ai-chat・RAG-System とも、AI-Router の `Capabilities` のこの欄を読まない (RAG-System が `capabilities.tools.names` を読むのは、チャットサーバーの答え `ai_host_contract::capabilities`) | コードは壊れない。**ただし v0.3.0 の古い `ai-router-client` は `tools` を必須の欄として読む** (下) |
| `llm-wire::Drafted::harness_files` | ai-chat・RAG-System とも使わない | 壊れない (既定が「何も出さない」に替わる) |
| `cors_origins` | AI-Router に**直接**つなぐ画面は無い (管理画面は同じ出どころ。chat-ui はチャットサーバーに、RAG-System の画面は自分のバックエンドにつなぐ。`rg` で、ブラウザ側のコードが AI-Router の URL を読む所は無かった) | 消してよい |
| `ai-types` の `turn`・`chatTools`・`hostTools` | RAG-System の画面は `@sskrc/ai-router-types/userJobs` だけを読む。ai-chat の SDK は `ai-router-types` を名指ししない (試験の文字列だけ) | 壊れない |
| RAG-System の `ai_router_url`・`ai_router_token`・`ai_router_worker_token` | 設定そのものは、AI-Router の消した欄・経路に頼らない。頼るのは上の `router_user.rs` の `/v1/session-tokens` だけ | 同上 |

## 取り込む側 (Release) への影響

AI-Router の次の Release の版 (v0.4.0 になるか) は親が決める。この段は版を上げず、Release も切らない。

0. **順番**: 新しい crate への切り替えは、AI-Router の Release (v0.4.0 相当。`Cargo.toml` の版は今 0.3.0 のまま。破壊的変更なので、上げる版は親が決める) を切ってから。新しいクライアントは古い AI-Router とも話せる (`tools` を読まない) ので、**消費側 (ai-chat・RAG-System) を先に替えるのが安全で、AI-Router を先に替えると壊れる**。ai-router の main に A1 をコミットしても、取り込む側は vendor した v0.3.0 の tarball を使うので壊れない。順番を守るのは、Release を切ることと、dev に入れること。
1. **ワイヤの食い違い (取り込む側を先に替える)**: 新しい AI-Router の `GET /v1/capabilities` には `tools` が無い。v0.3.0 の `ai-router-client` の `Capabilities.tools` は `#[serde(default)]` の無い必須の欄なので、**v0.3.0 のクライアントは新しい AI-Router の `capabilities` を読めなくなる** (ai-chat の巡回・RAG-System の巡回とワーカー)。dev の `ai-router-dev` に A1 を入れる前に、ai-chat と RAG-System が新しい crate (`ai-router-client` から `turns`・`session_tokens`・`Capabilities.tools` が消えたもの) に替わっているか、同時に替える。逆の向き (新しいクライアント・古い AI-Router) は読める (`tools` を読まないので)。
2. **RAG-System の `router_user.rs`**: `airs_` を作る道 (`/v1/session-tokens`) が AI-Router に無くなる。RAG-System 側で、アプリのトークン (`air_`) と `X-AI-End-User` (拡張の見出し。`ai_router_client::extensions`) で呼ぶ形に替える必要がある (RAG-System の S3 の記録の「A1 のとき」に同じことが書いてある)。それまでは、音声入力と画像の説明が動かない。RAG-System の `fake_router.rs` と、`ai_router_client::session_tokens` を使う `use` も、新しい crate に替えるときに消える。
3. **前の `router.db`**: `cards` 表が無くなったので、前のスキーマの `router.db` は開くときに止まる (消して作り直す。トークンも作り直す)。止まらなくても、前の方針に `tools` などが入っているので、トークンの読み出しが断られる。dev の `ai-router-dev` は DB を消して作り直す。
4. `ai-types` の `@sskrc/ai-router-types` から `./turn`・`./chatTools`・`./hostTools` の `exports` が消えた。

## 試験

実行: `cargo test --workspace --locked --no-fail-fast` 全部通過 (レビューの後の最後の流しは下。この行は A1 を書いた時点の数: ai-contract 9・ai-router 368・ai_router_image 7+7・ai-router-client 10・ai-router-core 313・llm-wire 102)。clippy (`--workspace --all-features --all-targets --no-deps --locked -- -D warnings`) 警告 0。`cargo check --workspace --locked` (feature なし)・release ビルド (`cargo build --release -p ai-router --locked`) 通過。`cargo tree` に `ai-harness`・`ai-host-contract` は無い (`Cargo.lock` からも消えた: パッケージ 2 つと依存の 243 行)。

### 減った試験 (前の計 1,066 件 → 816 件。消えたのは 264、足したのは 14)

| 消えたもの | 件数 | 理由 |
| --- | --- | --- |
| `ai-harness` の試験 (+ `#[ignore]` 1) | 187 | ハーネスごと消えた |
| `ai-host-contract` の試験 | 3 | 同上 |
| `ai_router::turns::*` | 46 | ターン API ごと消えた |
| `ai_router::session_tokens::*` | 6 | 短いトークンごと消えた (署名・期限・元のトークンの取り消し・狭め方・1 人あたりの数・鍵の入れ替え・ファイルの持ち主) |
| `ai_router::cors::tests::*` | 3 | 出どころを挙げる欄が無くなった。出どころの動きは `chat_removed::a_page_of_another_origin_is_never_served` が持つ (自分の出どころ・`http`・似た名前・`null`・事前確認) |
| `ai_contract::tool_policy::tests::*` | 4 | 型ごと消えた |
| `ai_router_core::tool_policy::tests` | 1 | 同上 |
| `ai_router_core::settings::tests::the_tool_policy_is_a_setting_that_starts_empty` | 1 | 設定 `ai_tool_policy` が消えた |
| `ai_router_client::turns::tests::*` | 2 | 同上 (ターンの流れの読み方) |
| `ai_router::client_tests` の 2 (ターン・短いトークン) | 2 | 同上 |
| `ai_router::api::tests::the_tools_named_are_the_ones_a_turn_would_offer` | 1 | `capabilities` の `tools` が消えた |
| `ai_router::policy::tests::a_tool_follows_its_provider…` | 1 | `ToolPolicy` が消えた |
| `ai_router::config::tests` の 2 (`the_allowed_hosts_are_not_every_site`・`the_trace_is_kept_in_the_data_directory…`) | 2 | `[turns]`・`[harness]` が消えた |
| `ai_router::guards::only_yt_dlp_keeps_the_network` | 1 | yt-dlp を起こす所が消えた。`no_converter_of_the_router_keeps_the_network` に替えた |
| `ai_router_core::guards::the_chats_copies_are_this_crates` | 1 | 読む相手の `chat/` の木が無い |
| `ai_router_core::setup_script::tests::the_router_does_not_see_docker_unless_run_code_is_on` | 1 | `run_code` が消えた。いつも隠す `the_router_does_not_see_docker` に替えた |
| `ai_router::completion::tests::extensions::the_end_user_is_the_headers_the_bodys_or_the_short_tokens_own` | 1 | 短いトークンの利用者が無い。`the_end_user_is_the_headers_or_the_bodys` に替えた |
| `llm_wire::tool_draft::tests::only_the_file_writing_tools_get_a_draft` | 1 | `Drafted::harness_files` が消えた |
| 合計 | 264 | |

`ai_router::admin::tests`・`cli::tests`・`capabilities::tests`・`policy::tests`・`setup_files` の既存の試験は、消えた欄の言葉を持たない形に書き直した (数は変わらない)。`llm-wire` の下書きの 3 つの試験は、「組を渡さなければ下書きを出さない」に替えた。

### 足した試験 (14)

先に書いて落ちることを確かめた (消す前に 8 件が落ち、2 件 (偽の `airs_` と別の出どころ) は元から通った。この 2 件は、変異で落ちることを見た)。

| 試験 | 見ていること |
| --- | --- |
| `chat_removed::the_turn_api_is_not_there` | ターン API の 5 つの道が 404 `not_found` |
| `chat_removed::short_tokens_are_not_made` | `/v1/session-tokens`・`/admin/session-key/rotate` が 404 |
| `chat_removed::a_token_that_starts_with_the_short_prefix_is_no_token` | `airs_` で始まるトークン (署名の形・空・アプリのトークンを後ろに付けた形) は 401 |
| `chat_removed::the_configuration_refuses_the_chats_tables` | `[turns]`・`[harness]` (入れ子も) は `unknown field` で断る。`[search]` は通る |
| `chat_removed::the_policy_refuses_the_chats_fields` | 5 つの欄が `unknown field` |
| `chat_removed::the_capabilities_have_no_tools_and_no_mcp_servers` | 答えのキーに `tools`・`mcp_servers` が無い |
| `chat_removed::a_page_of_another_origin_is_never_served` | 別の出どころ・`null`・似た名前は 403、事前確認は 403、`Access-Control-Allow-Origin` なし。自分の出どころ (`https`・`http`) は通る |
| `chat_removed::the_admin_cli_has_no_command_for_a_short_tokens_key` | `token rotate-session-key` を受けない |
| `chat_removed::the_database_has_no_cards` | スキーマに `cards` が無い |
| `guards::the_chat_is_not_in_ai_router` | 番人: 消した道が戻っていない・`chat/` が無い・`Cargo.lock` と `router/Cargo.toml` にチャットの crate が無い |
| `guards::no_converter_of_the_router_keeps_the_network` | 番人 (上) |
| `setup_files::an_extra_text_with_a_table_of_the_chats_host_is_not_a_configuration` | `AI_ROUTER_EXTRA_TOML` の `[turns]`・`[harness]` も `unknown field` |
| `setup_script::the_router_does_not_see_docker` | ユニットは Docker を常に隠す |
| `completion::...::the_end_user_is_the_headers_or_the_bodys` | 名乗りは見出しが先、本文が次 |

### 変異 (10 件。全部落ちた)

試験の入る前の形を 1 つずつ戻して流し、落ちる試験を見た (戻して消した)。

| 変異 | 落ちた試験 |
| --- | --- |
| M1 `/v1/turns` の道を足す | `the_turn_api_is_not_there` |
| M2 認証の前に `airs_` を剥がす | `a_token_that_starts_with_the_short_prefix_is_no_token` |
| M3b `Config` に `turns` の欄を足す (最初の M3 は型が `Eq` でなく組めなかったので入れ替えた) | `the_configuration_refuses_the_chats_tables` |
| M4 方針に `cors_origins` を戻す | `the_policy_refuses_the_chats_fields` |
| M5b `capabilities` の答えに `tools` を戻す (最初の M5 は組めなかったので入れ替えた) | `the_capabilities_have_no_tools_and_no_mcp_servers` |
| M6 別の出どころを通す | `a_page_of_another_origin_is_never_served` |
| M7 `cards` 表を戻す | `the_database_has_no_cards` |
| M8 CLI に `token rotate-session-key` を戻す | `the_admin_cli_has_no_command_for_a_short_tokens_key` |
| M9 `/admin/session-key/rotate` を戻す | `short_tokens_are_not_made` |
| M10 `chat/README.md` を置く | `guards::the_chat_is_not_in_ai_router` |

落ちなかったものは無い。

### そのほかの検査

- `python3 -I -m unittest discover -s scripts/tests` 24 件 OK。shellcheck 0.11.0 (`scripts/check-shell.sh`) OK。`check-settings-example.py`・`check-code-doc-refs.py`・`check-doc-links.py` (この記録を足したあと 0 件)・`vendor-packages.py check` OK・`scripts/check-pack-crates.sh` OK (tarball は別の workspace の下で組め、`llm-wire` の試験が tarball の中だけで通る)。`hashed-locks.py --uv 0.13.5 check` rc 0 (ホストの uv 0.11 は lock の形が読めないので、CI と同じ 0.13.5 を一時の場所に入れて流した)。
- 管理画面: A1 だけの時点では、vitest が 47 件のうち 3 件 (`src/api/contract.test.ts` の「ルートが AI-Router のものと同じ」「方針の欄が画面と同じ」「`BUILTIN_PROVIDERS` が同じ」) 落ちていた。Rust の源に突き合わせる試験が、消した欄に管理画面が追いついていないことを言っていた (意図どおり)。A2 で直した (下)。
- 実機に近い確かめ (使い捨ての環境): release の `ai_router` を、一時のデータ置き場と一時のポートで起こし、台本の模擬モデル (OpenAI 互換の小さな HTTP サーバー。LLM と埋め込み) の前に置いた。15 件通過: `/healthz`・`/v1/capabilities` (`tools`・`mcp_servers` なし)・`/v1/models`・`/v1/chat/completions` (流す・流さない)・`/v1/messages` (`X-AI-End-User` つき・`X-AI-Row` を返す)・`/v1/embeddings`・`/v1/engines`・`/admin/arbiter`・`/v1/turns` と `/v1/session-tokens` が 404・`airs_` のトークンが 401・別の出どころが 403。`[turns]`・`[harness]` を書いた設定は `unknown field` で起動・CLI とも断る。dev のコンテナは使っていない。

## A2: 管理画面のトークンの編集から、移った欄を外した

ui-kit への依存には触れていない (`PolicyFields.tsx` の `@sskrc/ui-kit/components/SelectMenu` の import の行は変えていない。消えた欄の分だけを変えた)。

| 変えたもの | 中身 |
| --- | --- |
| `src/api/types.ts` | `Policy` から `tools`・`mcp_servers`・`cors_origins`・`skip_confirmation`・`session_tokens_per_user`。`ToolPolicy`・`BUILTIN_PROVIDERS` |
| `src/api/routes.ts`・`api/client.ts` | `rotateSessionKey` (道・型・呼び出し) と、`ROUTE_PATTERNS` の `/admin/session-key/rotate` |
| `screens/tokens/policyForm.ts` | `PolicyDraft` と `emptyPolicy`・`draftOf`・`policyOf` から上の欄 (`providers`・`toolsOff`・`mcpServers`・`corsOrigins`・`skipConfirmation`・`sessionTokensPerUser`)。`builtinProviderKeys`・`PolicyField` の `sessionTokensPerUser` |
| `screens/tokens/PolicyFields.tsx` | 「確認の省略」「1 人あたりの短いトークンの数」の欄・「ツール」の節 (提供元・切るツール・MCP)・「画面からの呼び出し」の節 (出どころ) |
| `screens/tokens/TokensScreen.tsx` | 一覧の「確認を省ける」の印 |
| `locales/{ja,en}.json` | `admin.policy` の `skip`・`sessionTokens`・`providers`・`toolsOff`・`mcp`・`cors`・`sections.tools`・`sections.pages`、`admin.tokens.skipChip`。`admin.tokens.lead` の「ツール」 |
| `locales/locales.test.ts`・`screens/tokens/policyForm.test.ts` | 提供元の文の確かめ・ツールと MCP の試験を消し、`wide()` から欄を外した |
| `api/contract.test.ts` | `BUILTIN_PROVIDERS` を見る試験を消した (ルート・方針の欄の試験は、欄が揃ったので通る) |
| `TokenDialog.tsx`・`e2e/checks.mjs` | 変更なし (消えた欄を読む所が無かった) |

試験は、消す前に足して落ちることを確かめた (A1 の 3 件に加えて 3 件: `policyForm.test.ts` の「チャットサーバーの欄が方針にも下書きにも無い」、`contract.test.ts` の新しい `what went to the chat server` の 2 件。後者は、画面のコード (試験を除く) がその欄・道・語を名指さないことと、`ja`・`en` の文に `skip`・`sessionTokens`・`providers`・`toolsOff`・`mcp`・`cors`・`skipChip` が無く、`sections` が `access`・`urgency`・`files` だけであることを見る)。

- 確かめ: tsc・ESLint・vitest (10 ファイル 48 件)・ai-types の tsc 通過。`vite build` を別の置き場に作り (`dist/` は dev のコンテナが配るものかもしれないので触れない)、その画面と release の `ai_router` (一時のデータ置き場・空きポート) で `e2e/checks.mjs` を headless Chrome で流して、`all steps ran` (トークンの作成・方針の編集・取り消し・表・束・順番待ち・英語・暗い表示・狭い幅・サインアウト)。
- 変異 6 件 (vitest と tsc。変えて、流して、戻した。落ちなかったものは無い): 画面の方針に `cors_origins` を戻す (落ちたのは `has the fields the form has`・新しい 2 件・`reads back what it showed`)・`rotateSessionKey` の道を戻す (名指しの試験が落ちる)・`ja.json` に `skip` の文を戻す (言語の対の試験と新しい試験が落ちる)・`BUILTIN_PROVIDERS` を戻す (名指しの試験が落ちる)・`en.json` に `skipChip` を戻す (言語の対の試験と新しい試験が落ちる)・型だけに `tools` を足す (vitest は型を見ないので落ちない。**tsc が落とす**ことを別に確かめた: `policyForm.ts` の `emptyPolicy` が `tools` を欠くと `TS2741`)。

## レビューの指摘への対応 (読むだけの役のレビューの後)

コミットを止める欠陥は無く、互換 API は HEAD と 72 件の要求で比べて意図した差だけだった。次を直した。

| 指摘 | 直したこと |
| --- | --- |
| 1 `render` が `[turns]` を通す | `setup/container/92-ai-router.sh` の `ai_router_merged_toml` が、合わせた表に `turns`・`harness` があれば、どの表か・チャットサーバー (`sskrc/ai-chat`) へ移ったことを言って止める。試験 `setup_files::an_extra_text_with_a_table_of_the_chats_host_stops_the_setup` (`[turns]`・`[harness]`・`[harness.mcp_servers.…]`・`[turns] yt_dlp`)。`docs/ai-router.md`・`docs/setup.md` の文はこれで事実になった |
| 2 `Vary: Origin` | 付くのは、トークンの検めを通った要求への答えと、`Origin` を理由にした 403 だけ (401 と `/healthz` には付かない。HEAD も同じ)。文書を直し、`chat_removed::a_page_of_another_origin_is_never_served` が 200・403 に付くこと・401 に付かないことを見る |
| 3 旧 `router.db` と `unknown field` の手がかり | `docs/ai-router.md` に「手で表を消して通そうとしない。消して作り直す (トークンも・アプリの `AI_ROUTER_TOKEN` も)」を足した。`unknown field` の誤りは、廃止した欄 (`turns`・`harness`・`tools`・`mcp_servers`・`skip_confirmation`・`session_tokens_per_user`・`cors_origins`) のとき「チャットの欄は `sskrc/ai-chat` へ移った」と添える (`util::say_where_it_went`。`Config::parse` と `Policy::parse`)。綴りの誤り (`tunrs`・`modles`) には添えない。試験は `chat_removed` の 2 件 |
| 4 試験の穴 | 自分の出どころの判定 (`Host` の後ろ・前が一致する形・ポート違い・末尾の `/`・`null`・空の `Origin`)、`Authorization` のスキーム (`Basic`・`Token`・`Digest`・`Bearer:`・`Bear` は 401、`bearer` の大小は通る。`api::tests::everything_else_wants_a_live_token`)、自分の出どころの事前確認と空の `Origin` の事前確認 (403)・メソッドを言わない `OPTIONS` (トークンの 401)、`serve` が `prepare_converters` を呼び (リスナーを開く前)、それが `hide_data_dir_from_converters(&config.data_dir, &config.hide_paths)` と `prepare_cgroup` を呼ぶこと (`guards::the_server_hides_its_data_from_the_converters_before_it_serves`)。M20 は 2 を直した形で `Vary` の試験になった |
| 5 消し残し | `apps/backend-rs/Cargo.toml` の見出し・`apps/ai-types/src/aiSettings.generated.ts` の `ToolPolicy` (書く試験が無い手書きの残りだった。使い手無し)・`api/client.ts` の孤児のコメント・`router/src/jobs.rs`・`config.rs`・`web_search/sealed.rs` のコメント・`docs/ai-router.md` の封じた結果の節・`apps/e2e-kit/chrome.mjs` の見出し (指紋の対象の外) |
| 6・7 | 上の「A2・A3・V2 へ」(A3・V1・I2・V2) と「取り込む側 (Release) への影響」の 0 に書いた |
| 8 `job_api` の揺れ | `a_job_that_is_deleted_stops_the_engine_and_frees_its_place` は、単独 25 回 (CPU を食う空回り 6 本の中)・全体 8 回 (空回り 20 本の中) では 1 度も落ちず、**再現できなかった**。時間で待つ窓 (エンジンの仕事が見えるまで・場所が戻るまで。どちらも 10 ms × 200 = 2 秒) が、全体を並べた重い機械では足りない、と見て、10 秒 (10 ms × 1000) に広げた (条件が成り立てば、すぐ進む)。原因を証拠で突き止めたわけではない。また揺れたら、窓でなく待っている条件 (エンジンの仕事の数・`running`) を疑う |

追加した試験は 1 件 (`the_server_hides_its_data_from_the_converters_before_it_serves`)。ほかは既存の試験への足し込みと書き換え。試験は全部で 817 件 (816 + 1)。

変異 (14 件。全部、書いた試験が落とした。戻して消した): 検めを外す (`turns`・`harness` を挙げない・`turns` だけ・文言を省く)・`Vary` を外す (答えの側・403 の側)・自分の出どころを「後ろが一致」「前が一致」に緩める・`Authorization` のスキームを見ない・空の `Origin` を `Origin` なしとして読む・自分の出どころの事前確認を通す・`serve` が `prepare_converters` を呼ばない・`prepare_converters` が隠さない・手がかりを足さない・手がかりを綴りの誤りにも足す。落ちなかったものは無い。

## 見られなかったこと

- 実の LLM・実の GPU・実機のインストーラ (LXD) は使っていない (dev は親が指示する)。インストーラは `render` と試験 (`setup_files`・`setup_script`)・shellcheck まで。
- RAG-System・ai-chat の側 (新しい crate への切り替え・`router_user.rs`) は読むだけで、確かめていない。

## A2・A3・V2 へ

- **A2 (管理画面のトークンの編集)**: 済み (上の「A2」)。A1 と A2 は一緒にコミットする。残りは、ui-kit への依存を直す U3 (同じ `PolicyFields.tsx` の `@sskrc/ui-kit` の import) だけ。
- **A3 (ユニットの封じ込めの締め直し)**: 次が消えた機能に結びついたまま残っている。
  - `setup/constants.json`・`core/src/setup_constants.rs`・`setup_script.rs` の `RAG_MCP_USER`・`RAG_MCP_HOME`、`85-users-and-storage.sh` の `ensure_mcp_user` (利用者 `ai-mcp`・ホーム)。
  - `92-ai-router.sh` のユニットの `ReadWritePaths` の `RAG_MCP_HOME`・`CapabilityBoundingSet`・`SystemCallFilter=@mount @sandbox` のうち MCP の `/dev` のための分と、ユニットの説明 (150 行目・175 行目あたりの「yt-dlp・stdio MCP」の言葉)。
  - 説明の言葉だけ直すもの: `95-units.sh:24`・`85-users-and-storage.sh:21`・`90-loopback-guard.sh:237`。
  - `90-loopback-guard.sh` の yt-dlp の中継の規則 (公開アドレスの 80/443 だけの中継と、変換用の uid がループバックだけを使える規則 `a_converters_uid_may_use_the_loopback_only` の説明)。
  - **core の `egress_proxy` は呼び手が無い (AI-Router の中の使い手は yt-dlp の道だけだった) ので、直さずに消す**。`Converter::with_network`・`converter_sandbox` の MCP 向けの分も同じ。ai-chat の RS5 の記録が言う「AI-Router の写しも `::ffff:0:0/96` で同じ穴 (`[::ffff:0:7f00:1]` が検めを通る)」も、`egress_proxy` を消せば消える。
  - `core/src/converter.rs` の `rag-mcp` の表の行 (番人 RN7 の `ALLOWED` は理由を `A3` に書き替えて残してある)、`docs/setup.md` の `ai-mcp` の行。
  - **変換の子の `/run` の覆いの穴 (ai-chat の RS5 の記録の 6 番: AI-Router の写しにも同じ穴がある) は、AI-Router の変換の子 (ffmpeg・画像の子・高解像度化) が残るので、A1 では消えていない。A3 か V1 に必ず送る。**
- **V1 (セキュリティの見直し)**: AI-Router に残る変換の子の `/run` の覆いの穴 (上)。旧データ (A1 より前の `router.db` や、チャットの欄を持つ方針) の読み出し: `Db::open` は形の違う DB を `SchemaMismatch` で止めるので通らないが、手で表を消して通すと、方針の読み出しが `unknown field` で全部の要求を断る。文書 (`docs/ai-router.md`) は「消して作り直す」と書いた。
- **I2 (実機)**: dev の `ai-router-dev` の DB を消す手順 (アプリのトークンも作り直しになるので、RAG-System と ai-chat の `AI_ROUTER_TOKEN` を差し替える手順に含める)・旧クライアント (v0.3.0) が新しい AI-Router の `capabilities` を読めず巡回が失敗することを、切り替え前に実機で見ておく・RAG-System の `router_user.rs` の置き換えのあとの音声入力と画像の説明・実機のインストーラで `[turns]` を書いた古い deploy ファイルが、`render` の段で断られること (この段で、`render` で断る検めと試験 `an_extra_text_with_a_table_of_the_chats_host_stops_the_setup` を足した。実機の LXD では見ていない)。
- **V2 (文書)**: `docs/AI_Chat.md` (先頭に「移す途中」の注を足した。中身の `chat/…` のパスは ai-chat の木のもの)・`docs/ai-features.md` の前半 (呼ぶ側の説明の写し。チャットの記述が多く、`[turns]`・`[harness]` を指す所は直した)・`docs/ai-service-protocols.md` のチャットのツールの文・`docs/ai-router.md` の「チャットを置く」の節 (ai-chat の `docs/chat-protocol.md` へ向けて整える)・README のリポジトリごとの整理。`docs/ai-router.md` は、ターン API・短いトークン・組み込み・`[turns]`/`[harness]`・方針の欄の節を消し (チャットの節は ai-chat の `docs/chat-protocol.md` にある)、CORS の節を書き直した。
- そのほか (範囲外): `core/src/settings.rs` の設定の表には、RAG-System の名残の行 (`ai_chat_max_turns` ほか。RN13 の持ち越し) が残る。`core` の `egress_proxy`・`converter` の MCP の分は上の A3。

## 設計との食い違い・親に聞きたいこと

- 食い違い 1: 方針は「`router_user.rs` の `airs_` の経路を置き換える」と言うが、`router_user.rs` は RAG-System のファイルで、AI-Router の中にない (AI-Router の `airs_` の経路は `api.rs` の認証の枝と `session_tokens.rs`)。AI-Router の側は消した。RAG-System の側は上の「取り込む側への影響」の 2。
- 食い違い 2: 方針の A1 の行は `Drafted::harness_files` を挙げていないが、L2a・L2b の記録が A1 で消すと書いていたので消した (上)。
- 食い違い 3: A1 の注記の「設定の `ai_tool_policy`」は、`ai-router-core` の設定の表の行。使い手が無いので消した (RAG-System の `rag-core` の同名の行には触れていない)。
- 聞いて、決まったこと: (a) AI-Router の次の Release の版と、ai-chat・RAG-System が新しい crate に替わる順番は、親が決めて別の子に頼む (RAG-System の `router_user.rs` の置き換えは A1 のコミットより前に別の子がやる。dev の `ai-router-dev` に A1 を入れる前に切り替えを済ませる)。(b) A1 と A2 は続けてやる (済み)。(c) `chat/` の `target`・`node_modules` は消してよい (消した)。

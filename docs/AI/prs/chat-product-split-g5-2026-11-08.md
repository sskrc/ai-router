# チャットに移った名前を ai-chat の名前にした (段 G5、2026-11-08)

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §7 の G5 と、G5 の行の注記 (C1・C3・B1 とそのレビューから来た「G5 に残る名前」)。先に済んだ段は [chat-product-split-b1-2026-11-08.md](chat-product-split-b1-2026-11-08.md) (`base` に持ち込んだ名前は B1 でチャットの名前にした)・[chat-product-split-c3-2026-11-08.md](chat-product-split-c3-2026-11-08.md) (`rag-yt-dlp` は uv のプロジェクトの名前)・[chat-product-split-l2b-2026-11-08.md](chat-product-split-l2b-2026-11-08.md)。

変えたのは `chat/` と、この記録と方針だけ。`apps/` (凍結の写し `router/turns-frozen` を含む) と RAG-System は変えていない。名前を替えただけで、振る舞いは変えていない。移行のコードは書いていない: 替える前の名前の入れ物・作業場所・像は、新しい掃除が触らないことを試験で見るだけで、移さず消さない (新しく入れることが前提)。

## 何をしたか

- **`run_code` の名前** (`harness/src/code_sandbox.rs`): 入れ物のラベル `CONTAINER_LABEL` を `ai-chat.run-code=1` に、入れ物の名前と作業場所の名前の接頭辞を定数 `RUN_PREFIX` (`ai-chat-code-`) の 1 つにした (作業場所の作り方・入れ物の名前・起動のときの掃除の 3 か所が読む。前は同じ文字列が 3 つ)。tmpfs の印 (`/proc/mounts` の出どころ) を `ai-chat-code-sandbox` に。像の既定を定数 `DEFAULT_IMAGE` (`ai-chat-code-sandbox:1`) にし、ハーネスの `SandboxSettings::default` とサーバーの `[harness.sandbox] image` の既定が同じ定数を読む (前はハーネスの既定だけ `rag-code-sandbox:1` で、サーバーの既定は C1 から `ai-chat-code-sandbox:1`)。
- **trace の既定のファイル** (`deployment.rs` の `TraceSettings::default`): 一時のディレクトリの `rag_ai_chat_trace.log` → `ai-chat-trace.log`。サーバーの既定 (`data_dir` の `chat-trace.log`) は前から別で、変えていない。
- **stdio の MCP の子** (`mcp.rs`): 隠す場所を子のシェルに渡す変数 `RAG_MCP_HIDE` → `AI_CHAT_MCP_HIDE` (チャットサーバーは読まない。子のシェルが読んで消す)、`/dev` を組む場所 `/run/rag-mcp-dev.XXXXXX` → `/run/ai-chat-mcp-dev.XXXXXX`、シェルの `$0` `rag-mcp-dev` → `ai-chat-mcp-dev`。注釈の `rag-mcp` (試験の利用者の説明)・`ai-convert@` (AI-Router の変換のユニット。「`PrivateDevices=yes` がユニットに与えるもの」と書いた)・`AI_MCP_ROOTS_JSON`・`AI_MCP_IDLE_SECONDS`・`AI_MCP_CONFIG_JSON`・`AI_MCP_TIMEOUT_SECONDS` (ハーネスはどれも読まない。`Deployment` の `mcp_idle`・`mcp_servers`・`mcp_timeout` と書いた)。試験の `host_with` が立てていた `AI_MCP_ENABLED`・`AI_MCP_CONFIG_PATH`・`AI_MCP_ROOTS_JSON`・`AI_MCP_CONFIG_JSON` の 4 つの `set_for_test` は消した (ハーネスは環境変数を読まないので、何にも効いていなかった)。
- **生成の型を書く試験の切り替え**: チャットの試験は `ai-contract` の `testing::settle_generated` (AI-Router の切り替え `AI_ROUTER_WRITE_GENERATED` を読む) を再び出していた。`host-contract/src/testing.rs` にチャットの `settle_generated` を置き、切り替えを `AI_CHAT_WRITE_GENERATED` にした。生成物 7 つの見出しの 1 行が替わった (中身の型は同じ)。`ts` の feature の `ai-contract/test-support` は、考え方の語 (`ThinkingLevel` ほか) と `LeaseClass` の TypeScript のために残る。
- **uv のプロジェクト**: `chat/deploy/code-sandbox` の `rag-code-sandbox` → `ai-chat-code-sandbox`、`chat/deploy/yt-dlp` の `rag-yt-dlp` → `ai-chat-yt-dlp`。`uv.lock` は CI と同じ uv 0.13.5 (scratchpad の venv) の `uv lock` で作り直し (仮のパッケージの行が名前の順の場所へ動いただけ)、一覧は `scripts/hashed-locks.py export` (`# via` の名前と並びだけ。AI ワーカーの一覧は変わらない)。yt-dlp の `pyproject.toml` の注釈の「RAG-System の setup.md」を「I1 までは AI-Router の `docs/setup.md`」に、`Dockerfile` の注釈の起動側を `common/code_sandbox.rs` (RAG-System のときのパス) からハーネスの `code_sandbox.rs` に。
- **試験の名前**: 一時の名前 (`rag-sc49`・`rag-code-left`/`t`/`u`・`rag-memory-files-`・`rag-mcp-probe-`・`rag-mcp-hide-`・`rag-se41-`・`rag-sd64-`・`rag-trace-test-`) を `ai-chat-…` か `RUN_PREFIX` に、試験が環境に置く秘密の名前 `AI_ROUTER_TEST_SD64_INTERNAL_TOKEN`・`AI_ROUTER_TEST_SR69_INTERNAL_TOKEN` を `AI_CHAT_TEST_…` に、隠す場所の見本 `/var/lib/ai-router` を `/var/lib/ai-chat` に。
- **文書**: `chat/README.md` の「G5 が替えます」の段落を、名前がチャットのものであることに替え、設定の節に `run_code` の名前・掃除が見るもの・`AI_CHAT_MCP_HIDE` を書いた。

## 名前の表 (洗い出し)

`rg -n 'rag[-_]|RAG_|rag-system|ai-convert|ai_router|AI_ROUTER|AI_MCP|FS_' chat` (node_modules・target・lock を除く) と、`ai-router|ai-mcp|/var/lib/ai|/run/ai|/opt/ai|/etc/ai|RAG|Rag[A-Z]`、文字列の中の `rag|RAG|ai-router|AI_ROUTER|ai-convert|ai-mcp|FS_|AI_MCP` で、`chat/` の全部 (Rust・TypeScript・`deploy/`・README) を読んだ。G5 の行の列挙に無かったものは ☆。

### 替えたもの

| 場所 | 前 | 後 |
| --- | --- | --- |
| `code_sandbox.rs` `CONTAINER_LABEL` | `rag-system.run-code=1` | `ai-chat.run-code=1` |
| `code_sandbox.rs` 作業場所・入れ物の名前・掃除の接頭辞 (前の 473・506・674・685・817 行) | `rag-code-` | `ai-chat-code-` (`RUN_PREFIX`) |
| `code_sandbox.rs` tmpfs の印 | `rag-code-sandbox` | `ai-chat-code-sandbox` |
| `deployment.rs` 像の既定 | `rag-code-sandbox:1` | `ai-chat-code-sandbox:1` (`DEFAULT_IMAGE`) |
| `deployment.rs` trace の既定 | `rag_ai_chat_trace.log` | `ai-chat-trace.log` |
| `mcp.rs` 子に渡す変数 | `RAG_MCP_HIDE` | `AI_CHAT_MCP_HIDE` |
| `mcp.rs` `/dev` を組む場所 | `/run/rag-mcp-dev.XXXXXX` | `/run/ai-chat-mcp-dev.XXXXXX` |
| `mcp.rs` シェルの `$0` | `rag-mcp-dev` | `ai-chat-mcp-dev` |
| `mcp.rs` 注釈 | `rag-mcp`・`ai-convert@` (2 か所)・`AI_MCP_*` (4 つ) | 上の「何をしたか」 |
| `mcp.rs` 試験の `set_for_test` ☆ | `AI_MCP_ENABLED`・`AI_MCP_CONFIG_PATH`・`AI_MCP_ROOTS_JSON`・`AI_MCP_CONFIG_JSON` | 消した (何も読まない) |
| `mcp.rs` 試験 | `AI_ROUTER_TEST_SD64_…`・`AI_ROUTER_TEST_SR69_…`・`/var/lib/ai-router`・`rag-mcp-hide-`・`rag-se41-`☆・`rag-sd64-`☆・`rag-mcp-dev.` | `AI_CHAT_TEST_…`・`/var/lib/ai-chat`・`ai-chat-…` |
| `testing.rs` | `rag-memory-files-`☆・`rag-mcp-probe-` | `ai-chat-…` |
| `trace.rs` 試験 ☆ | `rag-trace-test-` | `ai-chat-trace-test-` |
| `code_sandbox_tests.rs` | `rag-sc49`・`rag-code-left`/`t`/`u`・`rag-code-{run_id}` | `ai-chat-sc49`・`RUN_PREFIX` |
| 生成の型の切り替え ☆ | `AI_ROUTER_WRITE_GENERATED` (`ai_contract::testing::settle_generated`) | `AI_CHAT_WRITE_GENERATED` (`ai_host_contract::testing::settle_generated`)・生成物 7 つの見出し |
| `deploy/code-sandbox` | `rag-code-sandbox` | `ai-chat-code-sandbox` (`pyproject.toml`・`uv.lock`・`requirements.txt`) |
| `deploy/yt-dlp` | `rag-yt-dlp` | `ai-chat-yt-dlp` (同じ 3 つ) |
| `deploy/yt-dlp/pyproject.toml` の注釈 ☆ | 「setup.md of RAG-System」 | 「AI-Router's docs/setup.md … until I1」 |
| `deploy/code-sandbox/Dockerfile` の注釈 ☆ | `common/code_sandbox.rs` | ハーネスの `code_sandbox.rs` |

### 替えなかったもの

| 名前 | 理由 |
| --- | --- |
| `ai_router` (接続の種類 `kind = "ai_router"`・出来事 `ai_router_wait`・クレート `ai_router_client`・試験の名前の `…ai_router…`)、TypeScript の `kind: 'ai_router'` | AI-Router を呼ぶ接続の種類・AI-Router が送る出来事・AI-Router のクライアントの名前で、正しい |
| `base` の写しの試験の名前 (`AI_ROUTER_SR44_PROBE_INTERNAL_TOKEN`・`ai-router-sr44-*`・`ai-router-sd21-*`・`ai-router-se39-%d`・`ai-router-scratch*`・`ai-router-sandbox-ww-`・`ai-convert-no-such-user`) | 本体を AI-Router の写しと同じ指紋で固定した試験 (`base/src/guards.rs` の表と、AI-Router の `core/src/guards.rs` の表と D1 までの直の比べ)。替えると両方の番人が落ちる。どれも試験の中の一時の名前で、機械に残らない |
| `base` の `setup_constants.rs` の試験の `ai-convert`・`/var/lib/ai-convert`・`ai-mcp`・`/run/ai-router/converter-uids`、`converter.rs` の `the_pool_is_not_ai_routers` | AI-Router の名前と重ならないことを見る試験の相手 |
| `base` の `logging.rs` の `RUST_LOG`・`FS_LOG_FORMAT` (注釈と、`RUST_LOG` を立てても読まないことを見る試験) | 写し元が読んだものの説明と、読まないことの試験 |
| サーバーの `api.rs` の試験の `Bearer air_an-ai-router-token` | AI-Router のトークンを断ることを見る試験 |
| 文書の名前 (`ai-router-*.md`・`ai-removed-from-rag-system-2026-11-01.md`・`security-review-*`) | 文書の名前。分けたリポジトリでの扱いは D1 が決める (B1 の記録の「D1」) |
| `search_rag` (ハーネスの `testing.rs`・`prompt.rs`・`approval.rs`・`agent_step.rs` の試験) | 試験の作り物のアプリの道具の名前。アプリの言葉は G3 の範囲 |
| `ChatModelRow.caption` と `CaptionModelState`・`CaptionModelRow` (「RAG の索引の説明」の行。`host-contract/src/chat_api.rs`・`chatApi.generated.ts`) | 機械の名前でなく RAG-System の概念の欄。欄を替えると型が変わるので G5 の外 (下の「範囲外の気づき」) |
| `deployment.rs` の冒頭の注釈 (「RAG-System from the environment … AI-Router from its file」) | 機械の名前でなく、`Deployment` を誰が答えるかの古い説明 (今はチャットサーバー)。ハーネスの文の語は G3 |
| chat-ui・SDK の番人の語 (`@rag-system/`・`@rag-web/types`・`\bRAG\b|rag-system`) | 番人の語 |
| AI-Router の側の名前 (`docs/ai-router.md` の `image = "rag-code-sandbox:1"`・`rag-mcp`、`docs/AI_Chat.md` の `rag-mcp`、`setup/constants.json` の `RAG_MCP_USER`/`RAG_MCP_HOME`、`router/src/config.rs` の像の既定、凍結の写し) | AI-Router の凍結した `turns` の名前で、A1 で消える。`chat/` の外 |

AI-Router の凍結した写しと RAG-System と衝突しない名前として、`ai-chat` を頭に付けた名前にした: 凍結の写しと RAG-System の名前は `rag-` か `rag-system.` で始まり、AI-Router 自身の名前は `ai-router`・`ai-convert`・`ai-mcp` で始まる。`ai-chat-code-` はそのどれの頭でもなく、そのどれも `ai-chat-code-` で始まらない。ラベルの鍵 (`ai-chat.run-code`) は凍結の写しの鍵 (`rag-system.run-code`) と違うので、docker の `label=<鍵>=<値>` の絞りで互いの入れ物が出ない。

## 番人 (ハーネスの `guards.rs`)

- **`the_sandboxs_names_are_neither_ai_routers_nor_rag_systems`**: `CONTAINER_LABEL`・`RUN_PREFIX`・`DEFAULT_IMAGE` が `ai-chat` で始まり、ラベルの鍵が他の砂場の鍵と違い、`RUN_PREFIX` が他の入れ物の名前と掃除の接頭辞の頭でもなく、それで始まりもしない。他の砂場は、RAG-System の名前 (書いて持つ。凍結の写しと同じ) と、凍結の写しの名前 (`router/turns-frozen/harness/src/code_sandbox.rs` の源から、`CONTAINER_LABEL` の値・`format!("…{run_id}")` の頭・掃除の `starts_with("…")` を読む。1 つでも読めなければ失敗)。凍結の写しを読むのは、`apps/backend-rs/router/Cargo.toml` が `turns-frozen/harness` を名指す間だけで、そのときに写しが無ければ失敗する (パスの作り違いを黙って飛ばさない)。名指さない (D1 の後のチャットのリポジトリ・A1 の後) ときは `skipped:` と言って RAG-System の名前だけを比べる。
- **`the_sweep_at_the_start_leaves_the_other_sandboxes_run_directories_alone`**: 一時の置き場に、チャットの残した作業場所 (`ai-chat-code-left`) と、他の砂場の接頭辞の作業場所 (`rag-code-running`、中に `main.py`) を作り、`sweep_run_directories` がチャットのものだけを消すことを見る (替える前の名前のものを新しい掃除が触らない)。
- **`the_chat_goes_by_names_of_its_own`**: チャットの全部のクレートの源 (試験と注釈も、番人の `guards.rs` を除く) に、前の名前 (`GONE`: `rag-system.run-code`・`rag-code`・`rag_ai_chat_trace`・`RAG_MCP`・`rag-mcp`・`rag-yt-dlp`・`AI_MCP_`・`ai-convert@`・`/var/lib/ai-router`・`AI_ROUTER_TEST_`・`AI_ROUTER_WRITE_GENERATED`) が無い。試験だけのファイルを除く製品のコードと文字列 (`source_tokens::production` から doc の注釈 `#[doc = …]` も外したもの) に、ほかのプログラムの変数 (`RAG_*`・`FS_*`・`AI_ROUTER_*`・`AI_MCP_*`・`RUST_LOG`) が無い。どの源も `ai_contract::testing` (AI-Router の切り替えを読む書き手) を名指さない (別名・`use` のまとめ・マクロも、`crate_names` と `crate_parts` で)。`chat/deploy/*/pyproject.toml` の名前が `ai-chat-<名前>`。
- **`the_names_guards_find_what_they_look_for`**: 上の読み手の見本。変数は、製品のコードの文字列・定数・シェルの raw の文字列・試験の後の製品のコードで見つかり、注釈・doc の注釈・試験・チャットの名前 (`AI_CHAT_*`・`AI_ROUTERS`・`drag_on`) では見つからない。書き手は `pub use`・`use` のまとめ・別名・マクロの断片で見つかり、チャットの書き手と `ai_contract` のほかの部分では見つからない。凍結の写しの読み手が見本の 3 つを読み、欠けた写しを誤りにする。

`tool_policy_findings` は、`ai-contract` の 1 つの部分を探す `contract_module_findings` に一般化し、`tool_policy` と `testing` の両方が読む (見つけるものと文は前と同じ)。

環境変数の番人は B1 から新しい名前になっていた (サーバーの `the_server_reads_no_environment_variable`・ハーネスの `the_harness_reads_no_environment_variable_itself`・基盤の `the_base_reads_the_environment_only_in_env_and_the_log` と `the_base_names_no_user_or_place_but_the_chats`)。チャットが環境から読むのは、基盤の `AI_CHAT_LOG`・`AI_CHAT_LOG_FORMAT` と、試験の `AI_CHAT_WRITE_GENERATED` だけになった。AI-Router のクレートのうちチャットが読む 3 つ (`ai-contract`・`ai-router-client`・`llm-wire`) で環境を読むのは `ai-contract` の `testing` だけで、上の番人がその道を塞ぐ。G3 の語 (ハーネスの `the_harness_says_nothing_of_the_app` に小文字の `rag-system` と `RAG_`) は足していない。

## 試験の件数

| クレート | 前 (L2b の後) | 後 |
| --- | --- | --- |
| `ai-chat-base` | 75 | 75 |
| `ai-chat-server` | 221 | 221 |
| `ai-harness` | 224 (ignore 1) | 228 (ignore 1。番人 4 つ) |
| `ai-host-contract` (`--all-features`) | 17 | 17 |

## 確かめたこと

重いコマンドは、どれも `flock /tmp/claude-heavy.lock systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0` で包み、流す前に空きのメモリを見た (available 20 GB。Swap の used は始めから 1.7 GB のまま動かず、`MemorySwapMax=0` で包んだ)。

- `cd chat/apps/backend-rs && cargo test --workspace --locked --all-features --no-fail-fast`: base 75・server 221・harness 228 (ignore 1)・host-contract 17、失敗 0。凍結の写しを読む番人は `skipped` を言わない (読んで比べた)。
- `AI_CHAT_WRITE_GENERATED=1 cargo test --workspace --locked --all-features -- the_frontend`: 生成物 7 つは見出しの 1 行だけが替わった。替えた後、切り替えなしの試験が通る。
- `cargo clippy --workspace --all-targets --no-deps --locked --all-features -- -D warnings`: 警告 0。`cargo check -p <各クレート> --locked` (feature なし) 4 つ。`cargo build -p ai-chat-server --release --locked`。
- `cd apps/backend-rs && cargo check --workspace --locked --all-targets`: 通過。
- `scripts/check-pack-crates.sh`・`python3 -P scripts/check-doc-links.py`・`python3 -P scripts/check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests` (24): 通過。
- `python3 -P scripts/hashed-locks.py --uv <uv 0.13.5> check`: rc 0 (ホストの uv 0.11.19 は `--emit-index-url` を持たないので、RN6 と同じく scratchpad の venv の uv を渡した)。
- `chat/` の pnpm: chat-types・SDK・chat-ui の `tsc --noEmit`、SDK の vitest 95、chat-ui の vitest 371 (50 ファイル)。TypeScript の源は変えていない (生成物の見出しだけ)。
- **変異** (1 つずつ入れてハーネスの試験を全部流し、戻して `touch`。どれも落ちる):

  | 変異 | 落ちた試験 |
  | --- | --- |
  | ラベルを前の `rag-system.run-code=1` に | `the_sandboxs_names_…`・`the_chat_goes_by_names_of_its_own` |
  | ラベルを凍結の写しと同じ鍵 (`rag-system.run-code=2`) に | 同上 |
  | 同じ鍵のラベルにし、`ai-chat` で始まることの検めを外す | `the_sandboxs_names_…` (鍵が RAG-System と同じ) |
  | 接頭辞を前の `rag-code-` に | `the_sandboxs_names_…`・`the_sweep_at_the_start_…`・`the_chat_goes_by_names_of_its_own` |
  | 接頭辞を `rag-code-x-` (他の接頭辞で始まる) にし、`ai-chat` の検めを外す | `the_sandboxs_names_…` (`rag-code-` に会う) |
  | 掃除が接頭辞でなく `-code-` を含む名前を全部消す | `the_sweep_at_the_start_…` (RAG-System の作業場所が消えた) |
  | MCP の子に渡す変数を `RAG_MCP_HIDE` に戻す | `the_chat_goes_by_names_of_its_own` (前の名前・ほかのプログラムの変数) |
  | チャットの書き手が `AI_ROUTER_WRITE_GENERATED` を読む | 同上 |
  | host-contract が `ai_contract::testing::settle_generated` を別名で出し直す | 同上 (`ai_contract::testing` を名指す) |
  | yt-dlp の uv のプロジェクトを `rag-yt-dlp` に戻す | 同上 (`pyproject.toml` の名前) |
  | ハーネスの製品のコードに `"AI_ROUTER_URL"` の定数 | 同上 (ほかのプログラムの変数) |
  | trace の既定を `rag_ai_chat_trace.log` に戻す | 同上 |

root での封じ込めの試験は流していない (名前の変更は封じ込めの中身に触れない)。`ai-router-dev` には触れていない。

## 残したこと・範囲外の気づき

- **掃除を呼ぶ所が無い** (K2 の行に書いた): `code_sandbox::sweep_containers` (と、起動のときの `sweep_run_directories`) を、チャットサーバーも AI-Router の `turns` も呼ばない。今は、片方が止まって残った入れ物が時間の上限なしで走り続け、作業場所の tmpfs も残る (SC-49 の直しが効いていない)。逆に言えば、名前が同じでも、今日の機械では互いの掃除が互いを消すことは起きていなかった。仲立ちを置く K2 (か I1) で、起動のときと周期で呼ぶ。
- **AI-Router の文書の古い名前**: `docs/ai-router.md` の MCP の節 (`rag-mcp`・`/var/lib/rag-mcp`) と `docs/AI_Chat.md` (`rag-mcp`・`/var/lib/rag-mcp`) は、AI-Router の今の名前 (`setup/constants.json` の `ai-mcp`・`/var/lib/ai-mcp`) とも違う。AI-Router の文書なので直していない (V2 か、AI-Router の名前の段で)。
- **`ChatModelRow.caption`** (「RAG の索引の説明に選ばれた行」) と、その一覧の型 `CaptionModelState`・`CaptionModelRow` (`chat_api.rs`) は、RAG-System の概念がチャットの型に残ったもの。欄と型の変更なので、G3 か RAG-System の段 (S3) で扱う。
- **`roots_from_text`** (`mcp.rs`): 使い手が無い (RAG-System が環境変数の根の一覧を読むためのものだった)。注釈だけ直した。

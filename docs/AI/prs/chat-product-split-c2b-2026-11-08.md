# 組み込みツールを絞る 4 段をチャットサーバーで仕上げ、方針の型を `ai-host-contract` へ移した (段 C2b と G10 のチャットの側、2026-11-08)

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §3 (「組み込みツールの有効と無効」の 4 段と提供元の表)・§2 の「C1 で残した C2 の条件」の SE-33・§7 の G10・§9 の C2・C5・C6・G10・§10 の「組み込みツールの 4 段」。元の調査は [harness-placement-2026-11-07.md](../research/done/harness-placement-2026-11-07.md)・[rag-system-remnants-2026-11-07.md](../research/open/rag-system-remnants-2026-11-07.md) の §1。先に済んだ段は [chat-product-split-c1-2026-11-07.md](chat-product-split-c1-2026-11-07.md) (`turns/settings.rs` の写し)・[chat-product-split-c2a-2026-11-08.md](chat-product-split-c2a-2026-11-08.md) (C2b に残したもの)・[chat-product-split-p-2026-11-08.md](chat-product-split-p-2026-11-08.md) (チャットの型)。

C2 の後半。読むだけの子のレビュー (試験 3 回揺れなし・4 段が広げられないこと・型の移動の忠実さ・SE-33 の「常に許可」の無効化・固定した親の子の委任は問題なし) の指摘を直してからコミットした (下の「レビューで直したこと」)。ターン API の URL・要求・出来事・誤りのコードは変えていない。`builtin` に書けない名前が増えた (締める向き。下の「段 4」)。AI-Router の木 (`apps/`) は変えていない。

## 型の移動

チャットの組み込みツールの方針は、`chat/apps/backend-rs/host-contract/src/tool_policy.rs` (`ai_host_contract::tool_policy`、ハーネスが `ai_harness::tool_policy` として再エクスポート) の 1 か所になった。

| 型・関数 | 前 | 後 |
| --- | --- | --- |
| `ToolProvider` (提供元) | `ai_contract::tool_policy` (7 つ: `files`・`photos` を含む) | `ai_host_contract::tool_policy::ToolProvider` (5 つ: `builtin:media`・`web`・`generate`・`code`・`agent`) |
| `mcp_provider` | `ai_contract::tool_policy` | `ai_host_contract::tool_policy` (と `MCP_PREFIX`) |
| ループが読む方針 `ToolPolicy` (`allows`、書いていないものは on) | `ai_contract::tool_policy::ToolPolicy` | `ai_host_contract::tool_policy::ToolPolicy` (形と読み方は同じ。チャットで使わない `normalized`・`unknown_providers` は写していない) |
| トークンの `tools` の形 (書いていない組み込みの提供元は off) | チャットサーバーの `server/src/policy.rs` の `ToolPolicy` (AI-Router の `router/src/policy.rs` の `ToolPolicy` の写し) | `ai_host_contract::tool_policy::ToolGrant` (`provider_allowed`・`tool_allowed`・`problems`)。名前を替えた: AI-Router では、トークンの形とループの形が同じ `ToolPolicy` という名前で、読み方 (書いていないものが off か on か) が逆だった |
| 提供元の名前の検査 (`is_provider_name`)・提供元の一覧 (`BUILTIN_PROVIDERS` 相当) | サーバーの `policy.rs`・AI-Router の `router/src/policy.rs` | `ai_host_contract::tool_policy::{is_provider_name, ToolProvider::ALL}` |
| 段 2〜3 の持ち物 (`tools` と `mcp_servers`) | (無し。`TurnPolicy` が方針から直に読んでいた) | `ToolAccess` (`has_provider`・`has_tool`)。サーバーは `Policy::access()` で作る |
| 段 3 の絞り (`narrow`) | AI-Router の `router/src/session_tokens.rs` の `narrow` (トークンの方針全体) | `ToolAccess::narrow` (組み込みツールの分だけ。誤りは `Widens(欄)`) |
| 段 4 の解決 (`tool_policy` 相当) と知らない名前 | サーバーの `turns/settings.rs` の `TurnPolicy` (AI-Router の `router/src/turns/settings.rs` の写し) | `ai_host_contract::tool_policy::TurnTools` (`policy`・`unknown_entries`)。サーバーの `turns/settings.rs` は、ハーネスの表と自分の道具を名前と提供元の表 (`known_tools`) にして渡すだけ (`tool_policy`) |

`ai-contract` の元の型 (`ToolProvider`・`ToolPolicy`・`mcp_provider`) と、core の再エクスポート・router の `BUILTIN_PROVIDERS`・`ToolPolicy` は消していない。AI-Router の router (方針と凍結した `turns`)・管理画面・RAG-System が読むので、A1 まで 2 つが並ぶ (方針の A1 の行と `tool_policy.rs` の冒頭に書いた)。

## 4 段の実装

| 段 | 実装 |
| --- | --- |
| 1. 機械 | 今あるスイッチはそのまま: `[turns] code_sandbox` (`Switch::CODE_SANDBOX`)・`http_request` (`Switch::HTTP_REQUEST`)・`[harness] searxng_url` と `web_search` (`Switch::WEB_SEARCH`)・MCP のサーバーの定義と `allowTools`・`denyTools` (MCP の層)。方針は「出さない理由を足すだけ」なので、スイッチが切った道具は、どの段が名指しても出ない (`ToolSpec::refusal` が先にスイッチを見る)。**口を足した**: ハーネスの `Reachability::router_service(ServiceKind) -> Option<bool>` (既定 `None` = 分からない) と `router_offers(offer, kind)` (`Some(true)` のときだけ真)。C3 のメディアと生成の道具は、行の `Switch` をこれで作る。チャットサーバーの `ChatReach` は今答えない (既定のまま) ので、分からないときは出さない。C6 が AI-Router の `capabilities` の `services` (使えるか・死活) で埋める |
| 2. アプリ | トークンの `tools` (`ToolGrant`) と `mcp_servers`。書いていない組み込みの提供元は off、MCP のサーバーは一覧に載せて `tools.providers` で `false` にしていなければ on。方針の検査は `ToolGrant::problems("tools")` (提供元の形でない名前・`builtin:files`・`builtin:photos` を断る) |
| 3. 利用者 | `ToolAccess::narrow(tools, mcp_servers)`。`narrow.tools` はトークンの `tools` と同じ形 (書いていない組み込みの提供元は off)、`narrow.mcp_servers` はトークンの一覧の部分。両方が持つものだけが残り、off は足し合わせる。トークンが持たないもの (組み込みの提供元・サーバー・トークンが off にしたツール) を on にする要求は、狭めたとも読まずに `Err(Widens("tools" か "mcp_servers"))`。2 回狭めても広がらない。短いトークンの要求と検証から呼ぶのは C5 |
| 4. ターン | `TurnTools { access, builtin, servers, known, mcp_tools }`。機械の提供元 (組み込みの 5 つと、機械の MCP のサーバー) を全部名指す: `access` が持ち、`builtin` が名指す (か `builtin` が無い) ときだけ on。`access` が off にしたツールは off。`builtin` がツールの名前だけを挙げると、そのツールだけが on で、同じ提供元のほかのツールは off のまま。空の一覧は何も無し。MCP のツールの名前は、機械の MCP の層が読んだサーバー (`mcp_tools`、下の「レビューで直したこと」の 1) のツールとして扱う。知らない名前は `unknown_entries` で、サーバーはターンを始める前に `400 invalid_builtin` で断る |

- アプリのツール (ターンの `tools`) は 4 段の外 (アプリが渡すかどうか)。`tool_search` は方針で外れない (読み込む道具が無ければ出ない) のは前のまま。
- `mcp:<サーバー>` (提供元) は、この機械に無いサーバーでも形で知っている名前とした (AI-Router と同じ。運用者がサーバーを外しても、アプリのターンが `invalid_builtin` にならない)。組み込みの道具の名前は、スイッチが切っていても知っている名前 (同じ理由)。MCP のツールの名前 (`mcp__…`) は、この機械のどのサーバーのツールでもなければ知らない名前。
- **新しく `invalid_builtin` になる名前** (締める向き。AI-Router と C1 では通っていた): `builtin:files`・`builtin:photos` (G10)・形の崩れた MCP のツールの名前 (`mcp____x`・`mcp__docs__`)・`mcp:` に空白だけ・128 文字を超える提供元の名前・制御文字を含む提供元の名前・この機械のどのサーバーにも無い MCP のツールの名前 (前は `mcp__<何でも>__<何でも>` が通った)。
- 今のサーバーには自分の道具 (C3) が無い。`known_tools` はハーネスの表と `ChatOwn::specs` を並べるので、C3 が道具を足すと `builtin` に書ける名前になる。C3 の道具の出し入れ (`ToolSpec::refusal` で行のスイッチと方針を見る) は C3 の仕事 (`own.rs` の冒頭に書いた)。

## 「常に許可」を固定できない束で読み取りに効かせない (やった)、読み取りはカードにせず断る

C2a の SE-33 の残る穴: トークンが束しか呼べず、束が公開 API の行を含むとき、ターンの中の続きのステップは束の別の行に回りうる。「常に許可」で確認を省いた読み取りの結果は、その別の行に渡る。

**やる、と決めた。** 「常に許可」の鍵は行を名指す (読み取りのカードは `read_tool:<行>:<ツール>`、SD-73)。行を固定できない束では、次のステップがどの行に行くかを AI-Router が決め、`X-AI-Prefer-Row` は頼むだけなので、利用者が許した行に結果が渡る保証が無い。保証できない許可を効かせない。

- `TurnModels::may_move()`: 公開 API の行を含みうる AI-Router の束で、ターンを行に固定していない (トークンが答えた行を名前で呼べない)。カードの行 (`CardRow`) に `fixed` を足した (`!may_move()`)。
- `AgentLoop::approval_for_reads()`: このループか親 (サブエージェントのとき) が `may_move` なら、方針から「常に許可」を外す (`ApprovalPolicy::without_always`)。全部を許す (`approval_mode: full`) は運用者 (`skip_confirmation`) とアプリの、どの行にも向けた判断なので残す。
- 効かせる先は、読んだ結果をモデルに渡すカード (`hands_on_a_read`): 読み取りのカード (`read_tool`、組み込みの読み取り・`run_code` の入力) と、アプリの読むツール (`reads: true`) のカード (`host_tool`、鍵は `host_read:<行>:<アプリ>:<鍵>`)。後者は実装を見て足した: アプリの読むツールは、ループの読み取りのカードでなく、アプリのツールのカードになる (`HostToolSpec::needs_card` が `confirm_reads` を見る)。Web 検索・`http_request`・委任のカードは、外へ出すものの確認で、読んだ結果を行に渡すものでないので対象にしない。
- **カードも出さない (レビューの 5)。** 固定できない束では、カードを押しても続きのターンが行に移れず結果を渡さない (C2a の `follow_on`。モデルには「もう一度頼んで」と伝わり、同じカードを繰り返す)。届かないと分かっているカードを出さず、運用者ができること (束の行を AI-Router のトークンの `models` に挙げる・接続の `confirm_reads` を切る) を書いた道具の誤り (`UNHELD_READ`) で断る。組み込みの読み取りは `AgentLoop::read_card`、アプリの読むツールは `run_host_call` (カードになるときだけ)。全部を許すときは読む。README に、この構成では確認の要る読み取りが使えないことと、運用者の手段 2 つを書いた。

## 束に固定された親の子の `permitted` (やった)

`subagent.rs` の `run_task_tool` は、子に渡してよい行を `models.row()` (束) で決めていた。親が `cloud-a` に固定されていても、子は束 `mixed` (同じ id なので `permitted`) に委任でき、束の別の公開 API の行に依頼文が渡りえた。

- `TurnModels::steps_row()`: ターンのステップが行く行 (固定した行。無ければ名指した行)。固定した行が行の表に無いことは無い (`named_rows` は行の表から作る) が、無ければ束でなくその行だけを表す行を作る (広い側に倒さない。呼ぶ名前 `wire.model` も行の名前にする: レビューの 7)。
- `run_task_tool`・`dispatch` の `Offer`・`build_tool_definitions` の `delegable_rows` は、親を `steps_row()` で見る。固定した親の子は、固定した行と運用者のネットワークの中の行にだけ委任できる。束を名指すと「外部の API の行なので」と断る。クリックの後の委任 (`execute_task_delegate_operation`) は、前からカードの `parent_model_id` (固定した行) で親を作っていた。
- `task` の定義に並べる行の一覧はターンの初め (固定の前) に作るので、固定した後もモデルは `mixed` を選べる。選ぶと `run_task_tool` が断る。モデルが 1 回無駄に呼ぶだけで、害は無い。

## G10 (チャットの側)

`ToolProvider` は初めから `files`・`photos` を持たない。トークンの方針・`builtin`・短いトークンの絞りで、それを書くと断る (方針は `tools.providers: "builtin:files" is neither one of …`、`builtin` は `invalid_builtin`)。

- 生成した型の差分は `chat/apps/chat-types/src/chatTools.generated.ts` の 1 行: `export type ToolProvider = 'builtin:media' | 'builtin:web' | 'builtin:generate' | 'builtin:code' | 'builtin:agent';` (前は先頭に `'builtin:files' | 'builtin:photos'`)。`CHAT_TOOLS` の表は同じ。
- **chat-ui の `ChatHostTool` から `provider` を消した** (`Omit<ChatToolInfo, 'provider'>`。レビューの 6。前の下書きは任意にしていたが、後方互換を残す形になるのでやめた)。アプリが自分のツールの表示に付ける型で、`ChatToolInfo` の `provider` (組み込みの提供元) を必須にしていた。アプリのツールは 4 段の外で、組み込みの提供元のどれでもない。chat-ui は `provider` を読まない (アイコンは `class`・`job`)。`toolInfo` の返す型は `ChatHostTool`。試験 (`traceTimeline.test.ts`) のアプリのツールから `provider: 'builtin:files'` を外した。G9 で `ChatHost` 全体を任意の口にするとき、ここは済んだものとして扱う。
- RAG-System の側 (自分のツールの分類と `ai_tool_policy` を自分のコードに持ち、`builtin_of` の除外をやめる) は S3、`ai-contract` から消すのは A1。方針の G10 の行は ✅ にせず、状態の欄に「チャット側済み」と書いた。

## 番人

- `harness/src/guards.rs` の `the_chat_reads_the_tool_policy_of_its_own_contract` (新): チャットの全部のクレート (workspace の `members`、試験も) のソースが `ai_contract::tool_policy` (と、それを持ち込む `ai_contract::*`) を名指さないこと。あわせて、チャットの `ToolProvider::ALL` に `builtin:files`・`builtin:photos` が無いこと。
- 同じファイルの `the_tool_policy_guard_finds_what_it_looks_for` (新): 見つけるものと見つけないものの見本。
- **字句の読み方を締めた (レビューの 2。`the_chat_names_none_of_ai_routers_queue` も同じ部品を読む)。** 前の下書きは `ai_contract as X` の形の別名だけを拾い、`{self as c}`・別名の連鎖・`r#tool_policy`・マクロの `$a` 経由・Cargo.toml で名前を替えた依存 (`package = "ai-contract"`) をすり抜けていた。
  - 別名は `use` と `extern crate` の項目の中を読み (`alias_pairs`)、`a as b` と `a::{self as b}` を拾い、どのファイルのものでもたどる (`followed`。別名の別名も)。
  - クレートの名前は、メンバーの Cargo.toml からも読む (`manifest_names`。`package = "…"` で付け替えた依存の鍵を、行の中の表と `[dependencies.名前]` の表の両方で)。
  - 生の識別子 `r#` は、エスケープした語として読む (`word`)。
  - マクロ (`macro_findings`): マクロの呼び出しと `macro_rules!` の本体の中で、クレートの名前がそれだけで現れたら (`m!(ai_contract)`: マクロが道にしうる)、クレートの道の部品がマクロの断片なら (`ai_contract::$part`)、`macro_rules!` の中で断片が見張る部品の前に置かれたら (`$krate::tool_policy`。`$crate` はチャット自身のものなので除く) 落ちる。道として読めるもの (`assert_eq!(x, ai_contract::lease::LeaseClass::Interactive)`) は前のとおり道として読む。
  - 見本を足した: 方針の番人に 7 つ (すり抜けた 5 つの形と `{…}` の断片、名前を替えた依存 2 つ)、見本で落ちないもの 4 つ (道だけのマクロ・`Tool::$tool` の `macro_rules!`・`$crate`・否定の `!(…)`)、順番待ちの番人に 5 つ。
- チャットのソースを集める所を `chat_sources` 1 つにした。
- `server/src/` に、モジュールの木に入らないファイル (`use ai_contract as contract;` と `contract::tool_policy::ToolProvider`) を一時に置き、番人がそのファイルを名指して落ちることを確かめた (消した)。前の書き方 (`use ai_contract::tool_policy::{mcp_provider, ToolPolicy, ToolProvider};` ほか、C2a までの 7 ファイルの形) は `the_tool_policy_guard_finds_what_it_looks_for` が見る。

## 試験の件数

| クレート・パッケージ | 前 (C2a の後) | レビューの前 | 後 |
| --- | --- | --- | --- |
| `ai-chat-server` | 95 | 99 | 100 |
| `ai-harness` | 199 (と ignore 1) | 205 (と ignore 1) | 208 (と ignore 1) |
| `ai-host-contract` (`--all-features`) | 6 | 14 | 15 |
| chat-ui (vitest) | 315 | 315 | 316 |
| SDK (vitest) | 71 | 71 | 71 |

- host-contract に足した 8: 提供元 (G10 の 2 つが無い・形の検査)・ループの方針 (ツールの言葉が提供元に勝つ・MCP のサーバー)・トークンの形 (JSON・誤りの欄)・段 2 (`what_the_token_does_not_name_is_off`: 作ったばかりのトークンは何も無く、全部を名指しても何も出ない)・段 4 (`a_request_narrows_and_never_widens`: ツールの名前だけ・トークンが off にしたツール・MCP のツールだけ・空の一覧)・知らない名前 (`entries_nobody_has_are_found`: `builtin:files`・`builtin:photos`・`mcp:`・`mcp____x`・`mcp__docs__`)・段 3 (`a_short_token_keeps_what_both_have`・`a_short_token_asks_for_no_more_than_the_token_has`)。段 2・4 と知らない名前の 3 つは、AI-Router の `router/src/turns/settings.rs` の同じ名前の試験 (C1 がサーバーに写したもの) を、チャットの型で書き直して移した。
- サーバー: `turns/settings.rs` の 3 つ (上の 3 つ) を host-contract に移し、2 つを足した (`known_tools` がハーネスの表と自分の道具・方針の解決と `invalid_builtin`)。`policy.rs` に 1 (G10: `builtin:files`・`builtin:photos` の方針を断る)。ターンの試験に 4: `a_lower_step_never_widens_the_one_above` (機械に無い `run_code`・`http_request`・`web_search` はトークンと要求が名指しても出ない・トークンが off にした `ask_user`・持たない提供元・作ったばかりのトークンは全部を名指しても組み込みツールを出さずアプリのツールだけ)・`a_tool_named_alone_leaves_the_rest_of_its_provider_out`・`an_entry_the_server_has_no_word_for_is_refused` (`builtin:files`・`builtin:photos`・`no_such_tool`・`mcp:`・`mcp__docs` は AI-Router に何も聞かずに 400、知っている名前は 200)・`always_allow_lets_no_read_through_on_a_bundle_the_turn_is_not_held_to` (固定できる束では「常に許可」で読みが走り、できない束ではカード)。95 − 3 + 2 + 1 + 4 = 99。
- ハーネス: `tool_spec.rs` に 1 (AI-Router のサービスを呼ぶ道具は、分からない・使えないときは出ず、使えるときも方針で切れる)・`llm_calls.rs` に 2 (`always_allow_lets_a_read_through_only_to_a_row_that_stays`: 組み込みの読み取りのカードで同じことを `AgentLoop::read_card` で見る、全部を許すは残る / `a_turn_held_to_a_row_sends_its_children_no_wider_than_that_row`)・`approval.rs` に 1 (`hands_on_a_read`・`without_always`)・番人 2。199 + 6 = 205。
- レビューの後に足したもの: host-contract 1 (`an_mcp_tool_named_alone_is_its_servers_as_the_machine_reads_the_name`)・ハーネス 3 (`mcp.rs` の `a_tools_public_name_is_read_as_the_machine_has_it`・`host_tools.rs` の `always_allow_for_an_apps_read_is_for_the_row_it_was_given_on`・`llm_calls.rs` の `a_childs_read_takes_no_always_allow_while_its_parent_may_move`)・サーバー 1 (`the_mcp_tools_a_request_names_are_read_by_the_machine`)・chat-ui 1 (`approvalCard.test.tsx` の `host_read:` の鍵。`useChatAgentSettings.test.tsx` にも足した)。番人の見本は、既存の 2 つの試験に足した。サーバーの `a_read_on_a_bundle_that_reaches_out_goes_only_to_the_row_that_asked` (C2a) と `always_allow_lets_no_read_through_on_a_bundle_the_turn_is_not_held_to`、ハーネスの 2 つは、固定できない束で読み取りがカードでなく `UNHELD_READ` の誤りになることを見る形に替えた。`an_entry_the_server_has_no_word_for_is_refused` は、この機械に無いサーバーの `mcp__docs__find` を 400 の側に移した。
- 変異で確かめた: `rows_may_move` を `self.models.may_move()` だけにすると `a_childs_read_takes_no_always_allow_while_its_parent_may_move` が落ちる (戻した)。
- 短いトークンの `capabilities` が狭めた組を返すこと (§10) は C6 の試験。

## 確かめたこと

- `cd chat/apps/backend-rs && cargo test --workspace --locked --all-features --no-fail-fast`: server 100・harness 208 (ignore 1)・host-contract 15。作業ツリーでは、別の子 (L2a) の書きかけの `llm-wire` のために `the_readers_of_the_stream_agree` (C2a が置いた「L2 が来たら落ちる」合図) だけが落ちる。HEAD の木に自分の `chat/` の変更だけを重ねた写し (scratchpad) では、それも含めて全部通る (下の回数)。
- `cargo clippy --workspace --all-targets --no-deps --locked --all-features -- -D warnings`: 警告 0。`Cargo.lock` は変わらない。
- `cargo build -p ai-chat-server --release --locked`: 通過。
- 型: `AI_ROUTER_WRITE_GENERATED=1 cargo test --locked --all-features -p ai-host-contract -p ai-chat-server -- the_frontend` で作り直した (差分は上の 1 行)。書き直さずに流しても通る。
- `cd chat && corepack pnpm install --frozen-lockfile`、chat-types の `tsc`、chat-ui の ESLint・`tsc`・vitest (316)・`build`・`build:bundle`・`check:example` (8 件、ヘッドレスの Chrome)、SDK の ESLint・`tsc`・vitest (71)・`build`、最小の例の ESLint・`tsc`。最小の例の `check:example` は流していない (AI-Router の `ai_router` の凍結した `turns` につなぐもので、この段はそこにも例のコードにも触れていない)。
- `cd apps/backend-rs && cargo check --workspace --locked --all-targets`: 通過 (`apps/` は変えていない)。
- `python3 -P scripts/check-doc-links.py` (切れたリンク 0)・`python3 -P scripts/check-code-doc-refs.py` (通過。`git ls-files` を読むので、まだ追跡していない `tool_policy.rs` の名指す文書は手で確かめた)・`python3 -m unittest discover -s scripts/tests` (24 件): 通過。

## A1 で消すもの (この段で並んだもの)

`ai-contract` の `tool_policy` (`ToolProvider`・`ToolPolicy`・`mcp_provider`)、core の `tool_policy` の再エクスポート (使い手が無くなれば `check_tool_policy` と設定の `ai_tool_policy` も)、router の `BUILTIN_PROVIDERS` と `policy.rs` の `ToolPolicy`、`apps/ai-types` の凍った `chatTools.generated.ts` の `ToolProvider` (`builtin:files`・`builtin:photos` を含む)。RAG-System が S3 で自分の分類に移ってから。

## レビューで直したこと

| 指摘 | 直したこと | 試験 |
| --- | --- | --- |
| 1 (MCP のツールの名前だけの指定で、トークンが許していないサーバーのツールまで出る) | 名前 `mcp__<安全名>__…` から提供元を読まない。安全名は設定の名前の安全な形で、2 つのサーバーが同じ形になりうる (`server` と `メール`)。口は host-contract の `McpToolNames` と `McpToolOf` (`Server(設定名)`・`Undecided`・`Unknown`)。答えるのはハーネスの `McpHost::tool_of`: 公開名 → 設定名の表 (サーバーの一覧から作ったもの)、表に無ければ安全名が 1 つのサーバーに決まるときだけそのサーバー、2 つ以上なら決まらない、無ければ知らない。サーバーは `builtin` の `mcp__` の項目だけを、ターンの前に尋ねて表にする (`turns::settings::mcp_tool_names`)。決まらない名前は出さず、知らない名前は `invalid_builtin`。AI-Router の `router/src/turns/settings.rs` の同じ読み方は直さない (A1 で消える) | host-contract・ハーネス・サーバーの 3 つ (上の件数) |
| 2 (番人のすり抜け) | 上の「番人」 | 見本 |
| 3 (子の側の道を見る試験が無い) | 親が固定できない束、子が `confirm_reads` の運用者のネットワークの行、`read_tool:<親>+<子>:read_file` の鍵で、読み取りが断られること。親が固定できれば「常に許可」が効くこと | `a_childs_read_takes_no_always_allow_while_its_parent_may_move` (変異で落ちることを確かめた) |
| 4 (アプリの読むツールの「常に許可」の鍵が行を含まない) | `reads: true` のツールの鍵を `host_read:<行>:<アプリ>:<鍵>` に (行は結果を見る行の値 `<接続>/<名前>`、子のカードは親と子を `+` で。`row_approval_key` と同じ作り)。`HostEntry::run` が `AgentLoop::viewers` の行を受ける。chat-ui の `ROW_SCOPED_KEY_PREFIXES` に `host_read:` を足した (会話とモデルの間だけ送る)。読まないツールの鍵は `host:<アプリ>:<鍵>` のまま: 結果は操作の知らせで、利用者が許したのはアプリの操作 (行によらない)。組み込みの書き込み・MCP の呼び出しの鍵と同じ扱い (SD-73 が行を入れたのは読み取り・検索・委任だけ)。`host:` を行の鍵にしなかったのは、読まないツールの許可までモデルを替えるたびに消えるため。前の形の鍵は読まない | ハーネス `always_allow_for_an_apps_read_is_for_the_row_it_was_given_on` (行 `test/row` に許した鍵で、その行では読み、別の接続の行 `cloud/other` ではカード)・chat-ui 2 か所 |
| 5 (README が、固定できない束の読み取りがクリックで読めるように読める) | 上の「カードも出さない」と README | サーバー 2・ハーネス 2 (上) |
| 6 (`ChatHostTool.provider` を任意にした) | 消した (上の G10) | chat-ui の tsc・vitest |
| 7 (`steps_row` の代わりの行が束の名前で呼ぶ) | 代わりの行の `wire.model` と `wire.id` を固定した行のものにした | `a_turn_held_to_a_row_sends_its_children_no_wider_than_that_row` に足した |
| 8 (記録と文書) | 方針の §2 の SE-33 の【】の残り・C3・C5・V1 の行・この記録の「書けない名前」「気づいたこと」「`task` の定義」 | |

## 残したこと

- **C3**: `web_search` の `Switch` に AI-Router の `search` (`router_offers(offer, ServiceKind::Search)`) を足すのは、呼び出しを `/v1/search` に替えるのと同時に (先に足すと、出るのに SearXNG の URL が無いまま呼ぶ)。サーバーの自分の道具は、行の `Switch` を `router_offers` で作り、出すときに `ToolSpec::refusal(offer, true)` (スイッチと方針) で切る (`ChatOwn` が `HostToolSet` に足す道具は、今は方針を見ずに出る。自分の道具が無いので害は無い)。方針の C3 の行に書いた。
- **C5**: 短いトークンの要求と検証から `ToolAccess::narrow` を呼び、`Widens` を `400 narrowing_widens` にし、`narrow.tools` を `ToolGrant::problems("narrow.tools")` で検める。ターンは狭めた `ToolAccess` を `turns::settings::tool_policy` に渡す。`narrow.tools` の形を `ToolGrant` にしたのは C2b が先に決めたもので、AI-Router の短いトークンは提供元の一覧の形 (方針の C5 の行)。
- **C6**: `capabilities` の `tools` は、トークンか短いトークンの `ToolAccess` を `TurnTools` (`builtin` なし) にかけた方針と、機械の段 (`offered_tools`) から。`ChatReach::router_service` を AI-Router の `capabilities` の `services` で埋める (方針の C6 の行)。
- **S3**: RAG-System の画面がアプリのツールに `provider` を付けていれば、新しい chat-ui で型が落ちる (外すだけでよい)。`builtin` に `builtin:files`・`builtin:photos` を書けば `invalid_builtin` になる (今の `builtin_of` は除いている)。アプリの読むツールの「常に許可」の鍵は `host_read:<行>:…` になり、RAG-System の画面が覚えた古い `host:` の鍵では読みが通らない (聞き直す)。
- **`the_readers_of_the_stream_agree`**: L2a のコミットが入ると、HEAD でも落ちる (L2b で反転するまで)。そのとき `#[ignore]` にするのは、この段のコミットに入れず、親の指示で別に行う。

## 気づいたこと

- **アプリの読むツールの「常に許可」の鍵が行を含まなかった** (前の下書きの「気づいたこと」の 1)。レビューで実害ありとされ、この段で直した (上の 4)。
- **MCP のツールの結果は、`confirm_reads` の行でも読み取りのカードにならない** (前の下書きの「気づいたこと」の 2)。`reads_storage` は表の `Read` と `run_code` の入力だけを見る (`approval.rs`)。SR-25 の範囲は「ファイルを読むツール」だった。一方、`tool_reads` は SC-51 で MCP の結果を「読んだ」と数え、扱いが揃っていない。運用者が置いた MCP の中身を `confirm_reads` の行へ黙って渡してよいかは、方針の V1 の行に送った。

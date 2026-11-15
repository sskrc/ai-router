# SDK をチャットサーバーに向け、名前を `@sskrc/chat-sdk` にした (段 P2、2026-11-08)

★ の段。読むだけの子のレビューの指摘 (下の「レビューで直したこと」) を直してからコミットした。

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §1 (「アプリ固有のツール」の「アプリの側の道具」)・§9 の P2 の行 (C1・C2a・C4・C5・C6 の注記)・G7 の行。先に済んだ段は [chat-product-split-c1-2026-11-07.md](chat-product-split-c1-2026-11-07.md) (`not_kept`)・[chat-product-split-c2a-2026-11-08.md](chat-product-split-c2a-2026-11-08.md) (`turn_started.row`・`turn_end.row`・接続のコード)・[chat-product-split-c4-2026-11-08.md](chat-product-split-c4-2026-11-08.md) (ファイルのコード・`X-AI-End-User` の綴り・`fileContent` の見出し)・[chat-product-split-c5-2026-11-08.md](chat-product-split-c5-2026-11-08.md) (短いトークンのコード・取り消し・例の `check.mjs`)・[chat-product-split-c6-2026-11-08.md](chat-product-split-c6-2026-11-08.md) (`/v1/capabilities` の形・`/v1/models` が無い・`router_unavailable` の `Retry-After`)・[chat-product-split-g1-2026-11-08.md](chat-product-split-g1-2026-11-08.md) (`ChatTransport.fetchCapabilities`・`ChatHostTool.descriptions`)・[chat-product-split-g9-2026-11-08.md](chat-product-split-g9-2026-11-08.md) (口を渡さない例)。SDK の最初の形の記録は [ai-router-sdk-2026-11-01.md](ai-router-sdk-2026-11-01.md)。

## 名前

| 前 | 後 |
| --- | --- |
| パッケージ `@rag-system/ai-router-sdk` (`./mcp` も) | `@sskrc/chat-sdk` (`@sskrc/chat-sdk/mcp`)。tarball は `sskrc-chat-sdk-0.2.0.tgz` |
| `@rag-system/example-minimal-chat` | `@sskrc/example-minimal-chat` |
| `AiRouterClient`・`AiRouterClientOptions` | `ChatClient`・`ChatClientOptions` |
| `AiRouterError`・`isAiRouterError` | `ChatServerError`・`isChatServerError` (`ChatError` はアプリのサーバーが断るもので、そのまま) |
| `describeRouterError` | `describeServerError` |
| `client.ts` の手書きの `Capabilities` | `@sskrc/chat-types/capabilities` の `Capabilities` (と `RowInfo`) を再エクスポート |
| 試験の模擬 `testing/fakeRouter.ts` (`FakeRouter`) | `testing/fakeChatServer.ts` (`FakeChatServer`・`row`) |
| 例の `check/fakeLlm.mjs` (OpenAI 互換の台本) | `check/fakeRouter.mjs` (AI-Router の `/v1/capabilities` と Anthropic の形の `/v1/messages` の台本) |
| 例の環境変数 `AI_ROUTER_URL`・`AI_ROUTER_TOKEN`・`AI_ROUTER_MODEL`、確かめの `AI_ROUTER_BIN` | `CHAT_URL`・`CHAT_TOKEN`・`CHAT_MODEL`、`AI_CHAT_BIN` |
| MCP の `clientInfo.name` `ai-router-sdk` | `chat-sdk` |

公開の API の名前に `router` を持つものは無い (試験 `package.test.ts`)。古い名前を読む互換は書いていない。

## 変えたこと

| 置き場 | 中身 |
| --- | --- |
| `client.ts` | `ChatClient`。`models()` (`/v1/models`) を消した (モデルは `capabilities().rows`)。`capabilities({ endUser })` (アプリのトークンが利用者を名指す)。`revokeSessionToken(id)` (`DELETE /v1/session-tokens/{id}`)・`revokeSessionTokens(endUser)` (`DELETE /v1/session-tokens?end_user=` を `encodeURIComponent` で)。`X-AI-End-User` は `endUser` が `undefined` でなければ送る (空の名前を黙ってアプリ自身に落とさず、サーバーの `invalid_end_user` にする) |
| `errors.ts` | `ChatServerError`。`CHAT_ERROR_STATUS` (チャットサーバーの誤りのコード 58 と状態)・`ChatErrorCode`。`temporary` の分類 (下)。`Retry-After` は 0〜86,400 の整数の秒だけを読む (空・16 進・指数・小数・符号・日付・1 日を超えるものは読まない)。`router_not_configured`・`not_yet` は無い。管理の API の `detail` を消した (チャットサーバーに管理の API はまだ無い。P3) |
| `sessionTokens.ts` | `revoke(user)`・`revokeOne(id)` (`session_token_not_found` は `false`)・`forget(user)` (その利用者だけ)・`renew(user, refused)` (断られたトークンの代わり)。期限が近いときの作り直しと 401 の作り直しは、同時の呼び出しの間で 1 本 (`next`: 確かめと作るのを 1 歩で)。`narrowing_widens` は作らずに誤りとして返る (覚えない) |
| `status.ts` | `chatStatus` を新しい形で読む。`callableRows` (名前ごとに最初の接続の行だけ・`down` を除く。G1 の画面と同じ決まり)・`defaultModelOf` (`callableRows` のうち `up` の最初)。`ChatModelRow.id` はターンの `model` に書く `name` (行の値 `<接続>/<名前>` ではない)、`provider` は接続、`model` は空 (上流の名前は出さない)、`thinking`・`thinking_levels`・`images`・`context_length` は行のもの。`tools` は `tools.names` から `tool_search` を除いたもの (前は空)。`router`・`connections`・`services`・`short` はアプリが読む (AiStatus に場所が無い) |
| `files.ts` (新) | `FILE_HEADERS`・`fileHeaders`・`fileResponse` (Fetch の `Response`)・`proxyFile(res, file)` (Node の `http`)。下の「ファイルの見出し」。`ChatBackend.fileContent` は `fileResponse` を通した答えを返す |
| `chat.ts` | `ChatBackend` を `ChatClient` で。利用者の道 (`Line`: クライアント・名指す利用者・短いトークン) の呼び出しは全部 `onLine` を通り、短いトークンの 401 で 1 回だけ作り直して (`SessionTokens.renew`) 呼び直し、また 401 ならそのまま返す (ターンの始め・決定・つなぎ直し・呼び手のツールの答え・止める・ファイル・capabilities)。`ChatBackend.capabilities(owner)` (新。利用者の短いトークンでの `/v1/capabilities`)。既定のモデルは `defaultModelOf(利用者の capabilities)`。`turn_end.row` で会話の `row_id` を書き直す (始めは `turn_started.row`)。ツールのファイルは `ChatBackend.uploadFile` を通る (同じ 401 の作り直し)。文の「AI-Router」「router」をチャットサーバーに |
| `hostTools.ts`・`screen.ts`・`store.ts`・`liveTurn.ts`・`conversations.ts`・`mcp.ts` | 型の名前と注釈の言い方だけ |
| `index.ts` | 上の名前・`CHAT_ERROR_STATUS`・`ChatErrorCode`・`SessionTokensRevoked`・`files.ts` の 4 つ・`callableRows`・`defaultModelOf`・`Capabilities`・`RowInfo` |
| `README.md` | 全部書き直した (チャットサーバーに向けた形・`temporary` の表・ファイルの見出し・`X-AI-End-User` の綴り・短いトークンを画面に渡す前にアプリが決めること・取り消しは作り直しを止めない・読むツールは `confirm_reads` の接続でカードになる・tarball の取り方) |
| `package.json` (SDK) | `files` (`dist`・`src`、試験と `src/testing` を除く) と `prepack` (`tsc -p tsconfig.build.json`)。前は `dist/` が tarball に入らなかった (下の「レビューで直したこと」の 6) |
| chat-ui の `package.json`・`src/exports.test.ts` | `files` (`src`・`assets`・1 ファイルの束の 2 つ・README) と `prepack` (`build:bundle` と同じ)。試験に「`exports` の行が `files` に入る」 (ui-kit の `exports.test.ts` に倣った) |
| 例 (`example-minimal-chat`) | `ChatClient` で `CHAT_URL` のチャットサーバーへ。`/api/status` と新しい `/api/capabilities` は利用者の短いトークンの capabilities (5 秒覚える) から。画面の transport に `fetchCapabilities` (例のサーバーを仲立ちにする: 画面は短いトークンを受け取らない、C5 の例の作りのまま)。`ChatHost.tools` に 2 つのツールの `labels`・`descriptions` (G1)。`EXAMPLE_NARROWING` は C5 で既に `CHAT_NARROWING` の形 (`tools: {}`) で、変えたのは注釈だけ |
| 例の `check/check.mjs` | 下の「例の台本」 |
| `chat/package.json` | 変えていない (C5 で `@sskrc/ai-router-types` の overrides は消えていた) |
| `chat/pnpm-lock.yaml` | 例の依存の名前 1 行 |
| `chat/apps/chat-types/package.json` | 変えていない (`./capabilities`・`./sessionTokens` は C5・C6 で出口にあった) |
| `chat/README.md` | 木の名前・P2 の文・`X-AI-End-User` の綴りと画面に返すときの見出し・短いトークンの取り消しの SDK の口 |
| `chat/apps/chat-ui/README.md` | 「通信」に SDK の段落を 1 つ (`ChatBackend`・`chatStatus`・`fetchCapabilities`・`fileContent`/`proxyFile`。例はファイルの道を持たないこと) |
| 直下の `README.md` | 「組む・試す」の最小の例の確かめを `AI_CHAT_BIN` と `cargo build -p ai-chat-server` に (80 行以降の古い SDK の名前は V2) |
| `scripts/pack-packages.sh` | 注釈 (SDK の名前・`@sskrc/ai-router-types` の古い文・`dist/` の文を事実に)。詰めた後に、各 tarball に `exports` が名指すファイルが全部あるかを見る (無ければ失敗) |
| `.github/workflows/ci.yml` | `router-e2e` が `ai_chat` (`cargo build -p ai-chat-server --bin ai_chat`) も作り、例は `AI_CHAT_BIN` で。rust-cache に `chat/apps/backend-rs`。chat/ の install の段の名前の古い文 |

`scripts/vendor-packages.py` は SDK の名前を持たず、変えていない (`check` は通る)。

## 誤りのコードと `temporary`

`CHAT_ERROR_STATUS` は、チャットサーバーのソースから読んだコードと状態を全部持つ。試験 `errors.test.ts` が、`chat/apps/backend-rs/server/src` (試験のモジュールとファイルを除く) の `StatusCode::X, "code"`・`invalid("code")` (400)・`limits.rs` の `code: "…"` (429) と、ハーネスの `host_tools.rs` の `host_*` (400) を読み、両向きに突き合わせる (サーバーが言うコードは表にその状態で・表のコードはサーバーが言う)。`router_not_configured` (C2a で無くなった)・`not_yet` (C6 で無くなった) は表に無い。

`temporary` は状態で決める (1 か所、`errors.ts` の `TEMPORARY`)。試験は、一時的なコードの一覧を手で書いて比べる。

| 状態 | コード | `temporary` | 理由 |
| --- | --- | --- | --- |
| 0 | `unreachable` | はい | 答えが無い |
| 408 | `upload_idle` | はい | 送る側が止まった。席と量は返っていて、同じものを送り直せば新しいアップロード (HTTP の 408 の意味のまま) |
| 429 | `too_many_running`・`busy`・`rate_limited`・`uploads_busy`・`too_many_session_tokens`・`auth_throttled` | はい | 数と 1 分。`Retry-After` (1・5・30・足止めの残り) |
| 502・504 | (前の proxy) | はい | サーバーに届かなかった |
| 503 | `router_unavailable` (`Retry-After: 1` は巡回を起こした直後・`5` は答えない)・`model_down` (`5`) | はい | 1 分の数に数えない (C6) |
| 400・404・409・413・416 | 要求の形・無い名前・`narrowing_widens`・`invalid_ttl`・`file_id_taken`・`file_too_large`・`range_not_satisfiable` ほか | いいえ | 要求を直す |
| 401・403 | `invalid_token`・`connection_not_allowed`・`router_token_missing`・`approval_mode_not_allowed`・`end_user_mismatch`・`session_token_not_allowed` ほか | いいえ | トークンと方針 (短いトークンの 401 は `ChatBackend` が 1 回作り直す。上) |
| 424・500・507 | `router_token_refused`・`connection_not_configured`・`internal`・`files_full` | いいえ | 運用者か利用者が直すまで続く |

`describeServerError` (画面の言葉、英語): `model_not_found`・`model_down`・`router_unavailable`・数の 3 つ・接続と結び付けの 4 つ (運用者の設定と言う)・`narrowing_widens` (アプリの設定)・`approval_mode_not_allowed`・`unreachable`・401。

## 短いトークン

- 発行は今のまま (`SessionTokens.get(user)`。`narrow` は必須、`ttlSeconds` 既定 30 分、残り 2 分で作り直す)。答えの `id`・`expires_at` を読む。**画面に渡す前に、利用者の名 (`get` の引数)・期限 (`ttlSeconds`)・狭め方 (`narrow`) をアプリが決める**のは、前から API の形 (`narrow` が無いと作れない) で、README に書いた。既定の `CHAT_NARROWING` は `skip_confirmation: false`。
- 取り消し: `revoke(user)` (`DELETE /v1/session-tokens?end_user=` を `encodeURIComponent` で: `+` は `%2B`、空白は `%20`。サーバーは `+` を `+` と読む)・`revokeOne(id)`。先に覚えを捨ててからサーバーに頼む。その間に作られていたものは、作る要求の行 (INSERT) が取り消し (DELETE) より先に確定していればサーバーが取り消し (使えば 401 で作り直される)、後に確定したものは残る。**`revoke(user)` は SDK の作り直しを止めない** (次の `get`・401 の作り直しが新しいトークンを作る): 利用者を締め出すアプリは、先に自分の側でその利用者を止める (README に書いた)。
- 401: `ChatBackend` は、短いトークンの呼び出しが 401 なら `renew(user, 断られたトークン)` で作り直して 1 回だけ呼び直し、また 401 ならその誤りを返す (作り直し続けない)。`renew` は、断られたトークンが今も覚えているものなら新しく作り、もう替わっていれば今のものを返す。同時に断られた呼び出しが作るのは 1 本。期限の後もターンは止まらない (C5) ので、長いターンのつなぎ直しと呼び手のツールの答えは新しい短いトークンで続く (持ち主は `<トークン>/<利用者>` で同じ)。アプリのトークンの 401 はそのまま言う。
- 期限が近い (`renewBeforeSeconds` を切った) トークンを同時に読んだ呼び出しが作るのも 1 本。下書きは呼び出しごとに 1 本作り (レビュー役の実測: 1 本→11 本)、`session_tokens_per_user` と 1 分の枠を食った。確かめと作るのを 1 歩にした (`next`: 待っていたトークンがまだ覚えているものかを見て、替わっていればそれを返す)。
- `narrowing_widens` は短いトークンを作らない誤り (`temporary` でない) で、狭め方を決めたアプリのターンは失敗になる (アプリのトークンに落ちない。前のまま)。
- `X-AI-End-User` は `endUser` が `undefined` でなければ送る。空の名前は送られて `400 invalid_end_user` になり、黙ってアプリ自身のファイルに落ちない (試験)。

## ファイルの見出し (`proxyFile`・`fileResponse`)

C4 のレビューの指摘: アプリが `ChatBackend.fileContent` の答えの本文と型だけを写すと、道具が作った `text/html` (`create_simulation`) や SVG (`run_code`) がアプリのオリジンで動く。

- `FILE_HEADERS` (`content-type`・`content-length`・`content-range`・`accept-ranges`) は来たとおりに写す (型が無ければ `application/octet-stream`。`content-encoding` があれば `content-length` を写さない: `fetch` が解いた本文の長さと合わない)。ほかの見出し (`set-cookie` など) は写さない。
- 動かさないための見出しは、**来たものによらず**いつも付ける: `content-disposition: attachment` (来た値の引数、つまりファイルの名前は残し、`inline` も `attachment` に)・`x-content-type-options: nosniff`・`content-security-policy: sandbox`・`cache-control: private, no-store` (利用者 1 人のもの)。下書きは来たものを写し、無いときだけ足していたので、間の proxy が `inline` や `sandbox` の無い方針を送ると、そのまま通った (レビュー役は headless Chrome で、アプリの Cookie が iframe の中のスクリプトに読めることを確かめた)。
- **`ChatBackend.fileContent` は `fileResponse` を通した答えを返す** (`ChatClient.fileContent` は線の上のまま)。理由: アプリが誤りにくい。Fetch の形のフレームワーク (Hono・Next.js・Deno・Bun) のアプリは、答えをそのまま返せば安全で、本文と型を写す手間をかける理由が無くなる。Node の `http` のアプリは `proxyFile` で書く (同じ見出しを、もう一度付けても同じ)。上流の生の答えが要るのは SDK の中の道具 (`ChatClient`) だけで、そちらは残した。
- `proxyFile(res, file)` は、渡されたときに `res` が去っていれば (`destroyed`・`writableEnded`) 上流の本文を取り消して終わる。去っていなければ状態と見出しを書いてから本文を流し、`drain` を待つ前にも `res.destroyed` を見る (`close` はもう来ていて待っても来ない)。画面が去ると読み手を止める。下書きは、去った `res` で呼ぶと `close` を待つ Promise が解けず、上流も閉じなかった (レビュー役の実測: 3 秒後も `{pulls:2, cancelled:false, finished:false}`)。
- README と chat-ui の README に「本文と型だけを写さない」を書いた。

## `X-AI-End-User` の綴り

AI-Router の互換 API はこの見出しの ASCII をそのまま読み、チャットサーバーは percent-encode を解いて読む (`a%41` はチャットサーバーでは `aA`、AI-Router では `a%41`)。SDK はいつも `encodeURIComponent` で送る (`a%41` という名前は `a%2541`。試験)。チャットサーバーは AI-Router にこの見出しを送らない (本文の `metadata.user_id`)。SDK の README と `chat/README.md` に書いた。

## capabilities

- SDK の手書きの `Capabilities` を消し、生成の型を使う。`kind` は `row`・`bundle` (AI-Router の `llm` の絞りは無くなった)。束も `rows` にある。
- 同じ `name` が 2 つの接続にあれば、後の接続の行はターンの `model` から呼べない (サーバーの `rows_for` は最初に名前を持つ接続で決め、落ちていれば `model_down`) ので、メニュー (`chatStatus`) にも既定のモデルにも出さない。G1 の画面の `callableRows` と同じ決まり (G1 の方は `down` も残して「応答がありません」と書く)。
- 既定のモデルは `state === 'up'` の最初。`unknown` だけのときは選ばない (ターンは「モデルが無い」で失敗する)。メニューには `unknown` も出す (`reachable: null`)。

## ターン

`turn_started.row` (分かっている行: 束なら束の名前) で行を開き、`turn_end.row` (答えた行) で会話の `row_id` を書き直す (C2a の送り)。画面の `session` の出来事は始めのまま (chat-ui は 2 つ目の `session` で行を替えない)。再読み込みの後は会話の `row_id` (答えた行) が出る。`host_tool_call`・`host-results`・`decisions`・`stop`・`stream?after=`・`transcript_append`・`files` と `not_kept`・`status` (AI-Router の待ち `ai_router_wait` はサーバーが `status` にする) は前の扱いのままで、チャットサーバーの SSE と合う (例の台本で、本物の実行ファイルに対して確かめた)。

## 例の台本 (`check/check.mjs`)

C5 の後は AI-Router の実行ファイルにつないで短いトークンの所で落ちていた。今は次で動く。

- `ai_chat` (`AI_CHAT_BIN`、無ければ `chat/apps/backend-rs/target/{release,debug}/ai_chat`) を、使い捨ての置き場と設定 (`[router]`・`[[connections]] ai_router`・`poll_seconds = 5`・`stale_seconds = 60`・**`confirm_reads = false`**) で起こし、`token create --router-token` でアプリのトークンを作る。方針は `{"connections": ["router"], "tools": {"providers": {"builtin:agent": true}}, "files_bytes": 1048576}`。
- AI-Router は台本 (`fakeRouter.mjs`、Node): 結び付けたトークンだけを受け、`/v1/capabilities` (AI-Router の形、行 `fake`) と `/v1/messages` (Anthropic の形の流れ、`X-AI-Row: fake`、`message_start` は 0 で読んだ量は `message_delta`) を答える。台本の中身は前の `fakeLlm.mjs` と同じ (Anthropic のブロックを読むように直した)。
- `confirm_reads = false` を書いたのは、例の読むツール (`list_notes`) が「すぐ動く」ことを見せる台本だから。既定 (AI-Router の接続は読み取りの確認を待つ、SR-25) のままでは `list_notes` もカードになる (1 回目に流したときにそうなって、続く 7 件が落ちた)。注釈に運用者の判断と既定を書いた。
- 足した確かめ: 「できること」(モデル `Scripted model`・アプリのツール 2 つが画面の言葉と説明で出る・汎用の文でない・`Update the task list` (アプリのトークンにはある `todo_write`) と `Find tools` (`tool_search`) が出ない・例のサーバーの `/api/capabilities` の答えは短いトークンのもので `tools.names` が空)、短いトークン (`aics_1.`・`short.end_user`・元のトークンの `id` を言わない・`files_bytes_per_user` が狭い・組み込みツールが無い・短いトークンで作れず取り消せない・`approval_mode_not_allowed`・`check-user` と `a+b@example.com` を名前で取り消すと次から 401 で作り直される・`revokeOne` は 1 回だけ真)、ページと `/api/*` の答えにアプリのトークンも `aics_` も無い、`proxyFile` を通したファイル (HTML を上げて、`attachment`・`sandbox`・`nosniff`・HTML でない型・`Range` の 206 と `Content-Range`・別の利用者の名では `file_not_found`)。
- 前からの確かめ (往復・読むツール・カードの承認と拒否と失敗と再実行・再読み込み・口を渡さない例のファイル (G9)・RS-24・RS-25・利用者の分離・コンソール) は、どれも同じ文で通る。モデルに渡ったツールの一覧は Anthropic の形 (`tools[].name`)、拒否が伝わったかは `tool_result` のブロックで見る。

## RN7 の番人 (`apps/backend-rs/router/src/guards.rs`)

`ALLOWED` に `@rag-system/` の例外は無い (P の記録のとおり RN8 が外していた)。番人の範囲 (`apps/backend-rs`・`apps/ai-worker`・`setup`・`deploy`・`scripts` ほか) に `@rag-system/` も `rag-` も無い (`scripts/pack-packages.sh` の SDK の名前は `ai-router-sdk` で、もともと番人の語ではない。今は `chat-sdk`)。`chat/` は番人の範囲の外で、`chat/` にも `@rag-system/` は残っていない。外す例外は無い。

## 試験

| 対象 | 前 | 後 (レビューの前) |
| --- | --- | --- |
| SDK (vitest) | 74 | 95 (88) |
| 例の `check:example` | 16 (C5 の後は AI-Router に対して 2 つ目から落ちた) | 18 (本物の `ai_chat` と台本の AI-Router に対して全部通過) |
| chat-ui (vitest) | 370 | 371 (`exports.test.ts` の 1 件) |

SDK に足したもの:

- `errors.test.ts` 2: 表とサーバーのソースの両向きの突き合わせ・`temporary` の分類。
- `files.test.ts` 5: Node の道で見出しと Range が落ちない・Fetch の `Response`・上流が緩くても動かさない見出しを付ける (`ChatBackend.fileContent` の答えも)・去った画面には何も読まず終わる・画面が去ると読むのをやめる。
- `package.test.ts` 3: 名前と出口と依存・`exports` の行が tarball に入る (`files` と `prepack`)・古い名前が無い。
- `client.test.ts` +7: capabilities の形と `/v1/models` が無い・`Retry-After` (503/424 と、読まない形)・`a%41` の綴りと空の名前・`narrowing_widens`・名前での取り消し (`+` と空白)・id での取り消し・401 の作り直しが同時に 10 本で 1 本・期限の近いトークンを同時に 10 本で 1 本・`forget` はほかの利用者を残す・`chatStatus` を 2 つに分けた。
- `chat.test.ts` +4: `turn_end.row` の `row_id`・401 で作り直す (ターンの始めと、つなぎ直し)・作り直した後も 401 なら誤り (アプリのトークンの 401 は作り直さない)・同時の 401 で作るのは 1 本。既定のモデルの試験は capabilities の行から選ぶ形に書き直した。

変異 (1 つずつ入れて vitest を流し、戻した。どれも落ちる)。レビューの前の 12 個:

| 変異 | 落ちた試験 |
| --- | --- |
| `FILE_HEADERS` から `content-security-policy` を外す (下書きの形で) | `files.test.ts` の Fetch の試験 |
| 無いときに言い直さない (下書きの形で) | `files.test.ts` の 2 つ |
| 408 を一時的でないに | `errors.test.ts` の分類 |
| 424 を一時的に | `errors.test.ts` の分類・`client.test.ts` の `Retry-After` |
| 取り消しの問い合わせを `URLSearchParams` (`+` と空白の取り違え) に | `client.test.ts` の名前での取り消し |
| `row_id` を `turn_started.row` のまま | `chat.test.ts` の答えた行 |
| 401 で作り直さない | `chat.test.ts` の作り直し |
| `X-AI-End-User` を encode しない | `client.test.ts` の 2 つ |
| 表に `router_not_configured` を戻す | `errors.test.ts` の突き合わせ |
| 同じ名前の後の接続の行を外さない | `client.test.ts` の `chatStatus` |
| `not_kept` を捨てる | `chat.test.ts` のファイル |
| `forget` が新しいトークンも捨てる (下書きの形で) | `client.test.ts` の `forget` |

レビューの後 (レビュー役の生き残り 5 個と、直したものの 6 個):

| 変異 | 落ちた試験 |
| --- | --- |
| a: 401 の作り直しを終わりなく続ける | `chat.test.ts` の「作り直した後も 401 なら誤り」 |
| b: `forget` が全部の利用者を捨てる | `client.test.ts` の「`forget` はほかの利用者を残す」 |
| c: 空の `endUser` を黙ってアプリ自身に落とす | `client.test.ts` の綴りの試験 |
| d: アプリのトークンの 401 も作り直す | `chat.test.ts` の「作り直した後も 401 なら誤り」 |
| e: `onLine` がトークン無しで `forget(owner)` してから `get` | `chat.test.ts` の「同時の 401 で 1 本」 |
| e2: `renew` が断られたトークンを見ない | 同上・`client.test.ts` の `renew` |
| 下書きの `proxyFile` に戻す | `files.test.ts` の「去った画面」(終わらずに時間切れ) |
| g: 上流の `content-disposition` を写す | `files.test.ts` の「上流が緩くても」 |
| g2: 上流の `content-security-policy` を写す | 同上 |
| h: 期限の近いトークンの作り直しを呼び出しごとに | `client.test.ts` の 2 つ |
| i: `Retry-After` を `Number()` で読む | `client.test.ts` の `Retry-After` |

`proxyFile` の冒頭の「去っていれば終わる」だけを外す変異は落ちない: 本文を 1 つ読んだ後の `res.destroyed` の確かめでも終わり、上流を取り消すため (二重の守り)。

## 確かめたこと

重いコマンドは、どれも `flock /tmp/claude-heavy.lock systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0` で包み、流す前に `free -m` を見た。

- `cd chat && corepack pnpm install --no-frozen-lockfile --offline` (lock の差は例の依存の名前 1 行) の後、`--frozen-lockfile` が通る。
- SDK: ESLint・`tsc`・vitest (95)・`build`。chat-types: `tsc`。例: ESLint・`tsc`。chat-ui: ESLint・`tsc`・vitest (371)。
- `check:example`: HEAD を `git archive` で scratchpad に写し、`cargo build -p ai-chat-server --release --locked` (別の `CARGO_TARGET_DIR`) で組んだ `ai_chat` を `AI_CHAT_BIN` で渡して 18 件とも通過 (作業ツリーには B1 の書きかけがあるため)。レビューの前にも、HEAD と同じ実行ファイルで 3 回通った。このホストの Node 22.22.1 は型を読み飛ばせないので、scratchpad に `typescript` の `transpileModule` の `--import` loader を置いて流し、終わってから消した。「できること」の画面 (`check/out/p2/capabilities.png`) を見た。会話に残った `row_id` は `fake` (`X-AI-Row`)。チャットサーバーのログにトークンは出ない。
- `scripts/pack-packages.sh` (scratchpad へ): 新しい検査が通る。`sskrc-chat-sdk-0.2.0.tgz` は `dist/` (`prepack` で組む) と試験を除いた `src/` (44 ファイル)、展開した `dist/index.js` を import できる。`sskrc-chat-ui-0.2.0.tgz` に `dist/ai-chat.bundle.js`・`.css`。`dist/` を抜いた SDK の tarball では検査が `./dist/index.js`・`./dist/mcp.js` を挙げて失敗する。`scripts/vendor-packages.py check`: OK。
- `python3 -P scripts/check-doc-links.py` (切れたリンク 0)・`check-code-doc-refs.py` (通過)・`python3 -m unittest discover -s scripts/tests` (24)。
- `rg '@rag-system/ai-router-sdk|ai-router-sdk' chat scripts .github README.md docs --glob '!docs/AI/**'` の残り: 直下の `README.md` (80 行)・`docs/ai-router.md` (29・1164・1229 行) (V2。下)、SDK の最初の形の記録の名前 `ai-router-sdk-2026-11-01.md` (`index.ts`・`mcp.ts`・README。記録は動かない)、`package.test.ts` の番人の型。

## レビューで直したこと

| 指摘 | 直したこと | 試験 |
| --- | --- | --- |
| 1 (必須。去った `res` で `proxyFile` が終わらず、上流も閉じない) | 上の「ファイルの見出し」。渡されたときに去っていれば本文を取り消して終わる。`drain` を待つ前にも `res.destroyed` を見る | `files.test.ts` の「去った画面には何も読まず終わる」(下書きの `proxyFile` に戻すと、終わらずに落ちる) |
| 2 (上流の安全の見出しを来たとおり写す) | `attachment` (名前は残す)・`nosniff`・`sandbox`・`private, no-store` を来たものによらず付ける。`ChatBackend.fileContent` は `fileResponse` を通した答えを返す (理由は上) | `files.test.ts` の「上流が緩くても」(`inline`・`sandbox` の無い方針・`sniff`・`public` を送る上流と、`ChatBackend.fileContent` の答え) |
| 3 (期限が近いときの作り直しが 1 本にまとまらない) | `SessionTokens.next` (上の「短いトークン」) | `client.test.ts` の「期限の近いトークンを同時に 10 本読んで、作るのは 1 本」 |
| 4 (変異 14 個のうち 5 個が生き残る) | 試験を足した | (a) 作り直した後も 401 なら誤りで返る (アプリのトークンが断られて短いトークンを作れないときも、作り直さない)・(b) 同時の 401 で作るのは 1 本 (`ChatBackend` で 6 本のアップロード・`renew` を 10 本)・(c) 空の `endUser` は送られて `invalid_end_user`・(d) `forget` はほかの利用者を残す。下の変異の表 |
| 5 (読むツールが `approval: 'none'` でもカードになる場合) | SDK の README の「Your tools」に 1 項 (`needs_card` は `reads && confirm_reads` でもカード。AI-Router の接続は既定で `confirm_reads`) | — |
| 6 (tarball に `dist/` が入らない。chat-ui の束も) | SDK と chat-ui の `files` と `prepack`。`pack-packages.sh` が詰めた後に `exports` の行を tarball と突き合わせる。注釈と SDK の README の取り方の文を事実に | SDK の `package.test.ts`・chat-ui の `exports.test.ts` (`exports` の行が `files` に入る・`prepack` が組む)・`pack-packages.sh` の検査 |
| 7 (文書) | chat-ui の README の段落 (例にファイルの道は無い・前の G1 の行との間の空行)・SDK の README の例の文・`sessionTokens.ts` の取り消しの注釈 (後に確定したものは残る)・README の「取り消しは作り直しを止めない」・直下の `README.md` の 58 行 | — |
| 好み | `Retry-After` を整数の秒 (0〜86,400) だけに。`chat.test.ts` の使っていない変数を消した | `client.test.ts` の `Retry-After` (`''`・`0x10`・`1e3`・`1.5`・`-1`・`+5`・日付・`86401` を読まない、`0` と `86400` は読む) |

## 残したこと・ほかの段に送るもの

- **残したもの (V1・G7 の行に親が書く):**
  - 孤立したサロゲートを含む利用者の名前は、`encodeURIComponent` が `URIError` を投げる (SDK は送る前に落ちる。サーバーの名前の決まりでは名前になりうるか、を V1 で決める)。
  - `ChatServerError.message` はサーバーの `message` をそのまま使う (今のサーバーはコードと同じ。`describeServerError` はコードから文を作る)。
  - 名前の前後の空白: サーバーは trim してから比べ、SDK は名前をそのまま送る (`' alice'` と `'alice'` はサーバーでは同じ利用者、SDK の `SessionTokens` の覚えでは別)。
  - `416 range_not_satisfiable` の `Content-Range: bytes */<長さ>` は `ChatServerError` に残らない (誤りの答えの見出しを読まない)。
  - `CHAT_NARROWING` は `connections` を狭めない (アプリの接続を全部持つ)。外部 API の接続を持つアプリのトークンでは、利用者の画面もそれを使える。
  - `chatStatus` は `router`・`connections`・`services`・`short` を読まない (AiStatus に場所が無い。G1 の「できること」は capabilities を直に読む)。束の行の `members` は空 (チャットの capabilities は束の行を言わない)。
- **次の段へ:**
  - G7: Python の SDK への写し (この段で足した口: `ChatClient` の取り消し 2 つと `capabilities({ endUser })`・`SessionTokens.revoke`/`revokeOne`/`renew`/`forget` と同時の作り直しを 1 本に・401 で 1 回作り直す・`CHAT_ERROR_STATUS` と `temporary`・`Retry-After` の読み方・`fileResponse`/`proxyFile` (強制する見出し)・`callableRows`/`defaultModelOf`/`chatStatus`・`ChatBackend.capabilities`/`fileContent`)。「サーバーのソースとコードを突き合わせる」試験も同じ形で置ける。仕様の文書。
  - `FakeChatServer` を `@sskrc/chat-sdk/testing` としてアプリに出すか (今は `files` から外していて、tarball に入らない)。
  - D1: `errors.test.ts` は `chat/apps/backend-rs/server/src` と `harness/src/host_tools.rs` を相対の道で読む。B1 がコードを `base` などへ動かしたら、読む範囲を広げる。
  - V2: 直下の `README.md` の 80 行以降と `docs/ai-router.md` の 29・1164・1229 行と「組み込み: ほかのアプリに置く」の節 (1164〜1261 行。`AiRouterClient`・`air_`・`AI_ROUTER_BIN`) は、SDK がチャットサーバーを向いたので AI-Router の文書から外れる。チャットの文書に移す。
  - I2: `ai-chat-dev` で例を動かすときは、AI-Router の接続の `confirm_reads` の既定 (確認する) のままだと `list_notes` もカードになる。例の文書に書くか、設定の見本を置く。

## 気づいたこと (範囲外)

- chat-ui の「できること」の「添付」の文 (「画像・PDF・Office・文字を送れる」) は決まった 1 文で、文字の添付しか受けない例のアプリでは言い過ぎになる (G1 の範囲。アプリが `words` で替えられる形か、transport の受ける種類から組み立てる形)。

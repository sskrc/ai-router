# サーバー用の SDK と最小の例、1 ファイルのチャットの束 (段 D1、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/done/ai-router-2026-11-01.md) の D1 (設計は §7 のサーバー用の SDK)。
前の段は R6 の [ai-router-turn-api-2026-11-01.md](ai-router-turn-api-2026-11-01.md)、F6d の [chat-ui-custom-element-2026-11-01.md](chat-ui-custom-element-2026-11-01.md)、F6h の [ai-types-turn-events-2026-11-01.md](ai-types-turn-events-2026-11-01.md)。
手本にした呼び手は C3 の [chat-on-ai-router-2026-11-01.md](chat-on-ai-router-2026-11-01.md) (RAG-System の `ai_chat/router_turn.rs`・`router_screen.rs`・`router_cards.rs`)。
使い方は [docs/ai-router.md](../../ai-router.md) の「組み込み: ほかのアプリに置く」と、各パッケージの README。

**状態: 済み (実機を除く)。** `apps/backend-rs` の Rust は 1 行も変えていない (SDK が使う API に足りないものは無かった)。

## 何を変えたか

| 何 | どこ |
| --- | --- |
| **SDK** `@rag-system/ai-router-sdk` (TypeScript・Node 18 以上・外の依存なし。型は `@rag-system/ai-types` から読み、写さない) | `apps/ai-router-sdk-ts/` |
| 1 ファイルのチャットの束 (`pnpm build:bundle`。React・ui-kit・型・`<ai-chat>` の登録入り。`@rag-system/chat-ui/bundle` と `bundle.css` で配る) | `apps/chat-ui/` の `src/bundle.ts`・`vite.bundle.config.ts`・`package.json` の `exports`・`build:bundle` |
| 最小の例のアプリ `@rag-system/example-minimal-chat` | `apps/example-minimal-chat/` |
| 例を本物の `ai_router` につないで headless Chrome で通す確かめ (`pnpm check:example`) | `apps/example-minimal-chat/check/` |
| workspace に 2 つの新しいパッケージが増えた追随: lockfile の importer (手で足した)・dev のユニットの `ReadWritePaths=`・CI の新しい job | `pnpm-lock.yaml`・`setup/container/95-units.sh`・`.github/workflows/ci.yml` |
| 組み込みの手順 | `docs/ai-router.md` の「組み込み: ほかのアプリに置く」・`apps/ai-router-sdk-ts/README.md`・`apps/chat-ui/README.md` の「バンドラの無いページ」 |

### SDK の部品 (`apps/ai-router-sdk-ts/src/`)

| 部品 | 役目 |
| --- | --- |
| `client.ts` `AiRouterClient` | R6 の API を 1 つずつの関数に (`startTurn`・`followTurn`・`decide`・`answerHostCall`・`stopTurn`・`createSessionToken`・`uploadFile` ほか・`capabilities`・`models`)。流れは `TurnStreamEvent` (`@rag-system/ai-types/turn`) の async iterable。`withToken` で別 (短い) トークンのクライアント |
| `errors.ts` `AiRouterError` | AI-Router の `code`・`status`・`Retry-After`・`unreachable`・`temporary`・`invalidToken` を保つ。呼び手が取り消した呼び出しは、これにせず `AbortError` のまま |
| `sse.ts` | 流れの読み (`id:`・`event:`・`data:` を、行が途中で切れても・CRLF でも・多バイト文字が割れても) |
| `sessionTokens.ts` `SessionTokens` | 利用者ごとの短いトークンを、期限の前まで使い回し、同時の要求は 1 つにする |
| `hostTools.ts` `defineHostTool`・`HostTools` | アプリのツールの登録。`preview` (カード・`operationRef`)・`execute`・`validate`。`HostToolFailure` はモデルが読む失敗。同じ呼び出しが 2 度届いても 1 度だけ走る |
| `screen.ts` `ScreenLedger` | AI-Router の出来事を画面の出来事に直す (RAG-System の `router_screen.rs` の `Ledger` と同じ規則を TypeScript に) |
| `store.ts`・`conversations.ts` | 会話の保存の口 `ConversationStore` (`list`・`load`・`save`・`remove`) と、メモリ版・JSON のファイル版。`Conversations` は画面が会話の保存先に尋ねること (一覧・ページ・名前・ピン・編集で切る・検索・思考の中身) と、書き込みの会話ごとの順番 |
| `liveTurn.ts` `LiveTurn` | 走っているターンの画面の出来事を、終わるまで取っておく。遅れて来た読み手は最初から読め、読み手が離れてもターンは続く。`response()` が SSE の `Response` |
| `chat.ts` `ChatBackend` | ターンの全部: 利用者の短いトークンで始め、出来事を画面の形に直して中継し、`host_tool_call` にアプリのツールで答え、カードの決定 (`decision`) で続きを始め、止め、切れた流れを取り直し、会話に書く |
| `status.ts` `chatStatus` | 画面の最初の問い (使えるモデル・できること) を `capabilities` から作る |
| `mcp.ts` (`@rag-system/ai-router-sdk/mcp`) | 手元の MCP サーバー (stdio) をアプリのツールとして中継する |
| `testing/fakeRouter.ts` | 試験用の偽の AI-Router (R6 の道・`X-Turn-Id`・誤りの `code` を話す小さな HTTP サーバー)。ビルドに入れない |

## 決めたこと

- **MCP は公式の `@modelcontextprotocol/sdk` を使わず、stdio の客側を自前で書いた。** 調べたこと:
  - 公式の最新は 1.32.2 (2026-10-23、9 日前) で、2 週間以上前の最新は 1.32.1 (2026-10-05)。展開すると 4.5 MB。
  - 隔離した場所で `pnpm install --lockfile-only --config.minimumReleaseAge=20160` を解くと、**92 パッケージ**になる (express 5.3.0・hono 4.13.13・jose 6.2.12・ajv 8.20.0・zod 4.6.7・body-parser・send・serve-static ほか)。客側の stdio が使うのは、その 1 つも要らない (サーバー側と認証の依存)。
  - 既存の lockfile に「公式の版だけ足す」ことはできない: pnpm は lockfile 全体を解き直し、既存の版を動かす (eslint 9.39.4→9.39.5・vite・vitest・`@babel/parser` ほか 750 行が動き、`minimumReleaseAge` を付けると 2 日前の `@babel/parser` で止まる。試したのは隔離した写しで、本物の lockfile は触っていない)。手で 92 パッケージ分の解決を足せば足せるが、供給網に載せる量が、使う 4 つのメッセージ (`initialize`・`notifications/initialized`・`tools/list`・`tools/call`) に見合わない。
  - 書いたのは `src/mcp.ts` の約 300 行 (コメントを含む) (改行区切りの JSON-RPC・サーバーの要求 `ping`・`roots/list` への答え・ページ送り・時間切れと取り消し・子の環境を `PATH` など最小に絞る)。RAG-System 側のハーネスが公式の Rust の SDK (`rust-mcp-sdk`) を使っているのとは違う選び方だが、あちらはサーバー側の機能も使う。
  - **この選びは `mcp.ts` の 1 ファイルに閉じている。** 公式の SDK に替えるなら、`McpStdioClient` の 3 つの関数 (`connect`・`tools`・`callTool`) を替えるだけで、`mcpHostTools` と試験は変わらない。
  - 公式の MCP サーバーとの相互運用は**確かめていない** (下の「残したこと」)。
  - 新しい外の依存は 1 つも足していない。lockfile に足したのは、2 つの新しいパッケージの importer の行だけ (既存の版を指す: `eslint`・`vitest`・`typescript` ほかは chat-ui と同じ解決)。
- **確認のカードの流れ (2 回目の直しで変えた。下の「カードを押した直後」を見る)。** 1 回目は、クリックでは何も実行せず、決定 (`decisions`) の続きのターンで AI-Router が頼む `execute` で実行していた。そのため、カードは押した直後に「実行済み」と描かれ、ツールの本当の結果 (失敗を含む) は続きのターンまで画面に届かなかった。
- **アプリのトークンの置き場。** 例は環境変数 `AI_ROUTER_TOKEN` から読み、ブラウザに出す物 (ページの 6 ファイルと API の答え) に無いことを確かめで見る。ブラウザが AI-Router に直接つなぐ形には `SessionTokens.get(利用者)` の短いトークンだけを渡す (例の `GET /api/short-token`)。ターンは、サーバーが利用者の短いトークンで頼む (ファイルとカードが利用者のもの。短いトークンが作れないときだけ、アプリのトークンで `end_user` を名乗る)。
- **例を `apps/ai-router-sdk-ts/examples/` に入れず、`apps/example-minimal-chat/` にした。** `pnpm-workspace.yaml` が `apps/*` なので、`apps/` 直下の別のパッケージにしないと workspace に入らない。SDK が頼むのは `@rag-system/ai-types` だけで、例が頼む `@rag-system/chat-ui` を SDK に持ち込まない。
- **例のサーバーは TypeScript のまま Node で動かす (Node 22.18 以上。型を外して実行する)。** 例の中の相対 import は `.ts`、パラメータ・プロパティは使わない (型を外すだけでは書き換えられない)。SDK は Node 18 から動くよう `dist/` (`tsc`) の JS を配り、型は `src/` を指す (`exports` の `types`)。
- **1 ファイルの束の入り口は `src/bundle.ts`** (`<ai-chat>` の登録・`defineAiChatElement`・`ChatTransportError`・`unsupportedTransport`・`noSpeech`)。ページのスクリプトは `@rag-system/chat-ui/...` を解く手段が無いので、要る物は束から export する。ダイアログの `import()` は `inlineDynamicImports` で 1 ファイルに折り込む。CSS の数式の字体は元から `data:` の URL (ページの `font-src` に `data:` が要る)。`dist/` は `pnpm build` と同じ場所 (`emptyOutDir: false`)。`exports.test.ts` は、`dist/` を指す 2 つの行を「ビルドが書くもの」として例外にし、`bundle.ts` を入り口に数える。
- **`ChatBackend` の画面の出来事は、`router_screen.rs` と同じ規則。** `content`→`draft_token`/`token`・`tool_end`→`tool_result`/`tool_error` (カードは結果に載る)・`error`→`token` の 1 行・`session`・`metadata`・`done`。`files` の出来事は、既定では何もしない (`onFiles` で受ける。ツールが作ったファイルをアプリが取り込む所は、アプリごとに違う)。
- **走っているターンの出来事を、終わるまで `LiveTurn` に取っておく。** 画面が離れても (リロード・切断) ターンは最後まで動き、会話に書かれる。戻ってきた画面は `follow` で最初から読み直せる。

## 確かめたこと

- SDK (`apps/ai-router-sdk-ts`): `tsc` 0 件・ESLint 0 件・`vitest` 66 件 (6 ファイル。62 件に、カードの `execute` の 4 件を足した)・`tsc -p tsconfig.build.json` で `dist/` ができ、`dist/` の JS は型の import を含まない。偽の AI-Router (`testing/fakeRouter.ts`) に対して:
  - 流れの読み (チャンクの境目・CRLF・多バイト・コメント)・クライアント (bearer・誤りの `code`/`status`/`Retry-After`・届かない・取り消しは `AbortError`・番号つきの出来事と `after` での取り直し・呼び出しの答えと `call_not_waiting`・multipart のアップロード)・短いトークン (使い回す・期限の前に作り直す・同時の要求は 1 つ・失敗は覚えない・短いトークンは作れない)。
  - ターン: 画面の出来事に直して中継・会話に書く・`transcript_append` を次のターンの `messages` に足して送り返す・短いトークンで頼む (アプリのトークンでない)・アプリの指示と利用者の選び (モデル・言語・`full`・`always_allow`・思考・ファイル) が要求に載る・ルーターを呼ぶ前に断れるもの (会話が無い・別の持ち主・走っている・空・カードが無い)・ルーターが断った (`model_not_found`) は答えとして返して行を書かない・ルーターの最初のモデル。
  - アプリのツール: 確認の要らない呼び出しが走って POST で答える・失敗はモデルが読む・**カードで止まり、決定で続き、ツールは 1 回だけ、カードが固定した印 (`operation_ref`) で実行**・拒否は何も実行しない・ルーターが決定を取らなかったカードは残る・質問 (`ask_user`) も同じ道・同じ呼び出しが 2 度届いても 1 回。
  - 切れた・止めた: 止める (ルーターに伝わり、出た分は残って `stopped`)・流れが切れたら最後の番号の次から取り直して出来事が欠けも重なりもしない・取り直せないときは「接続が切れた」と言って行を `error` に・遅れて来た読み手が最初から読める (読み手が離れてもターンは続く)・動かなくなった行を `stopped` にする・会話を保存できなくても落ちずに答えとして返す・止めてもルーターが終わらせないときは見切る。
  - 会話の保存: 一覧・名前・ピン・ページ・検索・編集で切る・削除・持ち主ごと・ターンの書き込みと名前の変更が互いを失わない・メモリ版と JSON のファイル版が同じ試験を通る (再起動をまたぐ・名前を割れる id は見つからず書けない・別の持ち主のファイルは渡さない)。
  - MCP: Python の stdio のサーバー (ログ行を標準出力に混ぜ、サーバーの方から `roots/list` を尋ね、2 ページのツール・失敗・画像・遅い呼び出し) に、握手・全ページの一覧・呼び出し・環境の絞り込み・時間切れ・起動できない・すぐ終わる、アプリのツール名 (`[A-Za-z0-9_-]{1,64}`)・読むだけと宣言したものは確認なし・失敗と画像と `structuredContent`。
- 例 (`apps/example-minimal-chat`): `tsc` 0 件・ESLint 0 件。**`pnpm check:example` が 13 件通る** (最初の 11 件に、カードを押した直後の「実行中」・失敗する保存・押し直しの 2 件を足した。「カードを押した直後」を見る)。本物の `ai_router` (dev の release のバイナリの写し) を、**使い捨ての `router.db`・別のポートで起こし**、行は台本の OpenAI 互換の偽のモデル 1 つ (`check/fakeLlm.mjs`)、トークンはその DB にだけ CLI (`token create`) で作り、例のサーバーをつなぎ、headless Chrome (F6d の `apps/frontend-web/e2e/lib.mjs`) で動かす。**dev の共有の AI-Router には触っていない**。通すこと:
  - ページは 1 本のスクリプトと 1 本のスタイルシートで、インラインのスクリプト・スタイルが無い。
  - 送ると答えが流れて届く (途中の状態が 3 つ以上見える)。
  - アプリのツールのうち読むだけのもの (`list_notes`) は、確認なしで走り、モデルが答えを読む。
  - 書くツール (`save_note`) は、カード (「Save the note "Shopping" with 3 lines」と本文) で止まり、押すまで何も書かない。押すと 1 回だけ書き (ディスクの上の `notes/<利用者>.json` を直に見る)、ターンが続きから答える。
  - 拒否は何も書かず、モデルに「拒否された」と伝わる (モデルへの要求を見る)。
  - 再読み込みで会話が戻り、答え済みのカードは待ちに戻らない。
  - モデルに見せたのはアプリが定義した 2 つのツールだけで、ルーターの組み込みのツールは出していない。
  - ページ・API のどの答えにもアプリのトークンが無い。短いトークンは `airs_` で、アプリのものでなく、ルーターでは利用者の持ち物として使え、別のトークンは作れない (403)。別のオリジンからの変更の要求は断られる (403)。
  - 別の利用者は、会話を一覧にも読みにも (404)・ターンの実行にも使えない。
  - ブラウザのコンソールにエラーが無く、ページの外への要求が無く、ページの方針がインラインのスタイルを実際に断っている。
  - **確かめが働くことの確認**: 例のツールから `approval`・`preview`・`operationRef` の検査を外す (書き込みが確認なしで走る) と、確かめが 3 件落ちる (カードが出ない・押せない・拒否の場面)。戻して 11 件通る (11 件だった時に測った)。
- チャットの束: `pnpm build:bundle` で `dist/ai-chat.bundle.js` (2.59 MB、gzip 651 kB)・`dist/ai-chat.bundle.css` (1.56 MB、gzip 965 kB。数式の字体が `data:` で入っている)。`chat-ui` の `tsc`・ESLint 0 件・`vitest` 301 件が通る。F6d の `pnpm check:example` (素の HTML・8 件) は変わらず通る。
- 追随: 作業ツリーの全体の `pnpm install --frozen-lockfile` (dev のユニットのやり方・Vite の利用者・コンテナ) が通る (「Lockfile is up to date」)。`pnpm audit --prod --audit-level high` は HEAD の lockfile と作業ツリーで同じ (15 件・6 low / 1 moderate / 6 high (1 ignored) / 2 critical、どれも frontend-web の経路で、前からのもの。増えていない)。`cargo test -p rag-core --lib setup_script` 32 件が通る (`the_tree_is_one_pnpm_workspace_that_the_dev_unit_can_install` が、新しい 2 つのパッケージを importer と `ReadWritePaths=` で見る)。`apps/frontend-web` は変えていない: `tsc` 0 件・`vitest` の全件 (220 ファイル・1,813 件。`chat-ui` の `src/` を歩く番人も含む) が通る。

## 残したこと

- **実機 (人が画面を操作すること)** は未。
- **dev の共有の AI-Router につないでの確かめ**は未 (管理者トークンを作る操作は、自動の権限の確認で断られたので、迂回しなかった)。代わりに、同じバイナリを使い捨ての DB で動かした。実際のモデル (Ollama の `gemma4:e4b` ほか) では動かしていない。台本のモデルは、ルーターがモデルに渡す形 (`ユーザー依頼:`・カードの結果を tool の結果として渡し「Please continue.」で続ける) に合わせてある。
- **公式の MCP サーバーとの相互運用は未**: 公式のサーバー (`npx @modelcontextprotocol/server-everything`) を動かして確かめようとしたが、npm から取った外のコードの実行を自動の権限の確認が断ったので、迂回しなかった。自前の客側は、仕様どおりの Python のサーバーで試験している。公式のサーバーで確かめる (手で 1 回、`McpStdioClient.connect` でつなぎ、`tools()` と 1 つの `callTool`) のは、利用者に任せる。
- **Node 18 では動かしていない** (このホストは 22)。SDK が使うのは Node 18 にある API (`fetch`・`FormData`・`Blob`・`ReadableStream`・`node:crypto` の `randomUUID`・`structuredClone`) だけにしたが、実行は 22 だけ。
- SDK の `ChatBackend` がしていないこと:
  - ブラウザから来る添付 (画像・録音・書類) の扱い。ファイルは、アプリが `AiRouterClient.uploadFile` で預けて、ファイルの id を `files` に入れる (例は文字の添付だけを受ける)。
  - ツールが作ったファイル (`files` の出来事) の取り込み: `onFiles` で受けるだけで、既定は何もしない。画面に出すには、アプリが保存して、行の `presented_files` / `generated` に入れる。
  - 長い会話の `messages` を切る: すべてを送る。AI-Router の上限 (`too_many_messages`) を超える長さの会話は、アプリが `turn` の `messages` の長さで決める。
  - 画面の読み上げ・音声入力・写真・「全部を許可」の確認 (`fullAccessEnabled`)。例の画面は `fullAccessEnabled: false`。
- 例の cookie の利用者は、ログインの代わりの目印で、実際のアプリは自分のログインの利用者を渡す。
- dev の `rag-frontend-dev` のユニットは、新しい 2 つのパッケージの `node_modules` を、次のセットアップ (`apply-config --dev`) で `prepare_dev_frontend` が渡す (`apps/*/package.json` を数える)。この作業では、コンテナで手で `mkdir`・`chown` して入れた。インストーラ全体は流していない。

## 範囲外で気づいたこと

- `chat-ui` の起動直後に「Untitled conversation」の空の会話が 1 つできる (再読み込みのたびに、書き込みの無い会話が増えるように見える)。画面の振る舞いで、この段は直さない。
- `apps/frontend-web/e2e/lib.mjs` の `waitFor` は、時間切れでも投げず `false` を返す。F6d の `apps/chat-ui/examples/check.mjs` は返り値を見ない所があり、待つ条件が満たされなくても、後ろの検査で初めて落ちる。例の確かめは `must()` で包んで投げさせた。F6d の確かめには手を入れていない。

## 決めてほしいこと

1. (決めてもらった) **MCP を自前の客側にした** (上)。公式の SDK に替えるなら、92 パッケージ分の解決を lockfile に足す手 (隔離した写しで解いて、足す分だけ移す) が要る。
2. (決めてもらった) カードを押した直後の表示。直した。下の「カードを押した直後」を見る。
3. (決めてもらった: そのままでよい) **CI の新しい job (`ai-router-sdk`) は `cargo build -p ai-router` (debug) を含む。** rust-cache を使うが、初回は数分かかる。重ければ、例の確かめだけを夜間にする。

## カードを押した直後 (D1 の続き、2026-11-01)

押した直後に「実行済み」と描いて、ツールの本当の結果が続きのターンまで届かないのは、組み込む側の利用者が最初に見る所で誤解を生むので、SDK の側で直した。R6 の設計 (決定のターンで `execute` が呼び手に来る) と `apps/backend-rs`・`apps/chat-ui` のコードは変えていない。

- **画面の仕組みは元から足りていた。** `useOperationApprovals` は、`transport.executeOperation(operation)` が答えるまでカードを `executing` (「Executing...」) と描き、答えが来たら結果を載せて済みにし、投げたら `error` と描く。1 回目は、例の `executeOperation` が何もせず `{}` をすぐ返していたので、押した直後に済みになっていた。
- **`ChatBackend.execute(owner, operationId, settings)`**: カードを承認する決定のターンを始め (`run` に `claim`)、AI-Router が「カードが実行された」と言った時 (`operation_done`。言わずに終わったら、ツールの答え) に、ツールの結果 (`Execution`: `executed` と `content`・`summary`・`sources`・`data`、または `failed` と理由) を返す。ターンは続けて答え、会話に書く。実行できたカードは、そのとき保存先の会話と、ターンが書き戻す行の写しの両方で、答え済みにする (後者を忘れると、ターンの終わりの書き込みがカードを待ちに戻す)。実行できなかったカードは残し、もう一度答えられる (AI-Router も戻す)。
- **画面の次の要求 (同じカードの `decision`) は、その続きのターンになる**: `run` が、`execute` が始めたターンを見つけて返す。出来事は最初から読める。1 回だけ取れ、ターンが済んでいても 60 秒は取れる。`outcome` が `error` (押したのに失敗した) でも同じターンに付く (モデルは AI-Router から失敗を聞いている)。
- 続きのターンの `input` は、決定の本文に利用者の言葉が無いと、空のメッセージになった (AI-Router は `input` を利用者の言葉として読む)。決定のターンは「続けてください」(`Please continue.`・`ja` なら `続けてください。`) を送る。画面は元から同じ文を送っていた。
- 例: `POST /api/operations/{id}/execute` (画面の最後の選択 — モデル・言語・「常に許可」— を載せる)。結果は `200 {operation_result, context}`、失敗は `409 operation_failed` と理由。`save_note` の失敗は、サーバーのパスを出さない文 (「The note could not be saved.」。原因はサーバーのログ) にした。確かめのために、保存を遅らせる設定 (`EXAMPLE_SAVE_DELAY_MS`) を足した。
- 試験: SDK に 4 件 (`execute` はツールの結果をターンが答える前に返し、画面の要求が同じターンを取り、実行は 1 回・決定は 1 回・「続けてください」を送る / ターンが済んでからの要求も取れる / 失敗は失敗として返りカードが残って再度答えられる / 無いカード・別の利用者・ルーターが断ったものは断る)。`pnpm check:example` は 13 件に: 押した直後のカードが「Executing...」で、ボタンが無く、ディスクに何も無い (保存を 1.5 秒遅らせる)・済んでから「Executing...」が消える・**失敗する保存** (メモの置き場を、ファイルに置き換える) は「The note could not be saved.」と言い、保存されない・再読み込みでその失敗したカードだけが待ちに戻り (AI-Router の設計どおり)、押し直すと今度は保存される。

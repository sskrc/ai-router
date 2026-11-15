# chat-ui の文から RAG-System の道具と概念を外し、「できること」を capabilities から組み立てる (段 G1、2026-11-08)

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §7 の G1 と §9 の G1 (C6・G9 の注記が入っている)。元の調査は [rag-system-remnants-2026-11-07.md](../research/open/rag-system-remnants-2026-11-07.md) の §1 (チャットの側の名残)。先に済んだ段は [chat-product-split-c6-2026-11-08.md](chat-product-split-c6-2026-11-08.md) (`GET /v1/capabilities` の答えの形)・[chat-product-split-g9-2026-11-08.md](chat-product-split-g9-2026-11-08.md) (`ChatHost` の任意の口)・[chat-product-split-c3-2026-11-08.md](chat-product-split-c3-2026-11-08.md)・[chat-product-split-c4-2026-11-08.md](chat-product-split-c4-2026-11-08.md)。

変えたのは `chat/apps/chat-ui` だけ (文・文を使う部品・「できること」の画面・試験・例・README の `ChatHost` の表)。サーバー (Rust)・型の生成物・SDK・最小の例は変えていない (読むだけ)。

## 洗い出した語と、どう直したか

`rg -n -i 'RAG|フォルダ|ストレージ|folder|storage|…' src README.md` (試験を除く) で全部洗った。

### 画面の文 (`locales/{ja,en}.json`)

| 画面 | 前の文 | 直し方 |
| --- | --- | --- |
| 「できること」の RAG 検索 | 「RAG検索」「インデックス済みの文書、画像OCR、写真メタデータから…」 | **消した**。固定の節は全部やめ、capabilities から組み立てる (下) |
| 「できること」のファイル操作 | 「ファイル名やパスの検索、本文の grep、行範囲の読み取り、差分付きの部分編集…」 | 同上 (RAG-System の道具は `ChatHost.tools` の `descriptions` でアプリが言う) |
| 「できること」の動画取得 | 「…ストレージへ保存」 | 同上。`yt_dlp_*` の道具ごとの汎用の文に |
| 「できること」の画像生成・音楽生成 | 「…フォルダに保存するか、チャット欄に出せます」 | 同上。道具の文から保存先の語を外した (`generate_image`: 「言葉で説明した画像を作ります。」) |
| 添付の保存のボタン | `chat.attachments.saveToFolder`「「{{name}}」をフォルダに保存」 | キーを `save` に、文を「「{{name}}」を保存」に。アプリが `ChatHost.words` で言い換える |
| 保存先の選びの題 | `saveTitle`「「{{name}}」の保存先のフォルダ」 | 「「{{name}}」の保存先」。同上 |
| ファイルのカードの外部ボタン | `chat.presentedFiles.openInExplorer`「エクスプローラーで開く」 | キーを `openInApp` に、文を「アプリで開く」に。`showInApp` を持つアプリが `ChatHost.words` で言い換える |
| (使われていない) 出典の一覧 | `chat.sources.*` (「エクスプローラーで開く」ほか 4 つ) | キーごと消した (どこも読んでいなかった) |
| 承認の文 | `chat.operations.deleteWarning`「フォルダの場合は中身もすべて削除されます」 | キーごと消した (どこも読んでいなかった) |
| 入力欄の権限のヒント | `permission.askHint`「ファイルの編集・移動・削除・取得・変換は実行前に確認します…」・`fullHint` | 「確認が要る操作は、実行前に確認します…」「確認が要る操作を、確認なしで実行します…」 |
| 指示の画面のヒント | `instructions.hint`「ファイルの書き込みなどの確認待ちは…」 | 「操作の確認待ちは、この指示では省けません。」 |
| 道具の呼び出しの詳細 | `toolTrace.storage`「ストレージに保存」 | 「アプリに保存」 |

en も同じ形に直した。ja と en のキーの集合は同じ (試験 `have the same keys in both languages`)。`@sskrc/ui-kit` の辞書のキーは変えていない (試験 `repeat nothing the kit says`)。

### 本番のコードの注釈と名前

| 場所 | 直し方 |
| --- | --- |
| `chatTransport.ts` の注釈 (`RagSystemChat`・`ragChatTransport.ts`) | アプリの名前を外した |
| `chatTheme.skin.css` の注釈 (`RagSystemChat here`) | 外した |
| `ChatModelMenu.module.css`・`MiniAudioPlayer.{tsx,module.css}`・`MessageAttachments.tsx`・`chatAttachments.ts`・`ChatSessionList.tsx` の注釈 (explorer・storage) | 一般の言い方に |
| `chatMessages.ts`・`PresentedFiles.tsx`・`chatTypes.ts`・`askUser.ts`・`operationFollowUp.ts`・`useOperationApprovals.ts`・`ToolTraceView.tsx`・`AIChat.tsx`・`AttachmentActions.module.css`・`chatHost.ts` の注釈 (`present_files`・folder tree・transfer widget・`save_chat_files`) | アプリの口 (`ChatHost.jobs`・`PlacePicker`) の言い方に |
| `MiniAudioPlayer.tsx` の DOM のイベントの名前 `rag-mini-audio-started` | `chat-mini-audio-started` |
| `ChatHost` の注釈の例 (`edit_file_replace`・「フォルダに保存」) | 架空のアプリの例 (`delete_note`・「ノートに保存」) |

**直さず G3 に残したもの** (コードの値・プロトコルの欄の名前で、文ではない): `FileKind` の `'folder'`・`ask_user` の `pick: 'folder'`・`save_to_storage` (チャットサーバーの仕事の欄)・`selected_file_uuid` と `<ai-chat>` の `selected-file-uuid`・`ToolTraceItem.source_uuid`・`ChatJobOutput.uuid`・`chatMessages.ts` の `source.uuid`・`lucide-react` の `FolderInput`・`Folder`・`FolderOpen` (アイコンの名前)・`chat.question.pickFolder` のキー名 (文は「場所を選ぶ」)・`README.md` の `RAG-System` を例にした 5 か所 (11・131・138・178・188 行。SDK に関する節は P2 の子が書くので触っていない)。試験の材料の語 (`read_file`・`search_files` など) は G3 の番人の範囲。

## 「できること」の組み立て

`chat.capabilities.sections.*` の固定の節 11 を全部やめた。**パネルを開いたとき**に `ChatTransport.fetchCapabilities` を呼び、その答えと `ChatHost.tools` から作る。

| ファイル | 役目 |
| --- | --- |
| `capabilityGuide.ts` (新) | 純関数 `capabilityGuide({ capabilities, tools, language, t })` → `GuideSection[]` |
| `CapabilityGuide.tsx`・`.module.css` (新) | パネル。開いたとき (マウントのとき) に読み、答えが来るまでは「確認しています…」、読めなければ汎用の文 |
| `ChatHeader.tsx` | 固定の `GUIDE` の表と `guide` の prop を消し、開いたら `<CapabilityGuide />` を置く |
| `useChatAgentSettings.ts`・`AIChat.tsx` | `AiStatus.tools` を読むのをやめた (`agent.tools`・`guide={{…}}` を消した) |

節の並びは、いま使えないもの → 使えるモデル → サーバーの組み込みツール (答えの `names` の順) → アプリのツール (`ChatHost.tools` の順) → 添付ファイル。

| 節 | 材料 | 決め |
| --- | --- | --- |
| 組み込みツール | `tools.names` | 名前は `chat.tools.<name>` (今あるもの)・説明は新しい `chat.capabilities.tools.<name>` (ja・en の 21 道具、チャットサーバーの `chatTools` の表と同じ名前)。**表に無い名前 (MCP のサーバーのツール) は名前だけ**。**`tool_search` は出さない** (C6 の注記)。`names` に無い道具は出ない (`providers`・`off`・機械の切り替え・サービスの死活は C6 が `names` に畳んでいる) |
| アプリのツール | `ChatHost.tools` | 表示名は `labels` (無ければ名前)・説明は新しい任意の `descriptions` (言語ごと。無ければ名前だけ) |
| 使えるモデル | `rows` | 運用者の `label` に、画像を読める・考えてから答える (`thinking` が `toggle`・`always`)・道具は使えない (`tools: false`)・外部の API (`external`) を括弧で。`state: down` の行は「応答がありません」を付ける。**同じ `name` が 2 つの接続にあるときは、先の接続の行だけ** (ターンの `model` は先の行を呼ぶ。C6 の注記) |
| いま使えないもの | `router.state`・`connections[].state`・`services[].state` | `down`・`unknown`・`refused` だけを、警告の色のアイコンで「AI の処理を行うサーバー」「接続「名前」」「画像生成」などと並べる (`up` と `unavailable` (この機械に無い) は言わない)。`router` がある答えでは、種類 `ai_router` の接続は重ねて言わない |
| 添付ファイル | 固定 | チャットの機能で、サーバーの答えを待たない |
| 読めないとき | — | 「このチャットで使える機能は、接続しているアプリによって変わります。」+ アプリのツール + 添付。ネットワークの失敗・`fetchCapabilities` が拒む・呼び出し自体が無い transport (例外はパネルが受ける) のどれでも同じ |

読まないもの: `cardKinds` (カードの `kind` で、人が読む名前を持たない。できることではなく、確認の描き方) ・`short.expires_at` (短いトークンの作り直しは画面でなくアプリの仕事で、「できること」には要らない)・`checked_at` (ミリ秒、画面に出さない)・`task` の「モデルしだい」(`names` にあれば出し、説明に「モデルが 2 つ以上使えるときだけ」と書いた)。

## 足した口の型

```ts
// chatTransport.ts: ChatTransport に 1 つ。unsupportedTransport は断る。
fetchCapabilities(options?: { timeoutMs?: number }): Promise<Capabilities>;   // Capabilities は @sskrc/chat-types/capabilities

// chatHost.ts
export type ChatHostTool = Omit<ChatToolInfo, 'provider'> & {
    labels?: Readonly<Partial<Record<'ja' | 'en', string>>>;
    descriptions?: Readonly<Partial<Record<'ja' | 'en', string>>>;   // 新しい: 「できること」の説明
};
export interface ChatHostWords { save?: string; saveTitle?: string; showInApp?: string }   // {{name}} がファイル名
ChatHost.words?: Readonly<Partial<Record<'ja' | 'en', ChatHostWords>>>
```

`words` の読み方は `hostWords.ts` の `hostWord(host, language, key, name)` の 1 か所 (`AttachmentActions`・`PresentedFiles` が読む)。その言語に文が無ければ、チャットの一般の文 (`chat.attachments.save`・`saveTitle`・`chat.presentedFiles.openInApp`)。`{{name}}` は置き換えの文字列でなく関数で埋める (名前に `$&` があっても崩れない)。言語の選び (`ja` で始まれば ja、他は en) も `wordsLanguage` の 1 か所にして `traceTimeline.ts` の `toolLabel` もそれを読む。

`fetchCapabilities` を持たない transport (最小の例の `chatTransport.js` は `unsupportedTransport` から始めるので断る) は、パネルが汎用の文にする。`useChatAgentSettings` の `fetchStatus` (モデルのメニュー・音声) はそのまま (下の「残ること」)。

## RAG-System の画面 (S3) に渡す文言の写し

S3 は `ChatHost` に次を渡し、`transport` に `fetchCapabilities` (チャットサーバーの `/v1/capabilities` への道) を足す。前の固定の文はこの 3 つに分けて持つ。

```ts
words: {
  ja: { save: '「{{name}}」をフォルダに保存', saveTitle: '「{{name}}」の保存先のフォルダ', showInApp: 'エクスプローラーで開く' },
  en: { save: 'Save "{{name}}" to a folder', saveTitle: 'Folder to save "{{name}}" in', showInApp: 'Open in Explorer' },
},
// tools の各項目に descriptions を足す。前の固定の節の文:
//   RAG 検索 (search_rag など)  ja: 「RAG検索」の説明「インデックス済みの文書、画像OCR、写真メタデータから関連情報を探して回答できます。」
//                               en: 「Find answers from indexed documents, image OCR, and photo metadata.」
//   ファイル操作 (read_file・edit_file など)
//     ja: 「ファイル名やパスの検索、本文の grep、行範囲の読み取り、差分付きの部分編集・行編集・作成・移動・削除ができます。確認して実行するか、フルアクセスで確認なしに実行するかを入力欄で選べます。」
//     en: 「Search by name or path, grep file bodies, read line ranges, and make partial edits, line edits, creations, moves and deletions with a diff preview. Choose in the composer whether each operation is confirmed or runs under full access.」
```

(`labels` は S3 がもう持っている。) 権限のヒント (`permission.askHint`・`fullHint`)・指示のヒント・`deleteWarning` の RAG-System 版の文 (「ファイルの編集・移動・削除・取得・変換は…」) は、どのアプリにも当てはまる文にした。RAG-System の言い方に戻したいなら、`ChatHostWords` に口を足す (今は足さない: 要る画面が無い)。

## 試験

| | 前 | 後 |
| --- | --- | --- |
| chat-ui vitest | 347 | 370 (+23: ファイル 48 → 50) |

足したもの:

- `capabilityGuide.test.ts` (13): `names` の道具が出る・出ない道具は出ない・`tool_search` を出さない・MCP のツールは名前だけ・アプリのツール (言語・説明の有無)・down/unknown/refused と `unavailable`/`up` の違い・`ai_router` の接続を `router` がある答えでは重ねない・行の括弧 (画像・考える・道具なし・外部)・down の行・**同じ `name` が 2 つの接続にあると先の行だけ**・行が無ければ節が無い・読めないとき (汎用の文 ja・en)・並び。ja と en の本物の辞書で読む (抜けたキーは生のキーとして見える)。
- `CapabilityGuide.test.tsx` (5): 開いたときに 1 回読む・答えが来るまで「確認しています」・読みに失敗したら汎用の文とアプリのツール・`fetchCapabilities` の無い transport でも汎用の文・閉じた後に来た答えを描かない。
- `locales.test.ts` (2): `CHAT_TOOLS` の `tool_search` 以外の全部の道具に、ja・en の「できること」の文がある (キーを名前から作るので、`t()` の検査では見えない)・本番の辞書 (ja・en) に RAG-System の語 (`RAG`・フォルダ・ストレージ・エクスプローラ・インデックス・写真メタデータ ほか) が出ない (**G3 の番人の前段**。本体ではない)。
- `chatHostPieces.test.tsx` (3): `words` が保存のボタン・選びの題・外部ボタンの名前になる (ファイル名つき)・渡さなかった言語・渡さなかった項目でチャットの一般の文が出る・名前に `$&` があっても崩れない。
- `examples/check.mjs` に 1 つ (`check:example` は 9 → 10 件): ページが渡した道具・サーバーの答え・down を、Chrome で英語と日本語の両方で開いて確かめ、RAG-System の語が無いことも見る。古い 2 つの検査 (`Save "…" to a folder`・`Open in Explorer` が出ない) は新しい文に合わせた。

## 確かめたこと

- `corepack pnpm exec tsc -p tsconfig.json --noEmit`・`eslint .`: 0 件。
- `vitest run --configLoader runner`: 370 件通る。
- `corepack pnpm run build`・`build:bundle`: 通る。
- `corepack pnpm run check:example g1`: 10 件通る。**画面を見た** (`examples/out/g1/capabilities.png`・`capabilities-ja.png`、gitignore): 「いま使えないもの」(警告のアイコン・画像生成)・「使えるモデル」(画像を読める・道具は使えない・応答がありません)・ウェブ検索・作業リスト・質問・文字起こし・ページの道具「メモを保存」・添付ファイルが 2 列で並び、`tool_search` は出ず、崩れも RAG-System の語も無い。日本語も同じ。
- `chat-types` の `tsc`: 通る。SDK (`chat-sdk-ts`)・最小の例 (`example-minimal-chat`) の `tsc` は P2 の途中 (`@rag-system/ai-router-sdk` の名前・`Capabilities` の形の変更) で落ちる。落ちる箇所は `client.test.ts`・`server.ts` の SDK の型で、この段の変更 (chat-ui) とは無関係。
- `python3 -P scripts/check-doc-links.py` (54 ファイル、壊れたリンク 0)・`check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests` (24 件): 通る。

## 残ること・ほかの段へ

- **G3** (番人の本体): 上の「直さず G3 に残したもの」。chat-ui の番人は、本番のコードと文が、アプリの名前・道具の名前・`/api/fs`・「フォルダ」を言わないことを見る。コードの値 (`'folder'`・`save_to_storage`・`*_uuid` の欄) を許す範囲の決めが要る。ハーネスの番人の語に小文字の `rag-system` と `RAG_` を足す。辞書の語の検査 (`locales.test.ts`) は G3 の番人が引き継げる。
- **P2 (SDK・最小の例)**: 最小の例の transport (`example-minimal-chat/public/chatTransport.js`) は `fetchCapabilities` を持たない。持たせるなら、例のサーバーから SDK の capabilities を返す道を足す (今は「できること」が汎用の文になる)。SDK の `chatStatus` (`status.ts`) が書く `AiStatus` の `tools`・`photo` は chat-ui が読まなくなった (`tools`) か最初から読まない (`photo`)。
- **B1 / 型 (Rust)**: `AiStatus` の `photo: FeatureState` と `tools: Array<string>` (chat-types の生成物) は、チャットの画面が読まなくなった。Rust 側 (`host-contract/src/chat_api.rs`) で消せる。モデルのメニュー・音声は今も `/ai/status` (`AiStatus`) を読む。`rows` (C6) を読む形への移しは別の段 (G1 の範囲は文と「できること」まで)。
- **S3**: 上の文言の写し・`fetchCapabilities` の道。
- 気づいた範囲外の不具合: なし。

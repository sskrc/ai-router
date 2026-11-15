# chat-ui の `ChatHost` をどのアプリでも満たせる形にし、楽譜を chat-ui が描く (段 G9、2026-11-08)

★ の段。読むだけの子のレビュー (変異 13 個がどれも落ちる・CSP の Chrome で悪意のある楽譜を試して、スクリプト・`on*`・外への要求が 0・abcjs の integrity を tarball の sha512 で確かめた・vitest 337 を 3 回) の指摘を直してからコミットした (下の「レビューで直したこと」)。親の判断で承認: 口の分け方 (`PresentedFiles` を口にせず `FileThumbnail` を口に)・楽譜の再生をやめた・`setAttribute` の付け替え (値は abcjs の中の決まった文字列・try/finally・同期だけ)・動画の静止画から開く道を消した。

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §1 (「アプリ固有のツール」の「足りないもの」)・§7 の G9・§9 の G9・§10 の G9 の確かめ方。元の調査は [rag-system-remnants-2026-11-07.md](../research/open/rag-system-remnants-2026-11-07.md) の §1。先に済んだ段は [chat-product-split-p-2026-11-08.md](chat-product-split-p-2026-11-08.md) (チャットの型・G2 の `ChatJob`・G4 の作り物のアプリの道)・[chat-product-split-c2b-2026-11-08.md](chat-product-split-c2b-2026-11-08.md) (`ChatHostTool` の `provider`)・[chat-product-split-c4-2026-11-08.md](chat-product-split-c4-2026-11-08.md) (G11: アプリのツールが渡すファイルを `generated` として `attachmentUrl(id)` で描く)・[chat-product-split-c5-2026-11-08.md](chat-product-split-c5-2026-11-08.md) (SDK の短いトークンの形)。RAG-System の画面の側 (`apps/frontend-web/src/components/RagSystemChat/`・`FileExplorer/Viewers/Specialized/AbcScoreViewer.tsx`) は読んだだけで、変えていない。

変えたのは `chat/apps/chat-ui` と、例 2 つ (`chat-ui/examples/plain-html`・`chat/apps/example-minimal-chat`) と、`chat/pnpm-lock.yaml` (abcjs の 3 か所) だけ。サーバー (Rust)・型の生成物・SDK は変えていない。レビューの指摘で、chat-ui の会話の一覧の最初の読み込み (`useChatSessions`) も直した (下)。

## `ChatHost` の新しい形

値の 4 つ (`user`・`fullAccessEnabled`・`cardKinds`・`tools`) は今どおり要る (`standaloneChatHost` が既定を持つ。`<ai-chat>` はアプリが渡さなかった分をそこから埋める)。アプリの部品 7 つは**どれも任意** (`?`) で、渡さなければ chat-ui はその部品が要る操作を出さない。

| 口 | 型 | 渡さなければ | 渡すと |
| --- | --- | --- | --- |
| `jobs` | `ChatHostJobs` (`list`・`track`・`look`。形は今のまま) | 道具の結果の仕事の行 (`trace.jobs`) を描かない。仕事をどこにも渡さず、問い合わせない。仕事しか見せるもののない呼び出しの線は、ほかの静かな線と同じく畳まれる (`isPlainLine`・`foldRuns` の `drawn.jobs`) | 仕事の行と進み、終わった仕事の出力 (アプリのファイル) |
| `FilePreview` | `ComponentType<{ file: AppFile; onClose; onPrev?; onNext?; hasPrev; hasNext }>` | 答えが指したアプリのファイルは名前・種類・大きさ (と置き場所) だけの行。ボタンでなく、押しても何も開かない | 行 (とタイル) がボタンになり、アプリのビューアで開く。前後へ送るのはフォルダ以外 |
| `FileThumbnail` (新) | `ComponentType<{ file: AppFile; size: number }>` | 種類のアイコン。画像と動画も行 | アプリの縮小画像。画像と動画は 96 px のタイル、ほかは 28 px |
| `ThumbnailSync` (`PresentedThumbnailSync` を改名) | `ComponentType<{ ids: ReadonlySet<string> }>` | 何もしない (縮小画像は最初に描いたまま) | スレッドのアプリのファイルの id (フォルダを除く) を渡して置く。どれが縮小画像を持つかはアプリが決める |
| `showInApp` (`openInExplorer` を改名) | `(file: AppFile) => void` | ボタンを出さない | 各ファイルに「一覧で開く」ボタン (行は右端、タイルは角)。行をそのまま返す |
| `PlacePicker` (`PathPicker` を改名) | `ComponentType<{ …; pick: 'folder' \| 'file'; onPick: (picked: { place: string }) => void }>` | 会話のファイルを「アプリへ保存」するボタンを出さない。場所を尋ねる質問 (`ask_user` の `pick`) は選ぶボタンを出さず、文字の欄で答える | 保存のボタン (`transport.saveAttachment(id, place)`) と、質問の「場所を選ぶ」「ファイルを選ぶ」。選んだ `place` は質問の答えの `path` (線の上の名前は今のまま) になる |
| `BackLayer` | `ComponentType<ChatBackLayerProps>` (今のまま) | 重ねたもの (アプリのビューア・楽譜) をそのまま描く。閉じるのは自分のボタンと Escape | アプリの「戻る」で閉じる層に入れる |

消した口: `ScoreViewer` (chat-ui のものになった、下)・`PresentedFiles` (chat-ui が描く、下)。

ほかに `chatHost.ts` で RAG-System の形をしていたもの:

- `ChatHostUser` は `{ uid: number; is_admin: boolean }` から `{ id: string; isAdmin: boolean }`。`uid` は RAG-System の POSIX の uid の形で、Discord の利用者 (snowflake) のような数に収まらない id を持てなかった。選択の保存の鍵 (`aiChat.<名前>.<id>`) は文字列のまま。RAG-System が `String(uid)` を渡せば、鍵は前と同じ文字になる。
- `ChatHostTool` は C2b のまま (`provider` 無し)。変えていない。

### 方針から変えたこと: `PresentedFiles` を口から外し、`FileThumbnail` を口にした

方針 (§1 と task) は `PresentedFiles` を任意の口にして、渡さないアプリには chat-ui の見え方を出す、と読めた。そうすると、答えが指したファイルの描き方が 2 つ (アプリのものと chat-ui のもの) になり、アプリの描き方は、ほかの口 (ビューア・一覧で開く) があるかどうかで出す操作を自分で決め直すことになる。並べ方 (`presentedFileLayout`: 1 回の呼び出しの注記を 1 度・同じ置き場所を 1 度・画像と動画をタイルに) は前から chat-ui にあり、アプリの部品が持っていたのは縮小画像 (RAG-System の `Thumbnail`) と CSS だけだった。そこで、描くのは chat-ui の `PresentedFiles.tsx` 1 つにし (RAG-System の `PresentedFiles.tsx`・`.module.css` を写して `--chat-*` の色に直した)、アプリの部品は 1 つずつ 1 つのことを足す形にした: ビューア → 開くボタン、縮小画像 → 絵とタイル、一覧 → 一覧で開くボタン。方針の §7 の G9 の言い方 (プレビュー・場所の選択・一覧で開く・サムネイル・ジョブ) とも合う。

## ファイルの指し方

`chatTypes.ts`:

```ts
export type FileKind = 'folder' | 'image' | 'audio' | 'video' | 'text' | 'document';
export interface FileRef { id: string; name: string; kind?: FileKind; mime?: string; size?: number }
export interface AppFile extends FileRef { place?: string; note?: string; readonly [field: string]: unknown }
```

- **会話のファイル** (道具が作ったもの・G11 でアプリのツールが渡したもの、`generated`・`figures`) は、チャットサーバーの id を持ち、`transport.attachmentUrl(id)` で読む。型は `RunCodeFigure extends FileRef` (`mime`・`size` は要る)。C4 の道と同じで、変えていない。
- **アプリのファイル** (`presented_files` と、ダウンロードの `uploaded`) は、アプリの id を持つ `AppFile`。`appFileOf` が行を読む: `id` (空白を除いて空でない文字列) が無い行は捨てる。`name` が無ければ id。`kind` は上の 6 つのどれかのときだけ、`size` は 0 以上の有限の数のときだけ、`mime`・`place`・`note` は空でない文字列のときだけ。**行のほかの欄はそのまま残し**、アプリの部品 (`FilePreview`・`FileThumbnail`・`showInApp`) にその行を返す。アプリは自分の欄 (RAG-System なら `uuid`・`content_version`) を行に足しておけば、chat-ui を通っても戻ってくる。chat-ui はそれを読まない。
- 同じファイルは `id` で 1 つにまとめる (`mergeAppFiles`。前は `path` か `uuid`)。
- `kind` が無い行は、名前の拡張子で画像・動画だけを見分ける (`appFileKind`。タイルとアイコンのため)。
- 置き場所 `place` は、アプリが言う置き場所の名前 (フォルダのパス・チャンネルなど)。全部の行が同じ `place` なら見出しに 1 度、違えば各行の大きさの後に出す。前は `path` を `/` で切ってフォルダを作っていた (`presentedFileFolder`。消した)。
- 仕事の出力 (`ChatJobOutput.uuid`。生成物の型なので名前はそのまま) は、`ChatAttachment.appFileId` (前は `fileUuid`) を持つアプリのファイルとして `transport.fileUrl(id)` で読む。
- `ChatTransport` から `fileRecord(uuid)` と `ChatFileRecord` を消した。chat-ui がビューアを開く前にアプリの記録を取ってきてビューアに返していたが、ビューアはアプリの部品なので、行 (`AppFile`) から自分で引く。`fileUrl(uuid)` は `fileUrl(id)`、`saveAttachment(id, parentPath): { path }` は `saveAttachment(id, place): { place }` (保存した場所はアプリの言い方。文 `chat.attachments.saved` の差し込みも `{{place}}`)。
- 動画の静止画 (`video_frames` の `figures`) の `source_uuid` を押すと、その動画を置き場のビューアで時刻から開く道 (`onOpenVideoAt`・`ChatFilePreviewProps.videoStartMs`・文 `chat.frames.openAt`) を消した。チャットサーバーの `video_frames` は会話のファイル (`chat:<id>`) から静止画を作り、`generated` に入れる。`figures` の `source_uuid`・`seconds` を書く道 (`FramesPayload`) は、チャットのクレートのどこにも無い。置き場のファイルの uuid でビューアを開く道を、アプリの id の形に直して残すと、誰も書かない欄を読むことになる。静止画は今どおり拡大して見られる。

## 楽譜 (`ScoreViewer`) を chat-ui に入れた

RAG-System の `ScoreViewer` は、エクスプローラの `AbcScoreViewer` を包んだもので、楽譜を RAG-System のサーバー (`POST music/score/render`、YuE2 の方言の読み手 `rag-core` の `music_score`) に送って MusicXML にし、OpenSheetMusicDisplay と DAW のプレーヤーで描いていた。どれも RAG-System のサーバーと部品に頼るので、写せるのは形だけだった。chat-ui では、楽譜をページの中で描く:

- **描き手は abcjs 6.7.2** (MIT、2026-10-16 の版で 2 週間より前。`chat-ui/package.json` に版を固定、`pnpm-lock.yaml` の integrity `sha512-cHCyf8j0…5g==` は npm の tarball と同じことを確かめた)。依存は無い。YuE2 の方言は ABC の部分集合 (固定の頭・2 声部・和音記号・`Z4`) で、abcjs がそのまま読む。
- **CSP**: abcjs の `src/` に `eval`・`new Function`・文字列の `setTimeout` は無い (全部を grep した)。外の URL は音源 (`synth/create-synth.js` の soundfont の 3 つ) だけで、chat-ui は音源を使わない (再生は無い、下の「親が決めること」)。ただし abcjs は描く間に (1) `setAttribute('style', …)` を 4 か所 (文字の大きさを測る箱を `<body>` に置く・和音記号の小さい臨時記号ほか) と、(2) 楽譜ごとに `<style>` を 1 つ (音符を引きずる間の規則) を作る。`style-src 'self'` のページ (`<ai-chat>` が要らないと約束しているもの) はどちらも断り、コンソールに誤りが出た (`check:example` で見つけた)。そこで `scoreDrawing.ts` で、(1) 描く間 (同期) だけ `Element.prototype.setAttribute` の `style` を CSSOM (`style.setProperty`) に替えて、終わったら必ず戻す (CSSOM はページの方針に縛られない。`<ai-chat>` の色も同じ道で付けている)、(2) ページの外の箱に描いてから `<style>` を外し、それからページに入れる。描くのが途中で止まって `<body>` に残った測る箱は取り除く。パッケージの依存に手を入れる (pnpm の patch) 形は採らなかった: chat-ui はソースのまま配られ、アプリの pnpm が abcjs を入れ直すので、patch は付いてこない。
- **読み込み**: `ChatScoreDialog` が `React.lazy` で `ScoreViewer` を読む。`pnpm build` では abcjs は楽譜を開いたときに読む塊に入る (`ScoreViewer-*.js`)。1 ファイルの束 (`build:bundle`、`inlineDynamicImports`) には入る (束は 3,332 kB)。塊を読めない (リリースの後にページが古い塊の名前を持っている) か、描く間に投げたときは、誤りの境界 (`ScoreBoundary`) がダイアログの中に「楽譜を読み込めませんでした」を出し、チャットは残る。
- **取得**: `ChatScoreDialog` が transport の `readUrl` で、会話のファイルは `attachmentUrl(id)`、仕事の出力は `fileUrl(id)` から読む (前と同じ)。前は置き場の楽譜をアプリのビューアで開いていたが、どちらも chat-ui が描く。大きさの分かる会話のファイルは、1 MiB (`MAX_SCORE_BYTES`) を超えれば取りに行かない。仕事の出力は大きさを持たずに来るので、`readUrl` が全部を読んでから 1 MiB を超えていれば断る (`readUrl` は全体を返す取り決めで、途中で打ち切れない。打ち切るには transport に上限を渡す取り決めが要る。後の段の候補)。
- **上限と、読むのは 1 回** (`scoreLimits.ts`): abcjs は、音楽の行の中の空白の並びと、入れ子の `(` を、長さの 2 乗の時間で読む (レビューの実測: 空白 62,000 文字で 12 秒・`(` 30,000 個で 8.7 秒・63,000 文字近くの普通の楽譜で 2.2〜3.5 秒)。そこで描く前に、楽譜を読まずに大きさと形だけを見る (`scoreTextOf`): 行の中の空白の並びを 1 つに畳み (読み方は変わらない。文字のタブには元の文字を出す)、畳んだものが 16,000 文字 (`MAX_SCORE_CHARS`) を超えるもの・`(` が 1,000 個 (`MAX_SCORE_OPENINGS`。YuE2 の方言には無い) を超えるもの・空白だけのものは描かない。描くものは `renderAbc` の 1 回だけ読み、曲が無い (`tunes[0].lines` が空) ことはその結果で決める (前は `parseOnly` で前もってもう 1 度読んでいた)。描かないものは文字で出して理由を言う。UTF-8 でないものは読めないと言う。
- **時間** (CSP の Chrome で測った。`scoreTextOf` から描いた楽譜をページに置いて配置するまで、3 回): YuE2 の公式の例 (約 400 文字) 4〜43 ms・4,000 文字の楽譜 72〜99 ms・**16,000 文字の楽譜 (上限) 235〜267 ms** (DOM 約 21,000 個)・**空白 16,000 文字は描かずに 0 ms**・行の中に空白 16,000 文字・62,000 文字のある楽譜は畳んで 1〜3 ms・`(` 1,000 個 (上限) 18〜21 ms・63,000 文字の楽譜と `(` 30,000 個は描かずに 0 ms。コンソールの誤り 0。
- **見え方**: 「楽譜」と「ABC 記法」の 2 つ (`aria-pressed`)。楽譜はダイアログの幅に合わせて縮み (`responsive: 'resize'`)、文字の色で描く (テーマに従う)。描いたものは文字を見ている間も残し、戻っても描き直さない。RAG-System の要約の行 (小節・調・拍子・テンポ・区切り・和音) と誤りの一覧は、サーバーの方言の読み手のものなので入れていない。

## 例

- **`chat-ui/examples/plain-html`** (サーバー無し、`style-src 'self'` の CSP): `host` は今どおり `{ fullAccessEnabled: false }` だけ (部品は 1 つも渡さない)。台本 (`scriptedTransport.js`) に「files」の答えを足した: 楽譜を作った呼び出し (`generated` の `song.abc`)・アプリのツールが始めた仕事 (`jobs`)・アプリのファイル 2 つ (`presented_files`、アプリの id `note-17`・`photo-3`、置き場所 `Notes`)。`check.mjs` に 1 件足した: ファイルは名前・種類・大きさと置き場所で出て、ファイルを開くボタン・保存のボタン・一覧で開くボタン・仕事の行が無い。楽譜のボタンで開くダイアログに abcjs の音符が 20 を超えて描かれ、`<body>` に svg が残らず、閉じられる。続く既存の「何も断られず、ページの外に出ていない」が、その間のコンソールも見る。
- **`chat/apps/example-minimal-chat`**: 画面 (`public/main.js`) は今どおり部品を渡さない (注を足した)。`list_notes` が結果の `data.presented_files` にメモを `{ id: メモの id, name: 題, kind: 'text', size: 本文のバイト数, place: 'Notes' }` で載せる (RAG-System でないアプリのファイルの見本)。`check/check.mjs` に 1 件足した: 保存したメモ (ディスクの上のもの) がどれも「名前 Text · 大きさ」で出て、見出しが `Presented files (<数>)`、開くボタン・保存・一覧で開くが無い。あわせて、再読み込みの後に会話を一覧から選ぶ確かめ (`a reload draws the conversation back`) を、ページの新しい会話の行が一覧に入ってから押すようにした (下の「会話の一覧の最初の読み込み」)。

## 会話の一覧の最初の読み込み (`useChatSessions`)

チャットは開くと一覧を受け、空の会話が無ければ新しい会話をサーバーに頼み (`POST /api/sessions`)、その答えで開く会話を決める。一覧はその前に画面に出る。前は、その間に利用者が一覧から会話を選んでも、答えが来ると新しい会話に替えた。その間にメッセージを送ると、送る道 (`useChatThread` の、会話が開いていないときの `startNew`) は「作っている途中」で `null` を受けて、メッセージを送らずに「読み込めない」と言った。最小の例の確かめが、chat-ui の束が大きくなったこの段で時々落ち (6 回のうち 3 回)、レビューが例のサーバーの `POST /api/sessions` に 800 ms の遅れを入れると、再読み込みの後の選択と、最初の「a message goes out」が落ちた。

直したこと: 作っている途中の会話は 1 つの約束 (`creatingRef`) にし、2 つ目の求め (ダブルクリック・開く途中に送ったメッセージ) はそれを受け取る (前の「途中なら `null`」をやめた。空の会話が 2 つ残らないのは同じ)。利用者の選択 (一覧から選ぶ・新しい会話・会話の無いときのメッセージ) を数え (`choiceRef`)、作った会話は、作る間に新しい選択が無かったときだけ開く。最初の読み込みは、一覧が来るまでに利用者が選んでいれば、空の会話を使い回すことも新しく作ることもしない。例の確かめは、ページの新しい会話の行が一覧に入る (行の数が再読み込みの前より 1 つ多い) のを待ってから押す。

## 試験

| 対象 | 前 | 後 |
| --- | --- | --- |
| chat-ui (vitest) | 317 | 347 |

- 足したもの: `chatHostPieces.test.tsx` 8 件 (`AIChat` を丸ごと、1 つの会話 (利用者の添付・楽譜と画像を作った呼び出し・アプリのツールの仕事・アプリのファイル 3 つ) で描く。(a) 口を 1 つも渡さない host: 会話と入力欄が出て、保存・一覧で開く・ファイルを開くボタン・仕事の行が 0。アプリのファイルは名前・種類・置き場所で出る。会話のファイルの画像は `attachmentUrl(id)`。楽譜は層無しで開いて描かれ、閉じられる。(b) 口を 1 つずつ: ビューア (行が返る・フォルダは開かない・次はフォルダを飛ばす・閉じる)、縮小画像と同期 (画像はタイル 96・ほかは 28・同期の id はフォルダを除く `7`・`8`)、一覧で開く (3 つのボタン・行が返る)、場所の選択 (保存のボタン 3 つ・選んだ場所で `saveAttachment('a-csv', 'notes:inbox')`)、仕事 (行が出る)、戻る層 (楽譜が層に入る)。それぞれ、ほかの口の操作が出ないことも見る)。`scoreViewer.test.tsx` 9 件 (YuE2 の公式の例の楽譜を描き、`<style>` を残さない・文字の見え方と戻り・上限を超えるものを描かずに 1 秒より短く返る・1 MiB を超えるもの・UTF-8 でないもの・曲の無い文字・`setAttribute` の付け替えと戻し・途中で止まったときの `<body>` の片付け・ダイアログが transport から読んで描く・取れなければ「読み込めない」・大きさが上限を超えるものは取りに行かない)。
- `traceTimeline.test.ts` に 1 件 (仕事を始めた呼び出しの線は、仕事を描くときだけ畳まない)。
- レビューの後に足したもの: `scoreViewFailure.test.tsx` 2 件 (`AIChat` を丸ごと描き、`vi.doMock` で `ScoreViewer` の塊を読めない・描く間に投げる、のどちらでも、楽譜を押すとダイアログに「読み込めない」が出て、入力欄と会話が残る)。`useChatSessions.test.tsx` 5 件 (遅い作成の間に何もしなければ新しい会話・一覧から選べばそれが残る・メッセージを送ればその会話になり作るのは 1 つ・新しい会話を始めてから選べば選んだもの・空の会話は使い回して作らない)。`scoreViewer.test.tsx` を 9 件から 12 件に (1 回だけ読む (`renderAbc` 1 回・`parseOnly` 0 回)・16,000 文字ちょうどは描き 16,001 文字は読まずに文字で出す (上限は試験に数で書いた)・行の中の空白 20 万文字は畳んで 1 秒より短く描き、空白だけのものは読まない・`(` が 1,000 個は描き 1,001 個は読まない)。
- 直したもの: `chatMessages.test.ts` (行の読み方・id でのまとめ・種類・フォルダを飛ばす・並べ方の `tiles` と `place`)、`presentedThumbnails.test.ts` (id)、`chatStreamEvents.test.ts` (id の無い行は捨てる)、`questionCard.test.tsx` (アプリの選び手があれば選んだ場所が答えの `path` に・無ければ文字で答える)、`messageAttachments.test.tsx` (選び手の無いアプリには保存のボタンが無い)、`chatAttachments.test.ts` (仕事の出力は `appFileId`)、`chatPreferences.test.ts`・`useChatAgentSettings.test.tsx` (利用者の id は文字列)、ツールの線の試験 3 つ (`onOpenVideoAt` を外した)。古い形 (`inos`・`path`/`uuid`) を読む互換は書いていない。
- 変異 (確かめて戻した): `ToolTraceView` の仕事の行で `jobs` の有無を見ない・`PresentedFiles` でビューアの有無を見ない、の 2 つで `chatHostPieces.test.tsx` の 6 件が落ちる。レビューの後: 誤りの境界を外す (`ScoreBoundary` がいつも子を描く) と `scoreViewFailure.test.tsx` の 2 件、上限を 64,000 に戻すと `scoreViewer.test.tsx` の 1 件、最初の読み込みが作った会話をいつも開くと `useChatSessions.test.tsx` の 2 件が落ちる。

## 確かめたこと

重いコマンドは、どれも `flock /tmp/claude-heavy.lock systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0` で包み、流す前に available が 15 GB を超えることを見た。

- `cd chat && corepack pnpm install --filter @sskrc/chat-ui` (abcjs を足した。lock の差は abcjs の 3 か所だけ)。
- chat-ui: ESLint (0)・`tsc` (0)・vitest 347 件 (失敗 0)・`vite build`・`build:bundle`・`check:example` (9 件すべて通過。足した 1 件と、続く「何も断られない」を含む。画面は `examples/out/g9/files.png`・`score.png` で見た: 行は名前・種類・大きさ、見出しに置き場所、楽譜は暗いテーマで白く描かれる)。
- `cd chat && corepack pnpm install --frozen-lockfile` (通過)、chat-types の `tsc`、SDK の ESLint・`tsc`、最小の例の ESLint・`tsc` (どれも 0)。
- 最小の例の `check:example`: **作業ツリーのままでは通らない** (C5 の記録のとおり、SDK の既定の狭め方 (チャットの形) を、例がつなぐ AI-Router の短いトークンが `400 invalid_session_token_request` で断る。P2 で直る)。そこで、scratchpad に HEAD (`f092b4c`) の `chat/` を `git archive` で写し、この段の変更 (chat-ui・例・lock の abcjs の 3 か所) を重ね、写しの中だけで例のサーバーの短いトークンを `narrow: 'inherit'` にして、AI-Router の debug の実行ファイル (`AI_ROUTER_BIN`) で流した: 16 件のうち 15 件が 5 回とも通り、落ちるのは `inherit` にしたので狭め方を見る 1 件 (`nothing the browser is given holds the app's token…`) だけ。足した確かめ (メモ 2 つが名前・種類・大きさで出て、押すものが無い) も通る (画面を見た)。レビューの後、写しの例のサーバーの `POST /api/sessions` に 800 ms の遅れを入れて (写しだけ。作業ツリーの例のサーバーは変えていない) 3 回流し、3 回とも同じ 15 件が通った (再読み込みの後の選択と「a message goes out」を含む)。このホストの Node は型を読み飛ばせないので、scratchpad に `typescript` の `transpileModule` の `--import` loader を置いて流し、終わってから写しと loader を消した。
- `python3 -P scripts/check-doc-links.py` (切れたリンク 0)・`python3 -P scripts/check-code-doc-refs.py` (通過。`git ls-files` を読むので、まだ追跡していない新しいファイルが名指す文書 (`chat-product-split-2026-11-07.md`・`yue2-music-backends-2026-10-29.md`・`ai-chat-presented-files-layout-2026-09-28.md`・`ai-router-2026-11-01.md`) は在ることを手で確かめた)・`python3 -m unittest discover -s scripts/tests` (24 件)。

## RAG-System の画面 (S3) で直すこと

- `useRagChatHost.ts`: `PathPicker` → `PlacePicker` (`onPick({ place })`。RAG-System の `PathPickerModal` は `{ path }` を返すので包む)、`openInExplorer` → `showInApp`、`PresentedThumbnailSync` → `ThumbnailSync` (`ids`)、`ScoreViewer` と `PresentedFiles` を渡さない、`FileThumbnail` を渡す (RAG-System の `Thumbnail` に `presentedFileToInode` で包む)、`user` は `{ id: String(uid), isAdmin }` (選択の保存の鍵は前と同じ文字)。
- `presented_files` と `uploaded` の行 (RAG-System の `fs_helpers.rs` の `build_presented_file`・`chat_files.rs`・ダウンロード): `{ id, name, kind, size, place, note }` に、RAG-System 自身の欄 (`uuid`・`content_version`) を足して書く。`id` は `String(ino)` (縮小画像の同期が `attributes_changed` の `ino` で引ける)。`kind` は `folder` か、拡張子からの `image`・`video`・`audio`・`text`・`document`。`place` は親のフォルダのパス (前に chat-ui が `path` から切っていたもの)。`ino` が無い行 (パスが解けない) は id が無いので出ない。保存した会話の古い形の行は読まない (移行は書かない。dev の会話は作り直す)。
- `RagFilePreview`: `file: AppFile` から `file.uuid` で `fileRecord` 相当 (前の `ragChatTransport.fileRecord`) を自分で引いて `FullPreviewOverlay` に渡す。`fileUuid`・`filename`・`videoStartMs` の引数は無くなった。
- `PresentedThumbnailSync.tsx`: `inos: Set<number>` から `ids: Set<string>` (`Number(id)` で引く)。`hasServerThumbnail` の足切りは chat-ui から無くなったので、要るなら RAG-System の側で。
- `RagSystemChat/PresentedFiles.tsx`・`.module.css`・`ScoreViewer.tsx` は消す (chat-ui のもの)。`AbcScoreViewer` はエクスプローラが使い続ける。
- `ragChatTransport`: `fileRecord` を消す。`saveAttachment(id, place)` は `{ place }` を返す (前の `{ path }`)。`fileUrl(id)`。
- 取る tarball に abcjs の依存が増える (`@sskrc/chat-ui` の `dependencies`)。RAG-System の pnpm が abcjs 6.7.2 を入れる。RAG-System の CSP は `style-src` を縛らないので、上の CSSOM の付け替えは要らないが、害も無い。
- `useRagChatHost.ts` の `lookUpJob: ChatHost['jobs']['look']` は、`jobs` が任意になったので型の誤りになる。`ChatHostJobs['look']` に替える。
- `presentedFileInode.ts` (`PresentedFileItem` の `ino`・`filename`・`path`・`is_dir` を読む) は `AppFile` (`id`・`name`・`kind === 'folder'`・`content_version` などの自分の欄) を読む形に、`thumbnailArrival.ts` (`inos: Set<number>`) は `ids` に。
- **RAG-System は、チャットの楽譜で DAW の再生と要約の行 (小節・調・拍子・テンポ・区切り・和音) と誤りの一覧を失う** (chat-ui の楽譜は描くのと文字だけ。エクスプローラの `AbcScoreViewer` はそのまま)。
- RAG-System の中で、チャットに渡すファイルの id が 2 種類になる: 答えが指したファイル (`presented_files`・`uploaded`) は `String(ino)`、仕事の出力 (`ChatJobOutput.uuid`、生成物の型) は `uuid`。`FilePreview` と `fileUrl` はそれぞれの id を受ける。

## ほかの段に送るもの (方針の行にも書いた)

- G1 (文): `chat.presentedFiles.openInExplorer` (「エクスプローラーで開く」) は `showInApp` のボタンの名前で、RAG-System の言葉。`chat.attachments.saveToFolder`・`saveTitle` (「フォルダに保存」) も。方針の G1 のとおりアプリが渡すか、一般の文にする。今回足した文 (`chat.score.*`・`chat.question.pickFolder` 「場所を選ぶ」・`pickFile`) は RAG-System の語を使っていない。質問の選ぶボタンの文は、前は chat-ui に無いキー (`pathPicker.chooseFolder`、RAG-System の辞書の語) を読んでいた (`t()` の第 1 引数が三項式で、`locales.test.ts` の読み取りから漏れていた)。
- G3 (番人): `FileKind` の `'folder'` と `ask_user` の `pick: 'folder'` はコードの値で、文ではない。番人が「フォルダ」を見るなら、文と値を分けて読む。chat-ui のコメントには `RagSystemChat` の名前が残る (`chatTransport.ts` の冒頭ほか)。名前の `selected_file_uuid` (`<ai-chat>` の `selected-file-uuid`)・`ToolTraceItem.source_uuid`・`ChatJobOutput.uuid` は RAG-System の言い方。
- G6 (見た目の取り決め): 新しい `PresentedFiles.module.css`・`ScoreViewer.module.css` が読む CSS 変数 (`--chat-surface-hover`・`--chat-surface-color`・`--chat-border-color`・`--chat-on-media-plate`・`--chat-on-media-text`・`--chat-accent-primary`・`--chat-accent-soft`・`--chat-accent-border`・`--chat-warning`・`--chat-warning-soft`・`--chat-code-bg`・`--chat-text-*`、どれも前から `chatTheme.skin.css` にあるもの) も取り決めの一覧に入れる。
- S3: 上の「RAG-System の画面 (S3) で直すこと」の全部。
- C7 (ハーネス): `merge_unique_items` (`harness/src/prompt.rs`) が `presented_files` を `source_key`・`path`・`uuid` でまとめ、`id` を見ない (下の「気づいたこと」)。鍵に `id` を足す。
- D1 の前の chat-ui の小さな直し (後でよい): `scoreDrawing.ts` の付け替えを、`Element.prototype` でなく abcjs の中の `Svg.prototype` の `createDummySvg`・`text`・`insertStyles` だけに狭める。

## 親が決めたこと

1. `PresentedFiles` を口から外し `FileThumbnail` を口にした (上の「方針から変えたこと」)。承認。
2. 楽譜の再生はしない。RAG-System のビューアは DAW のタブで鳴らせた。abcjs の synth は音源 (soundfont) を外の CDN から取る。入れるなら、音源をパッケージの資産にしてアプリが配る形 (シミュレーションのページと同じ扱い) か、`ChatHost` の口にする。承認。
3. abcjs の描き方の付け替え (`Element.prototype.setAttribute` を描く間だけ替える)。値は abcjs の中の決まった文字列で、try/finally で戻し、同期だけなので許す。狭める直しは後で (上)。
4. 動画の静止画からその時刻で開く道を消した (上の「ファイルの指し方」)。承認。

## レビューで直したこと

| 指摘 | 直したこと | 試験 |
| --- | --- | --- |
| ① 楽譜の遅延読み込みに誤りの境界が無く、塊を読めないとチャットが丸ごと消える | `ChatScoreDialog` の `Suspense` を `ScoreBoundary` で包み、ダイアログに「楽譜を読み込めませんでした」 | `scoreViewFailure.test.tsx` 2 件 |
| ② 64,000 文字の上限が描く時間を縛っていない。1 つの楽譜を 2 回読む | 上限を 16,000 文字に。前もって読む `parseOnly` をやめ、`renderAbc` の結果で曲の有無を決める。読む前に、行の中の空白の並びを畳み、`(` の数と空白だけを見る。Chrome で測り直した (上の「時間」) | `scoreViewer.test.tsx` の 4 件 |
| ③ 最小の例の再読み込みの後の選択の競り合いが閉じていない (挨拶は会話が空なら最初から出る) | `useChatSessions` の本体を直した (上)。確かめは新しい会話の行が一覧に入るのを待つ | `useChatSessions.test.tsx` 5 件。800 ms の遅れを入れた写しで例の確かめ |
| ④ (a) README の「1 MiB を超えるものは読まず」は仕事の出力に当たらない | 事実どおりに書いた (上の「取得」と README)。打ち切りは transport の取り決めが要るので、この段ではしない | |
| ④ (b)〜(d) 古いコメント・S3 の一覧・空白だけの行・`% rag-music:` の語・README の「部品は React」 | 直した。S3 の一覧に 4 つ足した | |
| ⑤ ほかの段への送り | 上の「ほかの段に送るもの」と方針の G1・G3・G6・S3・C7・G9 の行 | |

## 気づいたこと (範囲外)

- ハーネスの `merge_unique_items` (`harness/src/prompt.rs`) は `presented_files` を `source_key`・`path`・`uuid` で 1 つにまとめる。新しい行 (`id` だけ) はまとまらず、同じファイルを 2 回指すと 2 行になる (chat-ui は id でまとめるので画面には 1 つ)。モデルに見せる `presented_files` の一覧と、保存する会話に重なりが残る。`id` を鍵に足すのはハーネスの直し。
- `ChatTurnRequest.selected_file_uuid` と `<ai-chat>` の `selected-file-uuid` (アプリが開いているファイル) は、アプリの id の名前でない。アプリのサーバーとの取り決めなので、この段では変えていない。`ChatJobOutput.uuid`・`ToolTraceItem.source_uuid` は生成物の型の名前。
- `ToolTraceView` の `video_frames` の静止画の描き方 (`figures` で読みの道具のもの) は、チャットサーバーが書かない形 (上) で、描かれることが無い。

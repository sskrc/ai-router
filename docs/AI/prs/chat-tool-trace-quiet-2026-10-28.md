# チャットのツール呼び出しを控えめにした (2026-10-28)

調査: `chat-tool-trace-loudness-2026-10-28.md`。方針: `chat-tool-trace-quiet-2026-10-28.md` (plan)。

## 何が変わったか

答えの上に積まれていた色付きのカードを、小さな文字の 1 行にした。答えの本文がいちばん強く見える。

| | 前 | 後 |
| --- | --- | --- |
| 1 回の呼び出し | 開始 (青) と結果 (緑・赤) の 2 枚のカード | 1 行。アイコン・名前・引数・時間 |
| ツールの名前 | `read_file`・`run_code` | 「ファイルを読む」「コードを実行」(MCP のツールはサーバーの名前) |
| ツールの出力 (`summary`)・ジョブの詳細・保存した数 | カードの中に常に出る | 行を開いたときだけ |
| `run_code` | ソースは「コードを見る」、出力は常に出る | ソースと出力は行を開いたときだけ。図は行の下に出る |
| 図・場面・画像検索・生成したファイル | 緑のカードの中 | 行の下に、色の箱で包まずに |
| 終わったジョブの進み具合 | 緑の 100% の棒と「完了」 | 出さない (アイコンが言う)。走っている間と、後から失敗した高解像度化だけ |
| 確認待ちのカード | 済んでも黄色。緑のカードの中に入る | 待つ間 (確認待ち・実行中) だけ黄色。済み・却下は無彩色、失敗は赤い枠と「実行できませんでした」 |
| 何も出さない呼び出しが続く | 1 回ごとにカード | 3 行以上続き、呼び出しが 2 つ以上あれば「ツールを N 回使いました」の 1 行 |
| 途中の返事 | 枠の箱 | 本文と同じ書き方。回答にしなかった返事は薄く、左に点線 |
| 思考 | 等幅の文字で枠と塗り | 呼び出しと同じ 1 行 (「Thinking」とアイコン)。開くと左の線の下に本文 |
| サブエージェント | 青・緑・赤の枠 | 1 行。子の行と報告は左の線の下 |
| 時間 | `15400 ms` | 1 秒未満は `ms`、それ以上は `15.4 秒` |

## 作り

- `components/AIChat/traceTimeline.ts` (新規): 描画から分けた純粋な関数。
  - `callEntries`: 結果が来た呼び出しの開始を描かず、結果に無い `detail`・`label`・`code` を開始から取る。サブエージェントのカードがある `task` の呼び出しは描かない (保存した会話にはサブエージェントのカードが無いので、そこでは 1 行で出る)
  - `foldRuns`: 何も出さない行 (`isPlainLine`: 思考と、図・ファイル・ジョブ・カードを残さない終わった呼び出し) の続きを 1 つにまとめる。`live` (ターンが流れている間) は末尾の続きをまとめない
  - `runSummary`・`toolNameKey`・`durationText`
- `ToolTraceView.tsx`: `renderTraceItem` を、呼び出しの行 (`renderCall`)・まとめた行 (`renderRun`)・それ以外 (`renderEntry`) に分けた。行は開くものがあるときだけ `button` (`ui-plain-button`、`aria-expanded`)。`ChatMessage` が `live={message.isStreaming}` を渡す
- 状態のアイコン: 走っている間は回転、失敗は赤の ✕、済んだらツールの種類 (`CHAT_TOOLS` の `class`) のアイコン、表に無いツールはプラグ
- 訳語: `chat.tools.<tool>` (34 個、名前は「できること」の節の見出しにそろえた)、`chat.toolTrace.{durationMs,durationSeconds,run,runFailed,listSeparator,output}`、`chat.operations.failed`。番人 `traceTimeline.test.ts` が、`CHAT_TOOLS` の全部に ja と en の名前があることを見る (鍵がツールの名前から作られるので、`translationKeys.test.ts` には見えない)
- 全体の CSS (`index.css`): `.chat-subagent*` を 1 行の形に、`.chat-tool-progress-line` と `.chat-frame-grid` の上の余白を外した。`.chat-panel` (思考のカードの幅 34rem) は思考の 1 行の幅と食い違うので消した (`styleConventions` の「応答の規則を打ち消す」に当たった)
- 使わなくなった訳語 (`chat.runCode.showSource`・`hideSource`・`chat.toolTrace.images`・`chat.progress.imageUpscaleJob`・`completed`) は消した

## 確かめたこと

- `traceTimeline.test.ts` 13 件 (1 行にする・まとめる・まとめない場合・流れている間・名前の番人・時間)
- vitest `src/components/AIChat`・`src/theme`・`src/__tests__`・`src/locales`: この変更による失敗は無い。落ちるのは 2 つで、どちらもこの変更の外
  - `styleConventions` の `PersonDetailView.tsx:221/231` (`.ui-*-action` がすでに `justify-content: center` を言う)。HEAD のままで落ちる
  - `chatAttachments.test.ts` の `requestTextWithAttachments`。別の会話が作業中の未コミットの `chatAttachments.ts` による
- `tsc -p tsconfig.app.json`: この変更のファイルにエラーは無い (上の `chatAttachments.ts` の 2 件だけ)
- e2e: `node e2e/checks.mjs <label> chat` の 19 件がすべて通る。台本は新しい形に合わせた (`コードを見る` → `コードを実行` の行を開く、`以下略` は行を開いてから、`join-running` は行の引数を、`file-draft-card` は「ファイルを書く」を見る)
- 画面: `ch-trace`・`ch-ops`・`ch-media`・`ch-stream-running` を高さ 2,600 px で両テーマ、`ch-trace`・`ch-media` をスマホ幅で撮って見た。`ch-trace` の模擬に `list_files` の呼び出しを 1 つ足し、まとめた行が出るようにした。場面の台本はまとめた行・思考・呼び出しの出力・`run_code` を開く

## 次のセットアップで確かめること

- 実モデルの長いターン (読むだけの呼び出しが 10 回以上) で、まとめた行が 1 行になり、ターンが流れている間は末尾が開いたままであること
- MCP のツールの行がサーバーの名前とプラグのアイコンで出ること

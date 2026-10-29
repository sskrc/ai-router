# チャット: 答えの吹き出しを外し、Thinking を 1 行の窓で流す (2026-10-29)

方針は [chat-answer-unboxed-thinking-ticker-2026-10-29.md](../plan/done/chat-answer-unboxed-thinking-ticker-2026-10-29.md) (plan)。段 B1〜B3 を全部入れた。

## 変えたこと

### 答えの吹き出しを外した (B1)

- 吹き出しは利用者の発言だけにした。`chat-bubble`・`chat-bubble-wrap` を付けるのは利用者の行だけ (`ChatMessage.tsx`)。
- 答えは枠・背景・余白を持たない。列 (`.answerColumn`) はアバターの横の幅いっぱい (`flex: 1 1 0`) で、中身の幅に縮まない。Thinking の行・道具の行・本文はこの幅を共有するので、Thinking の行の長さが変わっても箱の幅は変わらない。
- 答えの 1 行目はアバターの真ん中の高さに来るように、上に `--space-3` (スマホは `--space-2`) を空けた。
- 消したクラス: `.bubbleColumnAssistant`・`.bubbleColumnUser`・`.messageBubbleAssistant`・`.messageBubbleUser` (利用者の背景は `.messageBubble` へ)。

### Thinking の畳んだ行を 1 行の窓にした (B2)

- `ThinkingPanel.tsx` の `ThinkingTicker`。高さ 1 行 (`1lh`) の窓の中に、Thinking の空でない最後の 2 行 (`thinkingText.ts` の `tickerLines`) を折り返して並べる。
- 窓に出すのは書き終えた最新の見た目の行。書いている途中の最後の行は窓の下に隠れ、文字がその行を越えたら窓を 1 行ぶん上へ滑らせる (Web Animations、200ms、`prefers-reduced-motion` なら滑らせない)。最初の 1 行だけは、その前に書き終えた行が無いので、書きながら見せる。
- 書いている途中かどうかは、トレースの最後の項目でターンが流れている (サブエージェントは実行中) ことと、その行の後に改行がまだ来ていないことで決める。道具の呼び出しが続いた Thinking、終わったターン、保存済みのメッセージは、最後の行を出す。
- 行の位置は `Range.getClientRects()` で測る (フォントの混ざる行も、行の高さの決め打ちでずれない)。行は「その論理行が文字列のどこから始まるか」と「論理行の中の何行目か」で見分けるので、窓の 2 行が入れ替わっても同じ行のままなら滑らない。幅が変わったら (`ResizeObserver`) 測り直して、滑らせずに置き直す。
- `latestThinkingLine` は使い道が無くなったので消した。開いたときの表示 (最後の 20 行と「すべて表示」) は変えていない。

## 検証 (B3)

- `tsc -p tsconfig.app.json --noEmit`・変えたファイルの ESLint は 0 件。
- vitest (`src/components/AIChat`・`src/__tests__`・`src/theme`): 389 件中 388 件が通った。落ちた 1 件 (`styleConventions.test.ts` の `PersonDetailView.tsx:221/231`) はこの変更と関係なく、コミット済みのファイルで起きている。`thinkingPanel.test.ts` に `tickerLines` の試験を足した。
- e2e に台本 `thinking-window-shows-finished-row` (`e2e/checks/chat.mjs`) を足した。Thinking を流しながら、窓に見えている行を `caretRangeFromPoint` で読む。確かめたこと:
  - 最初の行は書きながら見える。
  - 長い行の途中では、書き終えた行を出している (最後の行ではない)。
  - 改行で、その行の最後の行へ移る。次の行を書いている間は前の行のまま。
  - 3 行目が来て 1 行目が窓から外れても、窓は書き終えた 2 行目に載ったまま。
  - 幅を変えると折り返しが変わり、窓は行の境目に載り直す。
  - 道具の呼び出しが続くと、最後の行を出す。
  - 窓の幅は Thinking の中身によらず同じ (1440px の画面で 657px)。
  - 利用者の発言は枠 1px、答えは枠 0・背景透明で、行の右端まで届く。
- chat の台本 21 件のうち、落ちたのは 2 件。どちらも HEAD でも同じように落ちる。
  - `give-back`: HEAD と交互に 10 回ずつ流し、どちらも 7 回通った (揺れのある既存の台本。この台本の行に Thinking は無い)。
  - `long-opens-and-follows-at-the-bottom`: HEAD 0/4、変更後 1/4。落ち方の組 (`openedAtBottom`/`followed`) も同じ。研究 `chat-ui-feedback-remaining-2026-10-29.md` の 2 にある追従の不具合。
- 画面を撮って見た (ダーク/ライト × 1440px/390px のスマホ)。考えている途中・長い行・改行の後・答えの後。`animate()` の呼び出しを記録し、滑るのは行を書き終えたときだけで、1 回に 1 行 (18px) だけ動くことを確かめた。

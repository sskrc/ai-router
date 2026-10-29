# 入力欄の下のボタンを縮めない・チップの隙間を消した (2026-10-29)

調査: `chat-composer-narrow-bar-2026-10-29.md` (research/done)。

## 変えたこと

- `.chat-composer-icon` (＋・マイク・カメラ) と `.chat-mode-chip` (許可) に `flex-shrink: 0`。行が足りないときに縮むのはモデルのチップだけになり、深さを変えてもボタンは動かない (`index.css`)。
- チップの深さの語は、使っているもの 1 つだけを出す。全部の語の幅のマス (`chipWords`・`.chipEffort`/`.chipWord`/`.chipWordSpare`) を消した。チップの幅は語に合わせて変わるが、動くのはその左のゲージだけ (`ChatModelMenu.tsx`)。
- 試験: `chatModelMenu.test.tsx` はチップの語が 1 つであること、e2e の `thinking-depth-is-sent` は深さを変える前後で左のボタンの位置と幅が同じこと (U4 の「チップの幅が同じ」を置き換えた)。

## 確かめたこと

- vitest `chatModelMenu.test.tsx` 6 件通過、tsc・eslint 0。
- e2e `thinking-depth-is-sent` を 1280px と `NARROW=1` (390px) で通過。390px でボタンは 3 つとも 32px のまま、左端 18/56/94px で動かない。

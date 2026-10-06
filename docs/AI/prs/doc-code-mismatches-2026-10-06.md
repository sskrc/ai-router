# 文書・画面とコードの食い違いを直す (2026-10-06)

調査: [doc-code-mismatches-2026-10-05.md](../research/open/doc-code-mismatches-2026-10-05.md)。
方針: [doc-code-mismatches-2026-10-06.md](../plan/open/doc-code-mismatches-2026-10-06.md)。項目番号は調査のもの。

## 2. 送られてこない `workflow_state.ffmpeg_jobs` を読まない

`AIChat.tsx` の `metadata` の処理から、`raw_outputs.workflow_state.ffmpeg_jobs` を読んで変換ジョブを登録する 2 行を消した。
backend はこの値を first commit から一度も送っていない。変換ジョブは `tool_result` のイベント (自動実行の分も `jobs` が載る) と、確認待ちを押したときの結果から登録している。

## 3. `search_files` の引数を文書に書く

`docs/AI_Chat.md` の引数の表に `max_scan_dirs`・`max_depth`・`exact_name`・`include_dirs` を足した。制限の説明も、走査を止める条件 (`max_results` 件そろう / `max_scan_dirs` に達する) と「走査上限に達した」と書く条件に合わせた。`max_depth` で辿らなかったディレクトリは、その注記の対象にならない。

## 5. 写真検索の表をスキーマの名前にそろえる

`docs/AI_Chat.md` の `photo_search` の表を、モデルに見せるスキーマの名前 (`cameras`・`people`・`places`・`dir_prefixes`) で書き、ハンドラが受け付ける別名を別の表にした。

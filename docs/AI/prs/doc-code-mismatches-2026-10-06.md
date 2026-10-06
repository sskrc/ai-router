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

## 1・4. モデルに内部 ID を見せない・ファイルは path だけで指す

文書の原則 (UUID・inode・`job_id` はモデルに見せず、引数にも受け付けない) にコードを合わせた。

- **投影 1 か所で落とす**: `prompt.rs` の `should_hide_ai_visible_key` に `is_internal_id_key` を足した。`uuid`・`*_uuid`・`ino`・`*_ino`・`inode`・`job_id`・`operation_id`・`source_key` (RAG のチャンクのキーはファイルの uuid で始まる)・ジョブの `status_url` / `download_url` / `events_url`・確認待ちの `expected_sha256` を、ツール結果・確認待ちのカード・`workflow_state` のどこにあっても落とす。`workflow_state.found_sources` は `source_key` の代わりに `unit_index` で同じファイルの別の部分を見分ける。画面はツールのイベントから全部を受け取るので、表示は変わらない。
- **確認なしで実行した結果**: `approval.rs` の `outcome_for_model` も同じ投影に通し、`prompt.rs` の `operation_result` もこれを使う。ffmpeg の結果は `context` を持たず、ジョブの JSON (`job_id`・`source_uuid`) がそのまま本文に入っていたので、変換元の path を並べた `context` を足した (確認待ちを押したときの画面の要約にも出る)。
- **`inspect_file` の本文**: uuid と数字の uid / gid をやめ、更新日時・所有者名・グループ名を返す (名前が引けないときだけ番号)。
- **引数**: `image_upscale` の `source`・`run_code` の `input_files`・`media_transcript` / `video_frames` の `target` は `uuid:<id>` と素の uuid を受け付けていた。uuid で引いた inode はその inode だけを `check_visible` に通し、親のフォルダを見ていなかった。どれも `resolve_inode_by_path` (ルートから 1 段ずつ確かめる) だけにし、`run_code.rs` の `resolve_input_inode` を消した。音声・動画の `attachment:<id>` はそのまま。
- **確認待ちの高解像度化**: カードは元のファイルを uuid (`source_uuid`、モデルには見せない) で固定し、押したときは `resolve_pinned_image_upscale_source` がその inode の今の path をルートから辿り直して、同じ inode であることと権限を確かめる。カードの `source` は uuid ではなく path にした。
- **スキーマの説明** (4): `present_files`・`run_code`・`image_upscale`・音声と動画のツールから「uuid」を消した。
- **テスト**: ID を持つ結果 (RAG のチャンク・ファイル・確認待ち・自動実行の ffmpeg / yt-dlp / 高解像度化の結果) からモデルに渡すメッセージを作り、全部のキーと文字列をたどって、ID のキーも uuid とジョブ id の値も無いことを確かめる (`no_internal_id_reaches_the_model`)。ほかに、自動実行の要約・`inspect_file`・高解像度化の path だけの指定と、カードがリネームに付いていき、閉じたフォルダでは断ることを確かめる。`cargo test --lib ai_chat` 167 件と clippy (警告 0) が通る。
- `docs/AI_Chat.md` に、落とすキーと仕組み、`inspect_file` が返すもの、音声・動画の `target`、高解像度化のカードの固定を書いた。

## 7・8. 共有ページの来ない分岐と使っていない文言を消す

- **単体ファイルの共有** (7): プレビュー (`FullPreviewOverlay`、閉じるボタン無し・ダウンロードはツールバー) を state ではなく共有の情報から作る (`sharedFile`)。閉じる経路が無いので、プレビューを閉じた後の画面 (「インラインプレビューなし」と、無いボタンを指す説明) と、フォルダ画面の単体ファイル用の分岐、`handleDownload` の単体ファイル用の分岐を消した。その画面だけが使っていた CSS (`.shared-status`・`.shared-empty`) も消した。
- **フォルダ画面の説明** (7): 日本語の直書き 2 文を翻訳キー (`shared.download.lead`・`note`・`noteWithPhotos`) にした。英語の画面にも日本語が出ていた。「写真」タブの文は、そのタブがあるとき (`canUsePhotoMode`) だけの別の文にした (2 つの文をつなぐと、日本語では文の間に空白が入る)。
- **使っていない文言** (8): `shared.footer.secure` (「暗号化済み・安全」。平文 HTTP の構成では事実と違う) と、同じ表で使っていない `shared.actions.downloadFile`・`viewPreview`・`noPreview`・`noPreviewDesc` を、表と en / ja の翻訳ファイルから消した。
- **確かめたこと**: /api を CDP で全部模擬し (共有の dev には届かない)、dev の画面でフォルダ (ja・写真タブ無し / en・写真タブあり) とファイル (ja / en) の共有を開いた。フォルダは言語どおりの説明と、写真タブの有無で替わる文。ファイルはプレビューとダウンロードボタン。tsc・eslint (エラー 0)・vitest 1253 件が通る。

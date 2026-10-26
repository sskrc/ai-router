# チャットの既定を 1 行に戻した (2026-10-26)

元の変更: [ai-purpose-assignments-2026-10-26.md](ai-purpose-assignments-2026-10-26.md)。方針の文書 [ai-purpose-assignments-2026-10-26.md](../plan/done/ai-purpose-assignments-2026-10-26.md) の冒頭に、覆したことを書いた。

## なぜ

7dbd334c で、チャットの既定も画像の説明・字幕の翻訳と同じく複数の行を選べるようにした。利用者の指摘は「チャットの既定が複数設定できてしまう」。チャットの既定は「利用者が切り替えないときに開くモデル」で、1 つに決まっていないと、画面に出るモデルと答えるモデルがずれる。発言ごとに別のモデルが答えることもある。

## 何を変えたか

- `AiAssignments::chat` を `Option<String>` (行の id 1 つ) に戻した。配列は読めない値として捨てる。画像の説明と字幕の翻訳は配列のまま。未設定のときは、どちらもチャットの 1 行を使う。
- `config::default_chat_models` を消した。`chat_default` が付くのは 1 行だけ。
- チャットの発言は、利用者が選んだ行か既定の 1 行で走る。`row_choice` で選ばない。発言の間は、その行の `RowUse` を持つ。字幕の翻訳・読み上げなど、行を選ぶ側がその分を混み具合として数える。
- 確認待ちのカードに答える発言を、カードの行に寄せる処理 (`followup::followup_row`) を消した。既定の行が 1 つなら要らない。
- 画面: チャットの既定は 1 つ選ぶドロップダウン (複数選びでない) に戻した。説明文から「複数選ぶと、発言ごとに空いている行を使います」を消した。「何に使うか」の導入文に「画像の説明と字幕の翻訳は複数選べます」を足した。
- e2e の場面 `settings-ai-usage` は、字幕の翻訳に 2 行を選んでから、画像の説明のリストを開く形にした。
- env の説明 (`AI_ASSIGNMENTS`)・`docs/setup.md` の例・`docs/ai-features.md`・`docs/AI_Chat.md` を戻した。

## 確かめたこと

- `cargo test -p rag-core --lib` は 326 件が通った。`-p fs --lib` は 1499 件が通り、1 件 (`api::shares` の `an_overwrite_after_the_share_is_gone_leaves_the_old_file`) が落ちた。同時に e2e のビルドを流していたときで、単独で流し直すと通った。この変更とは関係しない。
- clippy は、前回と同じ触っていない 2 つの lint を除いて 0 件。
- e2e の場面 `settings-ai-usage` を撮った。チャットの既定は 1 行の欄で、字幕の翻訳は「gemma4:e4b、Claude Sonnet」の 2 行を選べている。
- フロントの tsc と ESLint はエラー 0。vitest は 2095 件が通った。1 回目は、裏で cargo が動いて重いときに `breakpoints.test.ts` が時間で落ちた。単独で流し直すと通った。

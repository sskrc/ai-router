# 用途の割り当てを 3 つにし、行が複数なら振り分ける (2026-10-26)

方針: [ai-purpose-assignments-2026-10-26.md](../plan/done/ai-purpose-assignments-2026-10-26.md)。調査: [ai-purpose-assignments-2026-10-26.md](../research/done/ai-purpose-assignments-2026-10-26.md)。

## 何を変えたか

### 設定 (core)

- `ai_backends::Purpose` は `chat`・`caption`・`subtitle_translation` の 3 つだけ。読み上げ・分離・画像生成・音楽生成の系統の行は用途を持たない (`ServiceTraits::purposes` が空)。
- `AiAssignments` は `{chat, caption, subtitle_translation}` で、どれも行の id の列。`rows_for` は表の順で返す。`normalized` は空白と重複を消す。チャットと字幕の空の列は未設定と読み、`caption: []` だけが「使わない」。旧い形 (`"chat": "a"`・`speech` など) は読めない値として捨て、既定に戻る。移行のコードは無い。
- `config::llm_models` は既定の行全部に `chat_default` を付ける。`default_chat_models` (既定の行の列) を足した。`default_chat_model` は、その先頭を返す (表示用)。
- `Settings::assigned_row` を消し、`Settings::family_rows(Family)` (系統の行を表の順で) を足した。
- `config::widest_row`: 生成の行の上限を、行全部の最大にまとめた行。チャットのツールの定義とカードが使う。
- env の説明 (`setup/host/10-settings.sh`・`docs/settings-reference.toml`)・`docs/setup.md`・`docs/ai-features.md`・`docs/AI_Chat.md` を新しい形に直した。

### 行の選び方 (fs)

- 新しい `services::row_choice`: `RowChoice::pick` / `pick_index` が、候補の行から 1 つを選び、`RowUse` を貸す。順は (1) 死活が落ちていない行、(2) グループで動いている仕事が少ない行 (貸した `RowUse` の数 + GPU の調停役で他の者がそのグループを握っていれば 1)、(3) 表の順。順番には回さない。`AppContext::row_choice` に持つ。
- チャット: `TurnModels::resolve_for_turn` が行と `RowUse` を返し、発言の間持つ。利用者が行を選んでいない発言は既定の行から選ぶ。確認待ちのカードに答える発言は、利用者が選んでいなければカードを作った行で走る (`followup::followup_row`)。`/ai/status` の `chat_default` は既定の行全部に付く。
- 字幕の翻訳: `translation_rows` (列) から選び、翻訳の間 `RowUse` を持つ。
- 読み上げ: 行ごとにエンジンの答えを覚える (死活が落ちた行には聞かない)。声の一覧は全部の行の和。読むときは、その声を持つ行から選ぶ。
- 分離: `allowed_models` は行ごとの許可を `SeparationOffer` で返す。利用者が選べるのは和。ジョブは、選んだモデルを許す行から選ぶ。吹き替えは分離の行全部から選ぶ。どちらのジョブも終わるまで `RowUse` を持つ。
- 生成: 頼まれた量をそのまま作れる行を先に選び、無ければ全部から選んで上限に切る。`RemoteAiWork::counting` でジョブが `RowUse` を持つ。
- 機能を出すかどうかは、系統の行があるか (`family_rows` が空でない) で決める (チャットのツール・`/jobs/capabilities`・ジョブの開始)。

### 画面

- `SelectMenu` に `multiple` を足した。選んでもリストは閉じず、行ごとに箱が出て、閉じた欄は選んだ行の名前を「、」でつなぐ。`aria-multiselectable` を付ける。
- 「何に使うか」は 3 つの用途だけで、3 つとも同じ複数選びのドロップダウン。画像の説明のチェックボックスはやめた。
  - チャット: 最後の 1 行は外せない。
  - 画像の説明: 「使わない」を選ぶと他が外れる。公開の API の行を選ぶと、欄の下に課金の注意。
  - 字幕の翻訳: 「チャットの既定と同じ」を選ぶと未設定に戻る。最後の行を外しても未設定に戻る。
- `aiAssignments.ts` (`effectiveChatRowIds`・`effectiveCaptionRowIds`・`assignedTranslationRowIds`・`assignRows`・`withoutRow`) と `endpointRows.ts` を列の形に直した。`kinds.ts` の `PURPOSES` は 3 つ。
- locales: 読み上げ・分離・画像生成・音楽生成の用途の文言と `needs` を消した。チャット・字幕の説明に「複数選ぶと、空いている行を使います」を足した。
- e2e: `admin.mjs` の模擬の `ai_assignments` を列にした。場面 `settings-ai-usage` を足した。

## 確かめたこと

- `cargo test -p rag-core --lib` 326 件・`cargo test -p fs --lib` 1499 件が通った。足した試験:
  - `row_choice` の選ぶ順と `RowUse` の数え方
  - 複数の行の `rows_for` と `normalized`
  - 既定の行が複数のときの `llm_models`
  - 字幕の翻訳の行の列
  - 分離のモデルの和と、答えない行
  - 読み上げで答えない行を飛ばすこと
- `cargo clippy --workspace --all-targets -D warnings` は、触っていない 2 か所を除いて 0 件 (下の「残り」)。
- フロント: `tsc`・ESLint (エラー 0)・vitest 241 ファイル 2095 件が通った。
- CI と同じ検査も通った: 文書のリンク・コードが名指す文書・`settings --toml` と `docs/settings-reference.toml` の一致。
- e2e の場面 `settings-ai-usage` を dark と light で撮った。3 つの欄が同じ形で、チャットに 2 行目が足せ、画像の説明のリストに箱と「使わない」が出る。

## 残り・次のセットアップで確かめること

- dev の実機では見ていない。保存済みの `ai_assignments` (旧い形) は読めない値として捨てられ、既定に戻る。起動の journal に `a saved setting does not read; left out` が 1 回出るはず。
- 行が 2 つある実物 (同じモデルを 2 台に) で、発言・読み上げ・生成が混んだときに 2 台目へあふれるかは、まだ見ていない。
- clippy (コンテナの 1.99) は `src/common/ani_cursor.rs` の `chunks_exact_to_as_chunks` と、`subtitle_translate.rs` の別の試験の `await_holding_lock` で落ちる。どちらもこの変更の前からで、CI の版では出ていない。

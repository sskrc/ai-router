# 用途の割り当てと行の選び方 (2026-10-26)

方針は [ai-purpose-assignments-2026-10-26.md](../../plan/done/ai-purpose-assignments-2026-10-26.md)。修正は [ai-purpose-assignments-2026-10-26.md](../../prs/ai-purpose-assignments-2026-10-26.md) で全部入った。

## きっかけ

設定の「何に使うか」に 7 つの用途が並ぶ。利用者の指摘は 2 つ。

- 読み上げ・音の分離・画像生成・音楽生成の 4 つは、ほとんど選び直さない。選ぶ欄は要らない。行が複数あれば振り分け、1 つも無ければ使えない、で足りる。
- チャットの既定・画像の説明 (インデックス)・字幕の翻訳の 3 つは要る。ただし画像の説明だけ操作の形が違う (チェックボックス)。3 つとも同じ形にし、どれも複数の行を選べるようにしたい。既定は 1 行。

## 今の作り

設定は `ai_assignments` の 1 つ (`core/src/ai_backends.rs` の `AiAssignments`)。用途ごとに行の id を持つ。

| 用途 | 持ち方 | 未設定のとき | 行を引く場所 | 複数の行 |
| --- | --- | --- | --- | --- |
| チャットの既定 | `chat: Option<String>` | 最初の LLM の行 | `config::llm_models` が `chat_default` の印を 1 行に付け、`default_chat_model` が拾う (`ai_chat/provider.rs`・`status_payload.rs`・`followup.rs`) | 持てない |
| 画像の説明 | `caption: Option<Vec<String>>` | チャットの行 (公開の API なら無し) | `rag_index_worker` の `caption_candidates`。`StageRunner` が空いているグループの行にバッチを渡す | 持てる。振り分けもある |
| 字幕の翻訳 | `subtitle_translation: Option<String>` | チャットの行 | `subtitle_translate::translation_row` (先頭 1 行) | 持てない |
| 読み上げ | `speech: Option<String>` | 最初の行 | **割り当てを読んでいない。** `speech::speech_row` は TTS の系統の最初の行を引く | 先頭だけ |
| 音の分離 | `separation: Option<String>` | 最初の行 | `user_jobs::separation::allowed_models`・`user_jobs::dubbing_rows`・`api/jobs.rs` の能力・チャットの `separate_audio` | 先頭だけ |
| 画像生成 | `image_generation: Option<String>` | 最初の行 | `Settings::assigned_row` (`user_jobs::generation`・チャットの `generate_image` の定義と確認待ち) | 先頭だけ |
| 音楽生成 | `music_generation: Option<String>` | 最初の行 | 同上 (`generate_music`) | 先頭だけ |

画面は `Config/AiBackends/UsageAssignments.tsx`。チャットと字幕は `SelectMenu` (1 つ選ぶ)、画像の説明だけ行ごとのチェックボックス。複数選べる `SelectMenu` は無い。

## 分かったこと

- 読み上げの割り当ては、保存されても効いていない (`speech_row` が読まない)。画面で選んでも何も変わらない。
- 4 つの生成系の「未設定なら最初の行」は、行が 1 つなら選ぶ欄と同じ結果になる。選ぶ欄に意味があるのは行が 2 つ以上のときだけで、そのときも 1 行しか使わない。
- 振り分けの材料は既にある。
  - 行の死活: `services::liveness` の写し (`Liveness::reach_of`)。要求の中で調べない。
  - GPU グループの使用: `common::arbiter` の `gpu.snapshot()` (握っている者・チャットの申し出)。
  - LLM の行の同時実行数: `services::llm_slots` (待つための枠で、何本動いているかは外から読めない)。
- インデックスの画像の説明は、既に「空いているグループの行」に配る (`StageRunner`)。チャットと字幕と生成系には、行が複数あっても配る仕組みが無い。
- チャットの会話は、利用者が選んだ行だけを `model_id` として覚える。選んでいなければ毎回の発言で既定を引き直す。既定の行が複数になると、発言ごとに違う行に行きうる。
- 保存済みの `ai_assignments` の形が変わると、読み出しで「読めない値」として捨てられ、既定に戻る (`SettingsLayer::from_rows` の警告)。起動は止まらない。
- 分離の行は、行ごとに使ってよいモデル (`allowed_models`) を持つ。画像生成・音楽生成の行は、行ごとに上限 (枚数・長辺・秒) を持つ。チャットのツールの定義は、割り当ての 1 行の上限を書いている。

# `cover` ジョブでの採譜のみ (`only_score: true`・`plan`) 対応 (Issue #3)

日付: 2026-11-17

## 背景

- Issue #3 (`YuE2-V100` の採譜 API と `reference_audio` の扱い相談) への対応。
- `YuE2-V100` の `main` (`cf2443f`) ではすでに `music-gen` の `audio_input: true` (`POST /api/ai/generate` multipart + `only_score: true`) と `instrumental: true` が実装済みだった。
- 一方 AI-Router 側の `Kind::Cover` (`cover_ask`) は `only_score: false` 固定で、`tags` と（`instrumental: false` なら）`lyrics` も必須だったため、「音声から楽譜だけ起こす」用途でそのまま呼べなかった。

## 変更内容

1. **`CoverParams`・`cover_ask` の拡張 (`apps/backend-rs/router/src/job_api.rs`)**
   - `plan` (`melody` / `full`) と `only_score` を受け付けるようにした。
   - `only_score: true` のときは `tags`（未指定時は `"transcribe"`）と `lyrics`（`None`）を省略可能にした。
   - `YuE2-Turbo` や `score: null` のエンジン、`plan: "off"` での `only_score: true` は `only_score_not_supported` / `invalid_plan` で断るようにした。
2. **プロトコル・モック更新 (`docs/ai-service-protocols.md`, `apps/backend-rs/core/src/ai_service_client/mock.rs`)**
   - `music-gen` の `lyrics: null` 条件に `only_score: true` を追加。
3. **試験 (`apps/backend-rs/router/src/job_api/tests.rs`)**
   - `a_cover_with_only_score_transcribes_without_tags_or_lyrics` を追加。

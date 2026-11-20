# D1: 文書を今の API に (2026-11-20)

方針: [router-holds-no-files-2026-11-20.md](../plan/done/router-holds-no-files-2026-11-20.md) 段 D1。管理画面の `/admin/docs` は `docs/` のこれらの文書をそのまま配るので (`admin_docs.rs`)、別に直すものは無い。

## 直した文書

- `docs/api/reference.md`: 1.1 (ファイルを運ぶ道)・方針の欄 (`jobs`・`memo`)・標準の型・道の表 (`/v1/files`・`GET`/`DELETE /v1/jobs/*` を削除)・`capabilities` の `token`・文字起こし (`file_id` 廃止・`memo`・ストリームの窓)・読み上げの `stream`・画像の `url` 廃止・OCR/顔/CLIP の `file_id` 廃止・3.12 を「ファイルを預からない」に・3.15 のジョブを 1 本の要求 (multipart の入力・`multipart/mixed` の流れ・part の種類・切断で取り消し・`router_restarted`) に・エラー一覧 (`jobs_not_allowed` を足し、`files_not_allowed`・`file_not_found`・`job_not_found`・`files_full` を削除)・上限の表・待ちの知らせ (`stage`)。
- `docs/ai-router.md`: 「いま動くもの」・`[files]` の設定 (`total_mb`・`files_per_owner` を消し `memo_ttl_seconds` を足した)・`[groups.*] label`・方針の欄・`X-AI-Wait-Events` と待ちの知らせの `stage`・「仮置きのファイル」を「作業ディレクトリと結果の記憶」に・文字起こし/画像/OCR の `file_id` と `url`・「ジョブ」の節 (流れの形・取り消し・記録を持たない)・クライアントの呼び出しの表 (`job`・`transcribe_stream`・`speech_stream`)・呼び手のファイルのジョブの節・管理の API の一覧。
- `docs/api/admin-api.md`: トークンの `last_used_at`・`status[].problem`・`discover` の `service` 省略・新しい 5.1 (`GET /admin/activity`・`GET /admin/gpus`)。
- `docs/api/quickstart-for-agents.md`: 画像の `url`・「7. ジョブ」(curl の multipart の例)・誤りの表。
- `docs/api/README.md`・`docs/api/glossary.md` (ジョブ・`jobs`/`memo`。`file_id`・仮置きのファイルの行を削除)・`docs/ai-service-protocols.md` (`input.file_id`・取り消し)・`docs/ai-features.md`。
- `docs/backends/tts-wrapper.md` は S1 で直した ([audio-streaming-client-2026-11-20.md](audio-streaming-client-2026-11-20.md))。

## 直していないもの

- 管理画面の `locales` の用語集 (`Temporary files`・`/v1/files`) は画面の担当。
- `docs/AI/` の過去の記録 (`prs/`・`research/`・`plan/done/`) は、その時の事実なので直さない。

## 検証

- `cargo test --workspace --no-fail-fast`: ai-router・ai-router-client・ai-contract・llm-wire は全部通る。`ai-router-core` の `http::tests::replies_of_ai_services_are_read_through_the_bounded_readers` は F2 の前から落ちている (`core/src/ai_service_client/mod.rs` の `bytes_stream()` を番人が見つける。`d98a786` の TTS ストリーミングが入れたもの)。この方針の変更とは関係なく、ここでは直していない。

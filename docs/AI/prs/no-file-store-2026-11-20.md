# F2: 預かる仕組みを消す (2026-11-20)

方針: [router-holds-no-files-2026-11-20.md](../plan/done/router-holds-no-files-2026-11-20.md) 段 F2 (判断 J1・J2・J5・J6)。前の段: [jobs-in-one-request-2026-11-20.md](jobs-in-one-request-2026-11-20.md)。

## 変えたこと

- 消したもの: `/v1/files` (預ける・一覧・取る・消す)・`file_api.rs`・`files`/`blobs`/`files_held` 表・`blobs/` ・`FileRecord`/`adopt_output`/掃除/追い出し・`response_format: "url"` (画像は `b64_json` だけ。`url` は `unsupported_response_format`)・`file_id` で入力を渡す道 (文字起こし・OCR・顔・CLIP の multipart の `file_id`)・設定 `[files]` の `total_mb`・`files_per_owner`・方針の `files_bytes`・`files_ttl_seconds`・エラーコード `files_not_allowed`・`files_full`・`file_not_found`。
- 残したもの (J1): 要求の間だけの作業ディレクトリ `files/tmp` (受け取りの仮置き `Spooled`・ジョブの作業ファイル `Temp`)。`FileStore` は名前を残し、中身は「作業ディレクトリの席の管理 (`begin`・`spool_under`)」と「memo」だけ。起動時に `tmp/` を空にし、古い版が作った `blobs/` も消す。
- 方針 (J6): `files_bytes` が兼ねていた門を `jobs: bool` (ジョブを頼めるか。頼めないと `403 jobs_not_allowed`) と `memo: bool` (結果を覚えるか) に分けた。既定は両方 false。セットアップの標準のトークンは `app` が両方 true、`index` が両方 false (`setup/lib/ai-services.sh`)。
- `/v1/capabilities` の `token`: `files_bytes`・`files_ttl_seconds` の代わりに `jobs`・`memo` (client の `TokenInfo`)。
- memo (J5): 残す。鍵は中身の SHA-256 で、覚えるのは結果の文字 (ファイルではない)。**利用者に確かめる点**: 覚えておく時間は今まで方針の `files_ttl_seconds` だったので、設定 `[files] memo_ttl_seconds` (既定 3600 秒) に移した。`memo_mb` (既定 64) はそのまま。
- `ai-router-client`: `files.rs` (`upload_file`・`upload_file_body`・`file`・`files`・`file_content`・`file_content_response`・`delete_file`・`StoredFile`) を消した。`Upload::Stored`・`Upload::stored()`・`GeneratedImage::Stored`・`ImageRequest::keep` も消した (`Upload` は `Bytes` だけの列挙型、`GeneratedImage` は `Png` だけの列挙型で残してある: 呼び手の `Upload::bytes(..)`・`GeneratedImage::Png(..)` はそのまま通る)。

## 検証

- 試験 J1 (`job_api/tests.rs` の `nothing_of_the_caller_is_left_when_the_requests_are_over`): 分離・カバー・曲・失敗のジョブのあと、`files/` の下にファイルが 1 つも無く、`router.db` の `tokens`・`endpoints`・`bundles`・`benchmarks`・`secrets` 以外の表の行が 0 (memo が false のトークン) で、`files`・`blobs`・`jobs` の表が無い。
- `files/tests.rs` は新しい仕組み (席・上限・memo・起動時の掃除) の試験に書き直した。預かりの試験 (持ち主・重複排除・期限・追い出し・件数・参照数) は仕組みごと消えた。
- `cargo test -p ai-router -p ai-router-client` 全部通る。`cargo clippy -p ai-router -p ai-router-client --all-targets` は既存の 1 件 (`row_facts/tests.rs`) だけ。
- `cargo test --workspace` で `ai-router-core` の `http::tests::replies_of_ai_services_are_read_through_the_bounded_readers` が落ちる。**この変更の前から**: `core/src/ai_service_client/mod.rs` の `bytes_stream()` を番人が見つける (`d98a786` の TTS ストリーミングが入れた)。この段では触っていない。

## 画面・文書で直すところ

- 画面 (UI の担当): 型は `src/api/types.ts` が既に `jobs`・`memo` になっていた。残り: `locales` の用語集の `Temporary files` / `/v1/files` の項目 (`en.json:455` 付近と `ja.json` の対応)、トークンの欄・説明のうち `files` を言うもの。
- 文書は段 D1 で直す (`docs/api/reference.md`・`docs/ai-router.md`・`docs/api/quickstart-for-agents.md`・`docs/api/glossary.md` ほか)。

## ai-router-dev の入れ替え (R2) で

- 古い `router.db` は `files`・`blobs`・`files_held`・`jobs` の表を持つので、この版は `SchemaMismatch` で起動しない (`db.rs` はスキーマが違う DB を開かない)。`router.db` を作り直す: **トークンは全部作り直し** (方針の形も変わっている: 古い `files_bytes` を持つ行は `deny_unknown_fields` で読めない)。
- `router.toml` の `[files]` に `total_mb` か `files_per_owner` があると設定が読めない (`deny_unknown_fields`)。消す。

# LLM の 3 つ目の系統: Anthropic Messages API

LLM の行は今 `ollama` (ネイティブ) と `openai` (OpenAI 互換 `/chat/completions`) の 2 系統。
Anthropic の Messages API (`POST /v1/messages`) を `anthropic` の行として足す。
Anthropic の OpenAI 互換層は、ツールの扱いや thinking に制限があるため、ネイティブで話す。

系統を見分ける場所は `core/src/llm.rs` だけ (番人 `families_are_told_apart_here_only`)。
このとおり、ワイヤ層は新しいファイル `core/src/anthropic_compat.rs` に 1 つだけ置く。

## 設計

- 呼び手はこれまでどおり Ollama 形のメッセージを渡す。`anthropic_compat::convert_messages` が
  送るときに Anthropic の形へ変える。
  - `system` の行は、メッセージ列から外して `system` フィールドへ集める。
  - `tool_calls` は `tool_use` ブロック、`tool` の行は `user` の `tool_result` ブロック (連続は 1 つにまとめる)。
  - `images: [b64]` は `image` ブロック (`source.type=base64`)。
- ツールの定義は OpenAI 形 (`function.parameters`) から `{name, description, input_schema}` へ。
- `max_tokens` は必須。行に値が無いので 16384 を送る (`DEFAULT_MAX_TOKENS`)。
- 認証は `x-api-key` と `anthropic-version: 2023-06-01`。鍵は行の `api_key`、無ければ env `ANTHROPIC_API_KEY`。
  内部トークンは送らない (外向きのクライアント `Clients::external`)。
- URL は `https://api.anthropic.com` のようにバージョン区分を含めない (SDK の `base_url` と同じ)。`/v1/messages` はこちらで足す。
- 返答は既存の `AssistantReply` へ: `text` → content、`thinking` → thinking、`tool_use` → ToolCall、
  `usage.input_tokens` + キャッシュ分 → prompt_tokens。
- ストリームは SSE (`message_start` / `content_block_start` / `content_block_delta` / `message_delta` / `message_stop`)。
- 文脈長は `GET /v1/models/{model}` の `max_input_tokens`、画像は `capabilities.image_input.supported`。
  取れなければ行の値 (OpenAI 互換と同じ)。
- 既定のグループは `cloud` (ローカルの GPU を使わない)。`release`・`unload` は何もしない。`residency` は Loaded。
- 温度は行の値のまま送る。

## 進捗

| # | 項目 | 状態 |
| --- | --- | --- |
| 1 | `anthropic_compat.rs`: メッセージ・ツール・画像の変換 (試験付き) | ✅ |
| 2 | `anthropic_compat.rs`: 非ストリームの返答・エラー文 | ✅ |
| 3 | `anthropic_compat.rs`: SSE の蓄積器 | ✅ |
| 4 | `llm.rs`: `LlmProvider::Anthropic` と `Wire::Anthropic` の全分岐 | ✅ |
| 5 | `config.rs`: 鍵の env 代替 `ANTHROPIC_API_KEY`・既定グループ・`deploy/ai-services.json` に行 | ✅ |
| 6 | 設定の登録 (`settings-registry-allow.txt`・`10-settings.sh`・`settings-reference.toml`・`rag-deploy.toml.example`・docs・`settings.generated.ts`) | ✅ |
| 7 | フロント: サービスの選択肢・`isLlmService`・ダッシュボードの名前・文言 (ja/en) | ✅ |
| 8 | 検証: cargo test (全件)・tsc・eslint・vitest・設定レジストリの検査 | ✅ |

## 行わないこと

- Anthropic 以外の「Messages 互換」の独自拡張 (Bedrock の署名認証など)。ベース URL を差し替えられるところまで。
- プロンプトキャッシュの `cache_control` の自動付与 (別件)。

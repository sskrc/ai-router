# LLM の 3 つ目の系統 `anthropic` (Messages API) (2026-10-22)

方針: [anthropic-llm-provider-2026-10-22.md](../plan/done/anthropic-llm-provider-2026-10-22.md)。

## 入ったもの

| 何を変えたか | どこ |
| --- | --- |
| Messages API のワイヤ層。メッセージ (Ollama 形) → `system` + 交互の `user`/`assistant` のブロック (`tool_use`・`tool_result`・`image`)、ツール定義 → `input_schema`、非ストリームの返答、SSE の蓄積器、エラー文、`GET /v1/models/{model}` | `core/src/anthropic_compat.rs` (新) |
| `LlmProvider::Anthropic` と `Wire::Anthropic`。chat・describe_image・facts・probe・reachable・measure・residency・unload の全分岐。`api_key_env` を足し、鍵の env 名を系統が持つ | `core/src/llm.rs` |
| 鍵の代替を系統の env 名に (`ANTHROPIC_API_KEY`)。OpenAI の鍵は `anthropic` の行に行かない | `core/src/config.rs` |
| サービス名 `anthropic` を表に足す | `deploy/ai-services.json` |
| `ANTHROPIC_API_KEY` を設定の表・許可リスト・TOML の参照・例・文書に足す。`settings.generated.ts` を生成し直す | `setup/host/10-settings.sh`, `scripts/settings-registry-allow.txt`, `docs/settings-reference.toml`, `rag-deploy.toml.example`, `docs/*.md` |
| 画面: サービスの選択肢、URL・モデルの例、鍵の欄 (`isHostedLlmService`)、ダッシュボードの名前 (ja/en) | `apps/frontend-web/src/…` |

## 判断

- **互換層でなくネイティブで話す。** Anthropic の OpenAI 互換層は公式に「比較・テスト用」で、思考やツールの扱いに制限がある。
- **返答は `openai_compat::ChatReply` に正規化する。** `usage` を `prompt_tokens` / `completion_tokens` にそろえるので、`assistant_reply_from` と呼び手は 3 系統で同じ。
  キャッシュの読み書きのトークンは `prompt_tokens` に含める (ゲージは「モデルが読んだ量」)。
- **`max_tokens` は 16384 を送る。** 行に欄が無く、API は必須とする。temperature は 0〜1 に収める。受け付けないモデルは行の temperature を空文字にする。
- **文脈長は行の値が先、無ければモデルの `max_input_tokens`。** 行の値は運用者が使うと決めた量。
- **ベンチマークの tokens/s は出さない。** ホスト型 API は生成速度を返さず、全体の時間から割ると回線の遅れが混ざる。
- **`tool_result` に id が無いときは、直前の assistant の呼び出しのうち答えの無い最も古いものに当てる。** 当てる先が無ければ本文の text にする (API に弾かせない)。
- **番人 (`families_are_told_apart_here_only`) に `Anthropic` の印を足した。** 鍵の env 名は `api_key_env` に置き、`config.rs` は系統を見分けない。

## 検証

- `cargo test -p rag-core --lib`: 追加分 (ワイヤ層 13 本、`llm.rs` の stand-in サーバーでの chat・ストリーム・401、`config.rs` の鍵) を含め通った。
  失敗は `converter_sandbox` の 1 本だけで、マウント名前空間が作れない環境のため (この変更と無関係)。
- `cargo test --workspace`: 1335 件が通り、3 件が落ちる (`converter_sandbox` の 1 本、`child::a_child_cannot_read_the_workers_environment`、`documents::pdftotext_and_soffice_give_the_text_through_the_converter`)。
  どれもこのホストでは `/proc` の読み取りが拒まれる、マウント名前空間が作れない、soffice が無い、という環境の理由で、LLM とは関係しない。
- `tsc --noEmit`、`vitest` (207 ファイル 1863 件)、`scripts/check-settings-registry.sh` が通る。
- **実機では確かめていない。** 本物の Anthropic API (鍵が要る) への呼び出しは、次のセットアップのあとに
  `anthropic` の行を足し、チャット (ツール呼び出しと画像を含む) とキャプションを 1 回ずつ流して確かめること。

# モデルの能力 (窓・画像・思考) が、読み込まれていない llama-server のモデルでは空になる (2026-11-22)

対象: `llm-wire` の `LlmClient::read_facts` (`Wire::OpenAi`)・`ModelCatalog::props`・`openai_compat::llama_router_model_props`。`router` の `GET /v1/models` (`models.rs`) と `row_facts.rs`。この調査から出た修正は [model-facts-from-backend-2026-11-22.md](../../plan/done/model-facts-from-backend-2026-11-22.md) (sskrc/ai-router#5) で入れた。

この文書は、ブランチ `feat/model-facts-standard-fields` (13445c1。マージせずに消した) で書かれた調査を、事実の部分だけ写したもの。そのブランチの方針 (`/v1/models` に OpenRouter・Anthropic の形の欄を足す、`/props` を一覧より先に読む) は採らず、Issue #5 に従った。

この文書は事実だけを書く。

## 結論

- router mode の llama-server の行は、**読み込まれていないモデルの窓・画像・思考・道具が空**になる。
  - liveness の巡回は `/props?model=<id>&autoload=false` で聞く (`RouterLoad::Never`)。読み込まれていないモデルはこれが 400 になる。すると `ModelCatalog::props` は router 自身の `/props` (`role: "router"`、`n_ctx: 0`、テンプレート無し、`modalities` 無し) に戻り、どの値も取れない。
  - `--models-max 1` の router (GPU 1 枚に 1 モデル) では、**ほとんどのモデルが常に未読み込み**なので、`/v1/models` のほとんどの行で `context_length`・`images`・`thinking`・`tools` が出ない。
- 読み込まずに取れる値は、llama-server の `GET /models` (router mode) にある。
  - `architecture.input_modalities`: 未読み込みでも返る。`"image"` を含めば画像を受ける。`video` は読み込んだ後にだけ付く。
  - `meta.n_ctx`: 実効の窓 (1 スロットあたり)。**llama.cpp 本家は読み込み中のモデルにしか `meta` を付けない。** 未読み込みでも返すパッチを当てたサーバーがある (別ホストの Gemma・Bonsai。キー名と意味は単体サーバー・子プロセスと同じ)。
  - `status.args`: 子プロセスの起動引数。`--ctx-size`・`--parallel`・`--kv-unified` がある。
  - `context_length`: llama.cpp では**モデル本来の最大値 (`n_ctx_train`)**。窓ではない (例: `qwen3.8-27b` は 262144 を返すが、実際は 16384)。
- 起動引数から計算した窓は、**`min(ctx-size ÷ parallel, n_ctx_train)`** で、読み込み後の `/props` の `n_ctx` と全件一致した (下の表)。`÷ parallel` だけでは 1 件ずれる。llama.cpp は 1 スロットの窓を `n_ctx_train` で頭打ちにするため。`--kv-unified` のときは割らない (スロットが 1 つの KV を分け合う)。
- 思考の切り替え (`chat_template` に `enable_thinking`) は、モデルを読み込まない限り llama-server からは取れない。effort の段階 (`chat_template_caps.reasoning_effort_levels`) も同じ。

## 実測 (2026-11-22、llama.cpp b12499、P40 の router `:8080`・GTX 1070 の router `:8081`)

全モデルを 1 回ずつ読み込み、未読み込みの時の `GET /models` と、読み込み後の `/props` を比べた。生の値は `llm-wire/src/fixtures/llama-router/` (起動引数のパスは `/opt/llama/` に置き換えた)。

| router | モデル | ctx-size ÷ parallel | n_ctx_train | 計算値 (min) | 読み込み後の n_ctx | 未読み込みの input_modalities | enable_thinking | reasoning_effort_levels |
| --- | --- | ---: | ---: | ---: | ---: | --- | --- | --- |
| :8080 | gemma-4-12b | 131072 ÷ 1 | 262144 | 131072 | 131072 | text, image, audio | ある | なし |
| :8080 | gemma-4-26b | 65536 ÷ 1 | 262144 | 65536 | 65536 | text, image | ある | なし |
| :8080 | gemma-4-e4b | 524288 ÷ 8 | 131072 | 65536 | 65536 | text, image, audio (, video) | ある | なし |
| :8080 | jevk5-4b | 262144 ÷ 1 | 262144 | 262144 | 262144 | text | ある | なし |
| :8080 | lfm3-vl-2b | 786432 ÷ 6 | 128000 | **128000** | 128000 | text, image | ある | なし |
| :8080 | qwen3.8-27b | 16384 ÷ 1 | 262144 | 16384 | 16384 | text, image | ある | low, medium, xhigh |
| :8081 | gemma-4-e4b | 65536 ÷ 4 | 131072 | 16384 | 16384 | text, image, audio (, video) | ある | なし |
| :8081 | lfm3-vl-2b | 131072 ÷ 4 | 128000 | 32768 | 32768 | text, image | ある | なし |

- lfm3-vl-2b (:8080) は `÷ parallel` だけだと 131072 で、実際の 128000 とずれる。`min` を取ると合う。
- 同じ名前 (`gemma-4-e4b`) でも router ごとに窓が違う (65536 と 16384)。約 5 万トークンの依頼が `16384` の側で `exceeds the available context size` になって繰り返し失敗していた (この GPU サーバーの `logs/llama.log`)。

## 呼び手が読むフィールド (広く使われている形)

- **DeepSeek Harness** (`deepseek-ai/deepseek-harness`、`packages/llm/llm-pi-ai/src/discovery.ts` の `readListing`): `GET {baseURL}/models` の各行から、窓を `contextWindow`・`context_window`・`context_length`・`max_input_tokens`・`limit.context` の順に、出力の上限を `maxOutputTokens`・`max_output_tokens`・`maxTokens`・`max_tokens`・`limit.output`・`top_provider.max_completion_tokens` の順に読む。型 `LlmDiscoveredModel` には `inputModalities` もある。思考の段階は一覧から読まない (アダプタが持つ)。
- **OpenRouter** (`/api/v1/models`、DeepSeek Harness の fixture `openrouter-2026-09-02.json`): `context_length`・`architecture.{modality, input_modalities, output_modalities}`・`top_provider.{context_length, max_completion_tokens}`・`supported_parameters` (`tools`・`reasoning_effort`・`response_format`・`structured_outputs` など)・`reasoning.{mandatory, supported_efforts, default_effort}`。
- **Anthropic Models API** (`GET /v1/models`): `max_input_tokens` (窓)・`max_tokens` (出力の上限)・`capabilities.image_input.supported`・`capabilities.thinking.{supported, types}`・`capabilities.effort.{supported, <level>.supported}`。
- **llama.cpp** (`GET /models`): `architecture.input_modalities`・`meta.n_ctx`。

AI-Router の `GET /v1/models` は、`context_length` (窓。DeepSeek Harness が読む名前と意味が合う) と、独自の `images`・`thinking`・`thinking_levels`・`tools` を返す。`capabilities` は Anthropic の形で `server_tools` だけを持つ。

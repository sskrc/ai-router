# モデルの Thinking と画像入力は、今どう決まっているか (2026-11-25)

元: 利用者 (2026-11-25)「今のままだと対応しているのかもわからないし、本当に送り方のやり方がそれであっているのかもわからない。また画像の入力も同じようにしてほしい」「普通に AI-Router の DB に保存して、AI-Router の API では保存したものを出せばいい」。
方針: [model-checks-2026-11-25.md](../../plan/done/model-checks-2026-11-25.md)。修正内容: [model-checks-2026-11-25.md](../../prs/model-checks-2026-11-25.md)。前の段: [model-thinking-fetch-2026-11-25.md](../../prs/model-thinking-fetch-2026-11-25.md)。

## Thinking

- 「対応しているか」は、サーバーの**申告**だけで決まる (`LlmClient::read_facts`)。
  - Ollama: `/api/show` の `capabilities` に `thinking` があるか。
  - OpenAI 互換: llama-server の `/props` の `chat_template` に `enable_thinking` の文字があるか。文字を探すだけで、テンプレートが本当にそれで考えを止めるかは見ていない。llama-server 以外 (vLLM・公開の API) は何も言わない。
  - Anthropic は常に `always`、Strata は常に `toggle` (決め打ち)。
- 「送り方」(`thinking_wire`) は、行に書いた値、なければ `/props` が答えたら `chat_template_kwargs`、なければ種類の先頭 (OpenAI 互換は `reasoning_effort`)。どれも、その送り方で本当に考えが変わるかは試していない。
- 考えた中身の受け取り方: OpenAI 互換は `reasoning_content` (と `reasoning`)、Anthropic は thinking ブロック、Ollama は `thinking`。llm-wire に `<think>` タグを本文から分ける処理は無い。llama-server を `--reasoning-format none` で動かすと、考えが本文に `<think>…</think>` で混じり、AI-Router は「考えていない」と見る。
- llama.cpp のルーターモードでは `/props?model=` を `autoload=false` で聞くので、読み込まれていないモデルのテンプレートは読めず、Thinking は「不明」になる。読み込まれていないモデルへの最初の呼び出しは Thinking の指定を送らない (model-facts-from-backend-2026-11-22.md)。
- 巡回が聞いた値はメモリにだけあり、次の巡回で置き換わる。前の値は持ち越さない (`row_facts.rs`)。DB には残らない。

## 画像入力

- 「対応しているか」は、Ollama の `capabilities` の `vision`、llama-server の `/props` の `modalities.vision`、一覧の `architecture.input_modalities`・Anthropic の `capabilities.image_input` の申告だけ。vLLM・公開の API は言わない (行の `images` を書かなければ「不明」で、画像は送ってみる)。
- 実際に画像を読めるか (mmproj が付いているか、サーバーが画像を黙って捨てていないか) は試していない。

## 今のボタン (`POST /admin/models/facts`)

- 上の申告を、押したときに聞き直すだけ。結果は画面の中にしか残らない。

# AI チャットで思考 (Thinking) を切り替えるための現状 (2026-10-16)

**済み (2026-10-26)**: 方針の段 T0〜T6 で実装し、T5 の実機確認も 2026-10-26 に済んだ。記録は prs の `chat-thinking-*-2026-10-2x.md` と `thinking-levels-all-2026-10-24.md`。

直し方は [chat-features-2026-10-22.md](../../plan/done/chat-features-2026-10-22.md) の T に書く (2026-10-22 に、新機能の方針と 1 つにまとめた)。ここは事実だけを置く。

2 節の経路 (`backend_for`・`OllamaConfig`/`OpenAiConfig`) は、その後に `core/src/llm.rs` の `LlmClient` 1 つへ変わった。今の形は [chat-features-current-state-2026-10-22.md](../open/chat-features-current-state-2026-10-22.md) の T。

## 1. 受け取る側はあり、送る側が無い

- 受け取る側は動いている。Ollama の `message.thinking` (`ai_chat/ollama.rs` の stream 読み) と、OpenAI 互換の `reasoning_content` / `reasoning` (`common/openai_compat.rs` の `StreamAccumulator`) を読み、`thinking` イベントで画面に流す。結果は `final_thinking` として会話に保存される (`ai_chat/runtime.rs`)。
- 送る側には、思考の指定が 1 つも無い。
  - Ollama の本体は `model` / `messages` / `stream` / `options{temperature, num_ctx}` だけ (`ollama_chat_once`)。`think` は付けない。
  - OpenAI 互換の本体は `build_chat_body` が作る。`model` / `messages` / `tools` / `temperature` / `max_tokens` / `stream` / `stream_options` だけ。`reasoning_effort` も `chat_template_kwargs` も無い。
- したがって、いまの思考の有無は、モデルとサーバーの既定で決まっている。利用者も管理者も変えられない。

## 2. モデルの行と要求の経路

- LLM の行は `AiEndpoint` (`common/config.rs`)。`temperature`・`context_length`・`confirm_reads` のように、行ごとの任意の項目を JSON で持つ。TOML には出ていない (`ai_endpoints` は 1 本の JSON)。フロントの `parseAiEndpoints` (`types/config.ts`) は、知らない項目を往復で落とす作りなので、項目を足すときは必ずそこにも足す。
- チャットの要求は `ChatRequest.model_id` で行を選ぶ (`selected_chat_model` → `backend_for(row)` → `ChatBackend::{Ollama, OpenAi}`)。`chat_once` の呼び手は 4 か所:
  - 本編のターン (`runtime.rs`)
  - サブエージェント (`subagent.rs`)。自分の行の `backend_for` を使う
  - 会話の題名づけ (`persistence.rs`)
  - Ollama のテスト用の呼び出し
- 行の設定は `ChatBackend` の `OllamaConfig` / `OpenAiConfig` に写されて、`*_chat_once` へ届く。`chat_once` の引数は増やさずに、設定の側へ足せる形になっている。
- モデルの切り替えの一覧は `/ai/status` の `models.chat.available` (`status_payload.rs`)。フロントの型は `ChatModelOption` (`chatTypes.ts`)。切り替えの選択は localStorage の `aiChat.modelId` (`chatPreferences.ts`)。
- 管理画面の行の編集は `components/Config/UnifiedConfigForm.tsx`。`openai` 以外に変えるときは、`api_key`・`temperature`・`context_length` を落とす。

## 3. 「思考できるか」を知る手段 (実測)

dev の Ollama 0.30.7 で `POST /api/show` を叩いた。

| モデル | `capabilities` |
| --- | --- |
| gemma4:e4b | `completion, vision, audio, tools, thinking` |

- Ollama は、思考に対応するかを `capabilities` の `thinking` で答える。`vision` を同じ場所から読む既存のコード (`ollama_show_response_supports_images`) と同じ形で読める。
- **段階の一覧は、どの経路にも無い。** Ollama の `think` は bool か、gpt-oss 系だけの `low`/`medium`/`high`。この違いは `/api/show` に出ない。OpenAI の `/models` は id などしか返さない。llama-server の `/props` で何が見えるかは、まだ確かめていない。
- 以下は私の知識で、dev では確かめていない (方針の段 0 で測る):
  - Ollama は、思考に対応しないモデルに `think` を付けるとエラーを返す。
  - gpt-oss は `think: false` を受けても止まらない。
  - OpenAI の `reasoning_effort` は、推論モデル以外ではエラーか無視になる。
  - llama-server は、テンプレートの変数を `chat_template_kwargs` (例: `enable_thinking`) で受ける。

## 4. 関係する既存の方針

- 要求の中でサービスの死活を調べない ([ai-liveness-polling-2026-10-16.md](../../plan/done/ai-liveness-polling-2026-10-16.md))。`/ai/status` のために、要求の中で `/api/show` を叩く作りにはできない。
- 「モデルの名前から能力を推定しない」(`context_length` の扱い。memory の llm-provider-openai-compat)。
- 一般ユーザーには、サービスの場所 (URL) などを渡さない (SR-51)。

## 5. 実測 (2026-10-23、段 T0)

方針 [chat-features-2026-10-22.md](../../plan/done/chat-features-2026-10-22.md) の段 T0。dev (`rag-system-dev`) で測った。
問いは同じ 1 つ (「バットとボールで 1.10、バットはボールより 1.00 高い。ボールはいくら」) を `stream: false` で送った。

### (a) Ollama 0.34.2 と gemma4:e4b

`/api/show` の `capabilities` は `completion, vision, audio, tools, thinking`。

| `think` | 状態 | 思考の字数 | 出力のトークン |
| --- | --- | --- | --- |
| 付けない | 200 | 742 | 483 |
| `true` | 200 | 710 | 511 |
| `false` | 200 | 0 | 299 |
| `"low"` | 200 | 743 | 469 |
| `"high"` | 200 | 985 | 590 |
| `"extreme"` | 400 | — | — |

- 付けないときも思考する。gemma4 の既定は ON。
- `false` で思考が止まる。
- 深さの文字列は gpt-oss だけでなく gemma4 でも受ける。`"high"` は `"low"` より長く考えた。
- 知らない値の 400 の文は `invalid think value: "extreme" (must be "high", "medium", "low", "max", true, or false)`。`think` の語が入る。
- 単純な問い (17×23) では、`true` でも思考が 0 字のことがあった。モデルが考える要らないと決める。
- dev の Ollama には gemma4:e4b しか無い。gpt-oss は無いので、`think: false` を受けても止まらないかは測っていない (pull はしない)。

### (b) llama-server

dev のチャットの llama-server (Qwen3-1.7B) は無い。動いている llama-server は埋め込み (`:6900`、bge-m3、鍵付き) だけ。
そこで、同梱の llama-server (b10087、CPU 版) を、Ollama の gemma4:e4b の重み (GGUF の blob) で一時的に `--jinja` で立てて測った (測ったあと止めた)。

- `/props` の項目: `bos_token`・`build_info`・`chat_template`・`chat_template_caps`・`default_generation_settings`・`eos_token`・`modalities`・`model_alias`・`model_path`・`total_slots` ほか。
- `chat_template` (18,566 字) に `enable_thinking` が出てくる (`{%- set enable_thinking = enable_thinking | default(false) -%}`)。`chat_template_caps` に思考の項目は無い (`supports_preserve_reasoning` だけ)。
- 投影器を付けずに立てたので `modalities.vision` は false。

| 送ったもの | 状態 | `reasoning_content` の字数 | 出力のトークン |
| --- | --- | --- | --- |
| 何も付けない | 200 | 668 | 319 |
| `chat_template_kwargs.enable_thinking: true` | 200 | 584 | 293 |
| `chat_template_kwargs.enable_thinking: false` | 200 | 0 | 6 |
| `reasoning_effort: "low"` | 200 | 652 | 312 |
| `reasoning_effort: "none"` | 200 | 957 | 400 (上限で切れ、本文は空) |

- 付けないときは思考する (テンプレートの既定は false だが、このビルドの llama-server は既定で思考を ON にして渡す)。
- `chat_template_kwargs.enable_thinking: false` で止まる。
- `reasoning_effort` は受けるが効かない。`"none"` でも思考し、上限まで考えて本文が空になった。llama-server の行に `reasoning_effort` で切る送り方は使えない。

### (c) 対応しないモデルに送ったとき

dev に思考に対応しないチャットのモデルが無いので、測っていない (pull はしない)。分かっているのは (a) の知らない値の 400 の文だけ。
llama-server は (b) のとおり、知らない項目 (`reasoning_effort`) を黙って捨てる。

### 方針への反映

- T の決めたこと 3 (`auto` の判定): Ollama は `capabilities` の `thinking`、llama-server は `chat_template` の `enable_thinking` で読める。測ったとおり。
- T の決めたこと 7 (送り方): llama-server は `chat_template_kwargs` で切る。`/props` に答える行の既定を `chat_template_kwargs`、答えない行を `reasoning_effort` にする暫定は、そのまま既定にする。
- Ollama の深さ (`"low"` など) は gemma4 でも効くので、`toggle` の行にも行の `thinking_level` を送る。

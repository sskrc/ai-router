# openai: OpenAI 互換のチャットサーバー

種類 `openai` (family `llm`、用途: 文章)。**公開された標準の API** (OpenAI の Chat Completions) を話すサーバーなら何でも、この種類の行にできます。llama.cpp の `llama-server`・vLLM・OpenAI 自身・Gemini の互換口などです。独自の API は作りません。AI-Router が実際に送る欄・読む欄と、llama.cpp の router mode を下ろす道 (`POST /models/unload`)・`GET /props` を、この文書に書きます。行の URL の例は `http://127.0.0.1:8080/v1` (llama-server)・`https://api.openai.com/v1`。GPU のグループの既定は `cloud` で、この機械の llama-server は管理者が GPU のグループを決めます。

共通の前提 (つなぎ方・認証・タイムアウト・管理画面での足し方) は [README.md](README.md) にあります。この種類は `/api/ai/*` の共通の約束を**使いません**。

## 実装依頼のプロンプト

次の文面をそのまま AI エージェントに渡せます。

```text
あなたは、OpenAI 互換のチャットサーバーを実装する (または、既存の OpenAI 互換サーバー llama.cpp の llama-server・vLLM などを AI-Router につなぐ設定を作る)。AI-Router は、LLM を呼ぶ側 (クライアント) として次の API を呼ぶ。新しい独自の API は作らず、OpenAI の Chat Completions の仕様に従うこと。

# つなぎ方
- AI-Router の「行」の URL は、バージョンの見出しまで含めた根 (例 http://127.0.0.1:8080/v1)。末尾の / は付いても付かなくてもよい。以下の {base} はこの URL。
- HTTP の JSON。AI-Router はリダイレクトを辿らない (3xx は誤り)。
- 認証: 行にキーがあれば、全部の要求に「Authorization: Bearer <キー>」を付ける。キーが空なら何も付けない。合わない要求は 401 で断る。

# 必ず実装する道
1. POST {base}/chat/completions  チャット。非ストリームとストリームの両方。
2. GET {base}/models  死活の巡回 (15 秒ごと・2 秒の待ち)。2xx で JSON {"object":"list","data":[{"id":"<モデル名>"}]} を返す。2xx 以外 (401 を含む) は「down」になる。本文は data の件数だけ読む。

# POST {base}/chat/completions: AI-Router が送る欄
{
  "model": "<行の model>",
  "messages": [...],
  "stream": true または false,
  "stream_options": {"include_usage": true},   (stream が true のときだけ)
  "tools": [{"type":"function","function":{"name":"...","description":"...","parameters":{...}}}],   (あるときだけ)
  "tool_choice": "required" または {"type":"function","function":{"name":"..."}},   (tools があり、呼び手が強いたときだけ。auto と none は送らない)
  "temperature": 0.2,   (行の値。行が空欄にしていれば送らない。呼び手の値があればそれ)
  "max_tokens": 1024, "top_p": 0.9, "stop": ["..."],   (呼び手が指したときだけ)
  "response_format": {"type":"json_object"} または {"type":"json_schema","json_schema":{"name":"...","schema":{...},"strict":true}},   (呼び手が指したときだけ)
  "reasoning_effort": "none"|"minimal"|"low"|"medium"|"high"|"xhigh",   (思考の指示。あるときだけ。下の「思考」)
  "chat_template_kwargs": {"enable_thinking": true または false}   (思考の指示の、もう 1 つの形。あるときだけ)
}
知らない欄は無視するか、4xx で断る。断るときは、メッセージに think / reasoning / effort の語を入れる (AI-Router は、その語を含む 4xx を見ると、その欄を外して 1 回だけ送り直し、その行にはもう送らない)。

# messages の形
- role は system・user・assistant・tool (AI-Router の呼び手が developer で送っても、system として届く)。content は文字列。画像のある user のメッセージだけ、[{"type":"text","text":"..."},{"type":"image_url","image_url":{"url":"data:image/png;base64,...."}}] の部品の並び (本文が空なら text の部品は無い)。画像は data: URL だけ (mime は png・jpeg・gif・webp・bmp・tiff を先頭のバイトから決める)。画像を受けないモデルなら 400 を返す。
- assistant の道具の呼び出し: {"role":"assistant","content":null,"tool_calls":[{"id":"call_1","type":"function","function":{"name":"get_weather","arguments":"{\"city\":\"Tokyo\"}"}}]} (arguments は JSON の文字列。道具の呼び出しだけのときは content が null)。
- 道具の結果: {"role":"tool","tool_call_id":"call_1","content":"<文字列>"}。道具の結果に画像があるときは、その tool メッセージ (文字列) の直後に、{"role":"user","content":[{"type":"text","text":"..."},{"type":"image_url",...}]} が続く。

# 非ストリームの応答 (200)
{"id":"...","object":"chat.completion","model":"...","choices":[{"index":0,"message":{"role":"assistant","content":"...","reasoning_content":"(思考。あれば)","tool_calls":[{"id":"call_1","type":"function","function":{"name":"...","arguments":"{...}"}}]},"finish_reason":"stop"}],"usage":{"prompt_tokens":5,"completion_tokens":3}}
- AI-Router が読むのは choices[0] の message.content (文字列、または {"text":...} の部品の並び)・reasoning_content (無ければ reasoning)・tool_calls・finish_reason と、usage.prompt_tokens・usage.completion_tokens。llama-server の timings も読む (任意)。
- finish_reason: stop・length (長さで切れた)・tool_calls (function_call も可)・content_filter。
- 道具の呼び出しの id が無ければ AI-Router が作る。arguments は文字列か、JSON のオブジェクト。
- 本体は 16 MiB まで。{"error": ...} だけの本体や、choices が空の応答は誤り。

# ストリームの応答 (stream が true)
- Content-Type: text/event-stream。1 つの出来事は「data: <JSON>」の行と空行。最後に「data: [DONE]」。「:」で始まる行 (コメント) は読み飛ばす。
- 各 JSON は {"choices":[{"index":0,"delta":{...},"finish_reason":null}]}。delta の content (本文の断片)・reasoning_content か reasoning (思考の断片)・tool_calls (断片: [{"index":0,"id":"call_1","type":"function","function":{"name":"...","arguments":"{\"ci"}}] の形で、同じ index の arguments を連結する。id と name は最初の断片だけでよい) を読む。
- 最後に finish_reason を持つ chunk。stream_options.include_usage が true なら、さらに最後に choices が空で usage を持つ chunk (usage.prompt_tokens・usage.completion_tokens)。
- ストリーム途中の誤りは {"error": {"message": "..."}} の chunk。1 つの行は 8 MiB まで、全体は 32 MiB まで、1 つの出来事は data 行 1024 本まで。

# 誤りの形
2xx でない応答の本体は {"error": {"message": "...", "type": "..."}} がよい (AI-Router は error.message を読む。error が文字列でも、トップの message・detail でもよい)。401/403 はキーの誤り、404 でメッセージに model と not found / does not exist を含めばモデルが無い、404 でそれ以外なら道が無い (URL にバージョン /v1 が足りない) と利用者に伝わる。429 は呼び出しの制限。

# 任意: モデルの一覧に窓と画像を書く (あると AI-Router が行の事実を読める。無くても動く)
- GET {base}/models の data[] の各モデルに、llama.cpp と同じ欄: "meta":{"n_ctx":32768} (1 スロットあたりの実効の窓。モデルを読み込んでいなくても返すとよい)・"architecture":{"input_modalities":["text","image"]} ("image" を含めば画像を受ける)。vLLM の "max_model_len" も窓として読む。"context_length" は llama.cpp では学習時の最大長 (n_ctx_train) なので、窓としては読まない。router mode の llama-server は、"status":{"args":[...]} の --ctx-size ÷ --parallel (--kv-unified なら割らない。n_ctx_train で頭打ち) も最後に読む。

# 任意: llama.cpp の llama-server と同じ道 (あると AI-Router が行の事実を読める。無くても動く)
- GET {根}/props ({根} は {base} から末尾の /v1 を除いたもの)。{"default_generation_settings":{"n_ctx":8192},"modalities":{"vision":true},"chat_template":"...","chat_template_caps":{"supports_tools":true,"supports_tool_calls":true}} (default_generation_settings が無い本体は「llama-server でない」と見なす)。窓の大きさ (n_ctx。0 は無視)・画像を取るか (modalities.vision)・思考を切れるか (chat_template に enable_thinking を含むか)・道具を呼べるか (supports_tools と supports_tool_calls が両方 true / 両方 false) を読む。5 秒の待ち、結果は 1 分覚える。Bearer のキーを付けて呼ぶ。
- GET {根}/health: モデルを読み込み中は 503、できたら 200 (キーは付けない)。
- router mode (複数のモデルを 1 つのサーバーが読み込み・下ろす llama-server) では、GET {base}/models の data[] の各項目に {"id":"...","status":{"value":"loaded"|"loading"|"unloaded"|...}} があり、POST {根}/models/unload {"model":"<id>"} で下ろせる。行が router_mode のときだけ AI-Router は下ろす (GPU のグループを別のモデルに渡すとき)。流れ: GET {根}/models でそのモデルが loaded か loading か見る (載っていなければ何も送らない。status を持たない一覧は単体のサーバーで、何も送らない) → POST {根}/models/unload を 1 回送る (成功の状態だけ見る。本体は読まない。408・409・429 と 5xx は次の確認でやり直し、ほかの 4xx は諦める) → 1 秒おきに最大 30 回 GET {根}/models を読み、そのモデルが loaded でも loading でもなくなるのを待つ。下ろしたあとの読み込みは送らない (次の呼び出しの自動読み込みに任せる)。

# 確かめ方 (curl)
curl -s {base}/models
curl -s {base}/chat/completions -H 'content-type: application/json' -d '{"model":"<モデル>","messages":[{"role":"user","content":"hi"}]}'
curl -sN {base}/chat/completions -H 'content-type: application/json' -d '{"model":"<モデル>","stream":true,"stream_options":{"include_usage":true},"messages":[{"role":"user","content":"hi"}]}'
どれも 200 で上の形を返すこと。ストリームは data: の行が続き、最後が data: [DONE] であること。
```

## 概要

AI-Router の `openai` の行 1 つは、サーバー 1 つの**モデル 1 つ**です。行の `url` は `/v1` までを含む根 (SDK の `base_url` の決まり)、行の `model` はサーバーが `GET /models` で並べる id です。呼び手が `POST /v1/chat/completions` か `POST /v1/messages` で行 (か束) を指すと、AI-Router はその要求を、次の道でこのサーバーへ送ります。

- 送る形は OpenAI の Chat Completions だけです。呼び手が Anthropic の形で送っても、AI-Router が読み替えて、この行には OpenAI の形で送ります ([../ai-router.md](../ai-router.md#post-v1chatcompletionspost-v1messages))。
- `max_tokens` で送ります (`max_completion_tokens` は送りません)。OpenAI の推論モデルの一部は `max_tokens` を断り `max_completion_tokens` を求めますが、llama-server・vLLM は通ります。
- 管理者が行の `temperature` を空欄にすると `temperature` は送りません。既定は `0.2` です。

## エンドポイント

`{base}` は行の URL (`/v1` を含む根)。`{root}` は `{base}` から末尾の `/v1` を除いたもの (`/v1` で終わらない URL は、そのまま `{root}` になります)。

| 道 | 使い方 | いつ |
| --- | --- | --- |
| `POST {base}/chat/completions` | チャット (非ストリーム・ストリーム) | 呼び出しごと |
| `GET {base}/models` | 死活・モデルの一覧 | 15 秒ごとの巡回 |
| `GET {base}/models` | 行の事実 (窓・画像) | 行の事実を読むとき (1 分覚える。サーバーごとに 1 回) |
| `GET {root}/props` | llama-server のモデルの事実 (任意)。router mode では `?model=<id>&autoload=false` | 行の事実を読むとき (1 分覚える) |
| `GET {root}/health` | llama-server が読み込み中か (任意) | モデルの読み込みを待つ表示 |
| `POST {root}/models/unload` | llama-server の router mode でモデルを下ろす (任意) | 行が `router_mode` のとき、GPU のグループを渡すとき |

## 認証

[README.md](README.md#認証) のとおり、行のキーを `Authorization: Bearer <キー>` で、この行の URL にだけ付けます (`/props`・`/models/unload` も同じ。`/health` には付けません)。行にキーが無いときは、環境変数 `OPENAI_API_KEY` を、キーのない `openai` の行が使います。llama-server は `--api-key` で守れます。

## 状態と下ろす

- **死活**: `GET {base}/models` が 2xx なら `up` (本体の `data` の件数だけ読み、読めなくても `up`)。2xx 以外は `down` で、`HTTP 401 Unauthorized: ...` のように状態とサーバーの言葉が理由に出ます。
- **読み込み中**: llama-server の `GET {root}/health` が `503` の間は、モデルを読み込み中と見ます。`404`・接続の誤りは「その道が無い (クラウドの API など)」で、読み込み済みと見ます。
- **行の事実** (`GET {base}/models` と `GET {root}/props`。答えるサーバーだけ。モデルは読み込みません)。**管理者が行に書いた値 (`context_length`・`images`・`thinking`) が常に先**で、空の欄だけサーバーの値を使います。管理画面は空の欄にサーバーの値を「サーバーから取得」として出します。

  | 欄 | 読む順 (先に見つかったもの) |
  | --- | --- |
  | 窓 (`context_length`) | 行の値 → 一覧の `meta.n_ctx` (無ければ `max_model_len`) → `/props` の `default_generation_settings.n_ctx` (0 は無視。router mode の根の `/props` は 0) → 一覧の `status.args` の `--ctx-size ÷ --parallel` (`--kv-unified` なら割らない。`context_length` で頭打ち) |
  | 画像 (`images`) | 行の値 → 一覧の `architecture.input_modalities` に `"image"` → `/props` の `modalities.vision` |
  | 思考 (`thinking`) | 行の値 → `/props` の `chat_template` に `enable_thinking` を含むか (含めば `toggle`、含まなければ切り替え無し) |
  | 道具 (`tools`) | `/props` の `chat_template_caps.supports_tools` と `supports_tool_calls` (両方 `true` なら呼べる・両方 `false` なら呼べない・ほかは分からない)。行には欄が無い |

  - 一覧の `context_length` は llama.cpp では学習時の最大長 (`n_ctx_train`) なので、窓には使いません。
  - router mode の llama-server には、`/props?model=<id>&autoload=false` で尋ねます (巡回も呼び出しも)。`autoload=false` を付けないと、尋ねただけでモデルが読み込まれます (実測で VRAM を 9.5 GB 使った)。読み込まれていないモデルは断られるので、窓と画像は一覧から、思考と道具は「分からない」になります。巡回の「断られた」は 1 分覚え、呼び出しの「断られた」は覚えません (呼び出しが読み込んだモデルを、次の呼び出しが読めるように)。
  - 本家の llama.cpp は、読み込み中のモデルにしか `meta` を付けません。読み込まれていないモデルの `meta.n_ctx` を返すのは、パッチを当てたサーバー (sskrc/Gemma-V100・sskrc/Bonsai2-V100) です。パッチの無いサーバーは `status.args` から計算します。
  - 本体に `default_generation_settings` が無ければ、llama-server の `/props` とは見ません (200 でも)。`/props` に答えるサーバーは、思考の送り方が `chat_template_kwargs` と見なされます (行の `thinking_wire` が先)。
- **下ろす**: 普通の OpenAI 互換のサーバーには何も送りません (モデルは常駐のまま)。行が `router_mode` のときだけ、llama-server の router mode の `POST {root}/models/unload` を送ります。
- **載っているモデル (GPU のグループの調停)**: 行が `router_mode` のとき、AI-Router は 10 秒ごとに `GET {root}/models` の各モデルの `status` (`loaded`・`loading` は載っている) を読み、調停の表に反映します。載っているモデルは表に入り (再起動のあとや、AI-Router を通さずに読み込んだ場合も)、同じグループの別のモデルを呼ぶと下ろされます。`status` が無い (単体のサーバー)・答えない・`router_mode` でない行は、何も反映しません。大きさは言わないので、グループは 1 つずつ載せます。

  ```bash
  # 一覧: data[].status.value が loaded か loading ならメモリにある
  curl -s {root}/models
  # 下ろす (成功の状態だけ見る。本体は読まない)
  curl -s -X POST {root}/models/unload -H 'content-type: application/json' -d '{"model":"<id>"}'
  ```

  AI-Router の流れは、上の依頼の文面のとおりです (一覧を見る → 載っていれば 1 回送る → 1 秒おきに最大 30 回、一覧でそのモデルが `loaded`・`loading` でなくなるのを待つ)。`status` を持たない一覧は単体のサーバーで、何も送りません。`--no-models-autoload` のサーバーは、下ろしたあとの読み込みを AI-Router が送らないので、対象外です。

## 要求と応答

### 送る欄 (`POST {base}/chat/completions`)

| 欄 | 値 | いつ送るか |
| --- | --- | --- |
| `model` | 行の `model` | いつも |
| `messages` | 下の形 | いつも |
| `stream` | `true`・`false` | いつも |
| `stream_options` | `{"include_usage": true}` | `stream` が `true` のとき (OpenAI は要求しないと使用量を出さないため) |
| `tools` | OpenAI の形 `[{"type":"function","function":{name, description, parameters}}]` | 呼び手が渡したとき。そのまま渡す |
| `tool_choice` | `"required"`・`{"type":"function","function":{"name":...}}` | `tools` があり、呼び手が強いたとき (`auto`・`none` は欄にしない: `none` は道具を渡さない) |
| `temperature` | 数 | 行の値 (既定 0.2。空欄なら送らない)。呼び手の値が先 |
| `max_tokens`・`top_p`・`stop` | | 呼び手が指したとき |
| `response_format` | `{"type":"json_object"}`・`{"type":"json_schema","json_schema":{"name":(既定 "response"),"schema":...,"strict":...}}` | 呼び手が指したとき |
| `reasoning_effort` | `none`・`minimal`・`low`・`medium`・`high`・`xhigh` | 思考の指示 (次の節) |
| `chat_template_kwargs` | `{"enable_thinking": bool}` | 思考の指示 (次の節) |

### messages

```json
[
  {"role": "system", "content": "..."},
  {"role": "user", "content": [
    {"type": "text", "text": "この写真は何?"},
    {"type": "image_url", "image_url": {"url": "data:image/jpeg;base64,/9j/4AAQ..."}}
  ]},
  {"role": "assistant", "content": null, "tool_calls": [
    {"id": "call_1", "type": "function", "function": {"name": "get_weather", "arguments": "{\"city\":\"Tokyo\"}"}}
  ]},
  {"role": "tool", "tool_call_id": "call_1", "content": "{\"temp\": 18}"}
]
```

- 役割は `system`・`user`・`assistant`・`tool` です。AI-Router の呼び手が `developer` で送っても、AI-Router が `system` に読み替えます (呼び手の `content` の部品の並びも、文字列にしてから渡します)。
- 内容は文字列です。**画像のある `user` のメッセージだけ**、部品の並び (`text` の部品 1 つ (本文が空なら無し) と `image_url` の部品) にして送ります。
- 画像は `image_url` の `data:` URL だけです (mime は png・jpeg・gif・webp・bmp・tiff を先頭のバイトから決め、分からなければ jpeg)。外の URL を取りに行くことはありません。
- 道具の結果 (`tool`) は文字列だけです。結果に画像があるときは、`tool` のメッセージは文字列にして、**直後に** `user` のメッセージ (テキストの部品 1 つと画像の部品) を足します。
- `assistant` の `tool_calls[].function.arguments` は JSON の文字列にして送ります。道具の呼び出しだけで本文が空のときは `content` を `null` にします。

### 思考

行 (呼び手の指示と行の設定から決まる) に応じて、次のどちらかで送ります。**行の `thinking_wire`** が先で、無ければ `/props` に答えるサーバーは `chat_template_kwargs`、答えなければ `reasoning_effort` です。

| 送り方 (`thinking_wire`) | 思考を頼む | 思考を切る | 深さ |
| --- | --- | --- | --- |
| `reasoning_effort` (既定。OpenAI・クラウド) | 深さがあれば `reasoning_effort: "<深さ>"`、深さが無ければ何も送らない | `reasoning_effort: "none"` | `minimal`・`low`・`medium`・`high`・`xhigh` |
| `chat_template_kwargs` (llama-server・vLLM) | `chat_template_kwargs: {"enable_thinking": true}` | `{"enable_thinking": false}` | 深さは送れない |

- 何も指示が無いとき (思考の欄を送らない行) は、どちらも送りません。
- サーバーが思考の欄を 4xx で断り、メッセージに `think`・`reasoning`・`effort` のどれかを含めると、AI-Router は同じ要求をその欄なしで 1 回だけ送り直し、**その行には、AI-Router を再起動するまで思考の欄を送りません**。深さを断られたときは、その深さを送らず (行の既定の深さがあればそれで) 送り直します。思考の欄を知らないサーバーは、無視するか、メッセージにこれらの語を入れて断ってください。
- 返事の思考は、非ストリームの `message.reasoning_content` (無ければ `reasoning`)、ストリームの `delta.reasoning_content` (無ければ `delta.reasoning`) から読みます。

R1 (`admin-redesign-benchmark-multimodel-2026-11-16.md` の段) が、思考の送り方を増やす予定です (llama-server が実際に読む `thinking_budget_tokens` と `chat_template_kwargs` の `reasoning_effort`、router mode のモデルごとの `GET {root}/props?model=<id>` と、根の `/props` の `role: "router"`)。2026-11-16 のコミット済みの実装にはまだ無く、入ったときにこの節を直します。

### 応答の読み方

**非ストリーム**: JSON の本体を 16 MiB まで読みます。

| 読む欄 | 使い道 |
| --- | --- |
| `choices[0].message.content` | 本文 (文字列、または `text` を持つ部品の並びを連結) |
| `choices[0].message.reasoning_content` (無ければ `reasoning`) | 思考 |
| `choices[0].message.tool_calls[]` | 道具の呼び出し。`id` (無ければ AI-Router が作る)・`function.name` (空なら捨てる)・`function.arguments` (JSON の文字列。オブジェクトでもよい。読めない文字列は `{"_raw": "..."}` として渡す) |
| `choices[0].finish_reason` | 終わり方 |
| `usage.prompt_tokens`・`usage.completion_tokens` | 使用量 |
| `timings` | llama-server の速度 (任意) |
| `error` | 本体にあれば失敗として扱う |

`finish_reason` は、`stop`→普通の終わり・`length`→長さで切れた・`tool_calls` (`function_call`)→道具・`content_filter`→断った、と読みます。呼び手が止めた・言わなかったときは、道具の呼び出しがあれば `tool_calls`、無ければ `stop` です。

**ストリーム** (`stream: true`): Server-Sent Events です。

```text
data: {"choices":[{"index":0,"delta":{"role":"assistant"},"finish_reason":null}]}

data: {"choices":[{"index":0,"delta":{"content":"Hello "},"finish_reason":null}]}

data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"get_weather","arguments":""}}]},"finish_reason":null}]}

data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"city\":\"Tokyo\"}"}}]},"finish_reason":null}]}

data: {"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}

data: {"choices":[],"usage":{"prompt_tokens":5,"completion_tokens":3}}

data: [DONE]
```

- `data:` の行を集め、空行で 1 つの出来事にします。`:` で始まる行・`event:`・`id:`・`retry:` は読み飛ばします。`data:` の無い `{` で始まる行も、JSON として読みます。壊れた JSON は読み飛ばします (ターンを止めません)。
- 読む欄は、`delta.content`・`delta.reasoning_content` (無ければ `delta.reasoning`)・`delta.tool_calls[]`・`choices[0].finish_reason`・`usage`・`timings`。
- 道具の呼び出しの断片は、**`index` ごとに**つなぎます (`index` が無いサーバー (Gemini) は、届いた順に別の呼び出しとして数えます)。`id` と `function.name` は最初の断片だけでかまいません (毎回全部の名前を送るサーバーでも崩れません)。`arguments` の断片は連結して JSON として読みます。
- 使用量は、最後の `choices` が空の chunk の `usage` (`stream_options.include_usage` に応えるもの)。
- ストリームの途中の `{"error": ...}` は失敗です。1 つの行は 8 MiB まで、全体で 32 MiB まで、1 つの出来事は `data:` の行 1,024 本までで、超えると失敗です。
- 呼び手が切れたら、AI-Router は接続を閉じます。サーバーは、閉じられたら生成を止めてください。

### 誤り

`2xx` 以外の応答は、本体を 64 KiB まで読んで、1 行の説明にします。

```json
{"error": {"message": "The model `nope` does not exist.", "type": "invalid_request_error", "code": "model_not_found"}}
```

- `error.message` を読みます (`error` が文字列でも、トップの `message`・`detail` でもよい。JSON でなければ本文の先頭 400 字)。
- 状態ごとの添え書き: `401`・`403` はキーの誤り、`404` で `model` と `not found`・`does not exist`・`unknown model` などを含めば「モデルが無い」、`404` で含まなければ「道が無い (URL に `/v1` が必要)」、`429` は呼び出しの制限。

## ジョブの流れ

無し。1 回の要求で返し (ストリームでも 1 つの要求)、ジョブにしません。

## エラー

上の「誤り」のとおりです。呼び手には、行が失敗した `502 upstream_error` などとして伝わります ([../ai-router.md](../ai-router.md#エラー))。

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| 1 回の呼び出し (非ストリームの全体・ストリームの全体) | 600 秒 |
| 非ストリームの本体 | 16 MiB |
| ストリームの全体 | 32 MiB (1 つの行は 8 MiB) |
| `GET {base}/models`・状態の本体 | 1 MiB |
| 死活の巡回 | 2 秒 (15 秒ごと) |
| `GET {root}/props` | 5 秒 |
| `GET {root}/health` | 3 秒 |
| router mode の `GET {root}/models` | 10 秒 (最大 30 回・1 秒おき) |
| router mode の `POST {root}/models/unload` | 60 秒 (1 回) |
| 行の枠 (`max_parallel`) | 既定 1 (同時に送る数。管理者が上げる) |

## 最小の模擬サーバーと curl での確かめ

Python の標準ライブラリだけの模擬 (非ストリーム・ストリーム・道具の呼び出し・`GET /models`・`GET /props`)。`python3 mock_openai.py` で `127.0.0.1:8090` に立ちます。

```python
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

MODEL = "mock-model"
KEY = ""  # 空でなければ Authorization: Bearer <KEY> を要求する


class Handler(BaseHTTPRequestHandler):
    def reply(self, code, body):
        data = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def refused(self):
        if KEY and self.headers.get("Authorization") != "Bearer " + KEY:
            self.reply(401, {"error": {"message": "Invalid API Key", "type": "invalid_request_error"}})
            return True
        return False

    def do_GET(self):
        if self.refused():
            return
        if self.path == "/v1/models":
            self.reply(200, {"object": "list", "data": [{"id": MODEL, "object": "model"}]})
        elif self.path == "/props":  # llama-server の真似 (任意)
            self.reply(200, {"default_generation_settings": {"n_ctx": 8192}, "modalities": {"vision": False}})
        else:
            self.reply(404, {"error": {"message": "not found"}})

    def do_POST(self):
        if self.refused():
            return
        body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))))
        if self.path != "/v1/chat/completions":
            return self.reply(404, {"error": {"message": "not found"}})
        if body.get("model") != MODEL:
            return self.reply(404, {"error": {"message": "The model `%s` does not exist." % body.get("model")}})
        usage = {"prompt_tokens": 5, "completion_tokens": 3, "total_tokens": 8}
        if body.get("tools"):  # ツールがあれば、最初のツールを呼ぶ
            name = body["tools"][0]["function"]["name"]
            call = {"id": "call_1", "type": "function", "function": {"name": name, "arguments": "{\"city\":\"Tokyo\"}"}}
            message = {"role": "assistant", "content": None, "tool_calls": [call]}
            finish = "tool_calls"
        else:
            message = {"role": "assistant", "content": "Hello from the mock."}
            finish = "stop"
        if not body.get("stream"):
            return self.reply(200, {"id": "chatcmpl-1", "object": "chat.completion", "model": MODEL,
                                    "choices": [{"index": 0, "message": message, "finish_reason": finish}], "usage": usage})
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        self.end_headers()

        def send(chunk):
            self.wfile.write(("data: " + json.dumps(chunk) + "\n\n").encode())
            self.wfile.flush()

        def chunk(delta, finish=None):
            return {"id": "chatcmpl-1", "object": "chat.completion.chunk", "model": MODEL,
                    "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}

        send(chunk({"role": "assistant"}))
        if message.get("tool_calls"):
            call = message["tool_calls"][0]
            send(chunk({"tool_calls": [{"index": 0, "id": call["id"], "type": "function",
                                        "function": {"name": call["function"]["name"], "arguments": ""}}]}))
            send(chunk({"tool_calls": [{"index": 0, "function": {"arguments": call["function"]["arguments"]}}]}))
        else:
            for piece in ["Hello ", "from the mock."]:
                send(chunk({"content": piece}))
        send(chunk({}, finish))
        if (body.get("stream_options") or {}).get("include_usage"):
            send({"id": "chatcmpl-1", "object": "chat.completion.chunk", "model": MODEL, "choices": [], "usage": usage})
        self.wfile.write(b"data: [DONE]\n\n")


ThreadingHTTPServer(("127.0.0.1", 8090), Handler).serve_forever()
```

確かめる (別の端末で。期待する応答つき):

```bash
# 1. 一覧 → 200 {"object": "list", "data": [{"id": "mock-model", "object": "model"}]}
curl -s http://127.0.0.1:8090/v1/models

# 2. 非ストリーム → 200。choices[0].message.content が "Hello from the mock."、finish_reason が "stop"
curl -s http://127.0.0.1:8090/v1/chat/completions -H 'content-type: application/json' \
  -d '{"model":"mock-model","messages":[{"role":"user","content":"hi"}]}'

# 3. ストリーム → data: の行が続き、最後に usage だけの chunk と data: [DONE]
curl -sN http://127.0.0.1:8090/v1/chat/completions -H 'content-type: application/json' \
  -d '{"model":"mock-model","stream":true,"stream_options":{"include_usage":true},"messages":[{"role":"user","content":"hi"}]}'

# 4. 道具 → finish_reason が "tool_calls"、tool_calls[0].function.name が "get_weather"
curl -s http://127.0.0.1:8090/v1/chat/completions -H 'content-type: application/json' \
  -d '{"model":"mock-model","tools":[{"type":"function","function":{"name":"get_weather","parameters":{"type":"object"}}}],"messages":[{"role":"user","content":"hi"}]}'

# 5. 知らないモデル → 404 で error.message に "does not exist"
curl -s -w '\n%{http_code}\n' http://127.0.0.1:8090/v1/chat/completions -d '{"model":"nope","messages":[]}'
```

キーを確かめる場合は、模擬の `KEY` に値を入れ、`-H 'Authorization: Bearer <値>'` を付けます (付けないと 401 で、AI-Router の行は `down` になり、理由に `HTTP 401 Unauthorized` が出ます)。

## 管理画面で足す

[README.md](README.md#管理画面で行を足す) の手順で、`service` に `openai` を選びます。

| 欄 | 意味 |
| --- | --- |
| `url` | `/v1` までを含む根 (`http://127.0.0.1:8090/v1`) |
| `model` | `GET /models` の `data[].id` の 1 つ。1 行 1 モデル |
| `group` | GPU のグループ。既定は `cloud` (クラウド)。この機械の llama-server なら GPU のグループ名 |
| `api_key` | サーバーがキーを求めるときだけ |
| `label` | 画面の名前。空なら `モデル @ グループ` |
| `temperature` | 文字列。空にすると送らない。既定 `0.2` |
| `context_length` | 窓 (トークン)。書けばサーバーの値より先。空ならサーバーの値 ([状態と下ろす](#状態と下ろす)の「行の事実」) |
| `images` | 画像を取るか。書けばサーバーの値より先。空ならサーバーの値 |
| `thinking`・`thinking_level`・`thinking_levels`・`thinking_wire` | 思考の設定 (`thinking_wire` は `reasoning_effort` か `chat_template_kwargs`) |
| `router_mode` | `true` なら llama-server の router mode として、GPU のグループを渡すときに `POST /models/unload` を送る。`true` の行は、同じグループに他のサービスを置ける (`false` か無しの行は、グループを 1 つで使う) |
| `max_parallel` | 同時に受ける呼び出しの数 (既定 1) |

## 出どころ

- `apps/backend-rs/llm-wire/src/openai_compat.rs` (`build_chat_body`・`convert_messages`・`apply_thinking`・`StreamAccumulator`・`parse_non_stream`・`error_text`・`llama_server_props`・`llama_server_health`・`unload_router_model`)。
- `apps/backend-rs/llm-wire/src/llm.rs` (`LlmServer::probe`・`release_model`・`read_facts`・`send_chat`)・`llm_call.rs` (呼び出しの欄の表)。
- `apps/backend-rs/core/src/ai_service_client/mock_llama_router.rs` (router mode の模擬)・`apps/backend-rs/core/src/ai_backends.rs` (行の欄)。
- 方針の記録: [../AI/prs/new-backends-l1-2026-11-15.md](../AI/prs/new-backends-l1-2026-11-15.md) (llama.cpp のアンロード)。

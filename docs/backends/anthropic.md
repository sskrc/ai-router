# anthropic: Anthropic の Messages API のサーバー

種類 `anthropic` (family `llm`、用途: 文章)。**公開された標準の API** (Anthropic の Messages API、`POST /v1/messages`) を話すサーバーを、この種類の行にできます。Anthropic 自身 (`https://api.anthropic.com`) か、同じ API を話すゲートウェイ・互換サーバーです。AI-Router が実際に送る欄・読む欄を書きます。行の URL の例は `https://api.anthropic.com`。GPU のグループの既定は `cloud` です。

共通の前提 (つなぎ方・認証・タイムアウト・管理画面での足し方) は [README.md](README.md) にあります。この種類は `/api/ai/*` の共通の約束を**使いません**。

## 実装依頼のプロンプト

次の文面をそのまま AI エージェントに渡せます。

```text
あなたは、Anthropic の Messages API (POST /v1/messages) と互換のサーバーを実装する (または、Anthropic 互換のゲートウェイを AI-Router につなぐ設定を作る)。AI-Router は、LLM を呼ぶ側として次の API を呼ぶ。新しい独自の API は作らず、Anthropic の Messages API の仕様に従うこと。

# つなぎ方
- AI-Router の「行」の URL は根 (例 https://api.anthropic.com。末尾に /v1 が付いていてもよい)。道は常に {根}/v1/... になる。以下の {根} はこの URL から末尾の / と /v1 を除いたもの。
- HTTP の JSON。AI-Router はリダイレクトを辿らない (3xx は誤り)。
- 全部の要求に「anthropic-version: 2023-06-01」を付ける。行にキーがあれば「x-api-key: <キー>」も付ける (Authorization: Bearer ではない)。キーが空なら x-api-key は付けない。合わない要求は 401 で断る。
- 特定の機能 (途中の system メッセージの clear_at) のときだけ「anthropic-beta: mid-conversation-system-clear-at-2026-08-21」が付く。

# 必ず実装する道
1. POST {根}/v1/messages  チャット。非ストリームとストリームの両方。
2. GET {根}/v1/models  死活の巡回 (15 秒ごと・2 秒の待ち)。2xx で JSON {"data":[{"id":"..."}],...} を返す。2xx 以外 (401 を含む) は「down」になる。data の件数だけ読む。
3. (任意だが推奨) GET {根}/v1/models/{モデル}  {"id":"...","max_input_tokens":200000,"capabilities":{"image_input":{"supported":true}}}。AI-Router は max_input_tokens を窓、capabilities.image_input.supported を「画像を取るか」として読む (5 秒の待ち、結果は 1 分覚える)。無い・404 なら、行の欄 (context_length・images) が使われる。id が無い本体は無いものとして扱う。

# POST {根}/v1/messages: AI-Router が送る欄
{
  "model": "<行の model>",
  "max_tokens": 16384,   (必須。呼び手が指さなければ 16384)
  "messages": [...],     (user と assistant が交互)
  "system": "<文字列>",  (system の発言を空行 (2 つの改行) でつないだもの。あるときだけ)
  "stream": true,        (ストリームのときだけ。非ストリームでは送らない)
  "tools": [{"name":"...","description":"...","input_schema":{"type":"object",...}}],   (あるときだけ)
  "tool_choice": {"type":"any"} または {"type":"tool","name":"..."},   (tools があり、呼び手が強いたときだけ)
  "stop_sequences": ["..."],   (呼び手が指したときだけ)
  "thinking": {"type":"adaptive","display":"summarized"} または {"type":"disabled"} または {"type":"between_tools"},   (思考の指示。あるときだけ)
  "output_config": {"effort":"low"|"medium"|"high"|"xhigh"|"max", "format":{"type":"json_schema","schema":{...}}}   (深さ・構造化出力。あるときだけ)
}
temperature と top_p は送らない (現在のモデルは 400 で断るため)。知らない欄は無視するか 4xx で断る。thinking・output_config・effort を断るときは、メッセージにその語 (thinking / effort) を入れる (AI-Router は、think・reasoning・effort の語を含む 4xx を見ると、その欄を外して 1 回だけ送り直し、その行にはもう送らない。ただし signature の語を含む 4xx は思考の欄の拒否と見ない)。

# messages の形 (content は部品 (ブロック) の並び)
- user: [{"type":"text","text":"..."},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"<base64>"}}]。画像は base64 だけ。
- assistant: [{"type":"text","text":"..."},{"type":"tool_use","id":"toolu_1","name":"get_weather","input":{"city":"Tokyo"}}]。思考のあった返事は、返ってきたブロックが、署名を付けたまま戻ってくる: {"type":"thinking","thinking":"...","signature":"..."}・{"type":"redacted_thinking",...}。サーバーが署名を確かめるなら、その確かめに通る形で返すこと。
- ツールの結果は user のメッセージの中の {"type":"tool_result","tool_use_id":"toolu_1","content":"<文字列>"} (画像があるときは content が [{"type":"text",...},{"type":"image",...}])。tool_result は、その user のメッセージの先頭に並ぶ。id は [A-Za-z0-9_-] だけ。
- 同じ役割が続く発言は、1 つのメッセージにまとめて送る (交互になる)。
- 途中の system: 本家の API (https://api.anthropic.com) で、Anthropic の文書が挙げるモデルの行だけ、{"role":"system","content":"<文字列>"} を会話の途中に置き、turn-scoped のものには "clear_at":"next_user_message" を付けて送る (そのとき anthropic-beta ヘッダが付く)。ほかの行は、system の発言を最上位の system の文字列に足して送り、途中の system は送らない。

# 非ストリームの応答 (200)
{"id":"msg_1","type":"message","role":"assistant","model":"...","content":[{"type":"text","text":"..."},{"type":"thinking","thinking":"...","signature":"..."},{"type":"tool_use","id":"toolu_1","name":"...","input":{...}}],"stop_reason":"end_turn","usage":{"input_tokens":5,"output_tokens":3}}
- AI-Router が読むのは content の text (連結して本文)・thinking (思考)・tool_use (id・name・input。name が空なら捨てる)、stop_reason、usage (prompt = input_tokens + cache_creation_input_tokens + cache_read_input_tokens、completion = output_tokens)。
- stop_reason: end_turn・stop_sequence・tool_use・max_tokens (model_context_window_exceeded も長さ)・refusal。pause_turn などは何も言わない扱い。
- 200 でも本体が {"type":"error","error":{...}} なら失敗として扱う。本体は 16 MiB まで。

# ストリームの応答 (stream が true)
Content-Type: text/event-stream。AI-Router は「data: <JSON>」の行だけを読む (event: の行は読み飛ばす。JSON の type が出来事の種類)。順序:
  message_start (message.usage.input_tokens など)
  content_block_start (index・content_block: {"type":"text"|"thinking"|"redacted_thinking"|"tool_use",...})
  content_block_delta (index・delta: {"type":"text_delta","text":"..."} / {"type":"thinking_delta","thinking":"..."} / {"type":"signature_delta","signature":"..."} / {"type":"input_json_delta","partial_json":"..."})
  content_block_stop
  message_delta (delta.stop_reason・usage.output_tokens)
  message_stop
- ping と、知らない type の出来事は読み飛ばす (知らない type は、AI-Router が自分の呼び手へそのまま渡す)。
- ストリーム途中の誤りは {"type":"error","error":{"type":"...","message":"..."}} の出来事。
- input_json_delta の partial_json は、同じ index の分を連結して 1 つの JSON のオブジェクトにする。
- 1 つの行は 8 MiB まで、全体は 32 MiB まで。

# 誤りの形
2xx でない応答の本体は {"type":"error","error":{"type":"...","message":"..."}}。AI-Router は error.message を読む。401/403 はキーの誤り、404 は「モデルが無い、または URL が Anthropic の API でない」、429 は呼び出しの制限、529 は過負荷 (あとでやり直し)。

# 確かめ方 (curl)
curl -s -H 'anthropic-version: 2023-06-01' -H 'x-api-key: <キー>' {根}/v1/models
curl -s -H 'anthropic-version: 2023-06-01' -H 'x-api-key: <キー>' -H 'content-type: application/json' {根}/v1/messages -d '{"model":"<モデル>","max_tokens":100,"messages":[{"role":"user","content":[{"type":"text","text":"hi"}]}]}'
curl -sN -H 'anthropic-version: 2023-06-01' -H 'x-api-key: <キー>' -H 'content-type: application/json' {根}/v1/messages -d '{"model":"<モデル>","max_tokens":100,"stream":true,"messages":[{"role":"user","content":[{"type":"text","text":"hi"}]}]}'
どれも 200 で上の形を返すこと。ストリームは message_start で始まり message_stop で終わること。
```

## 概要

AI-Router の `anthropic` の行 1 つは、サーバー 1 つの**モデル 1 つ**です。行の `url` は根 (`https://api.anthropic.com`。末尾が `/v1` でもよい)、行の `model` は `claude-sonnet-5-5` のようなモデルの名前です。呼び手が `POST /v1/chat/completions` か `POST /v1/messages` で行 (か束) を指すと、AI-Router はその要求を、Messages API の形に読み替えてこのサーバーへ送ります ([../ai-router.md](../ai-router.md#post-v1chatcompletionspost-v1messages))。

- `temperature`・`top_p` は**送りません**。Anthropic の現在のモデルは 400 で断るので、呼び手が指しても読んだだけで捨てます (応答のヘッダ `X-AI-Ignored`)。行にも `temperature` の欄がありません。
- `max_tokens` は必須の欄なので、呼び手が指さなければ `16384` を送ります。
- AI-Router は呼び手のツールを動かしません。モデルの `tool_use` をそのまま呼び手に返します。

## エンドポイント

`{root}` は行の URL から末尾の `/` と `/v1` を除いたもの。道は常に `{root}/v1/...` です。

| 道 | 使い方 | いつ |
| --- | --- | --- |
| `POST {root}/v1/messages` | チャット (非ストリーム・ストリーム) | 呼び出しごと |
| `GET {root}/v1/models` | 死活・モデルの一覧 | 15 秒ごとの巡回 |
| `GET {root}/v1/models/{model}` | 窓と画像の事実 (任意) | 行の事実を読むとき (1 分覚える) |

下ろす道・ジョブの道はありません。

## 認証

[README.md](README.md#認証) のとおり、**`x-api-key: <行のキー>`** と **`anthropic-version: 2023-06-01`** を、全部の要求に付けます (`Authorization: Bearer` ではありません)。行にキーが無いときは、環境変数 `ANTHROPIC_API_KEY` を、キーのない `anthropic` の行が使います。キーが空なら `x-api-key` は付けません (`anthropic-version` は付けます)。

## 状態と下ろす

- **死活**: `GET {root}/v1/models` が 2xx なら `up` (本体の `data` の件数だけ読み、読めなくても `up`)。2xx 以外は `down` で、`HTTP 401 Unauthorized: ...` のように状態とサーバーの言葉が理由に出ます。
- **行の事実**: `GET {root}/v1/models/{model}` の `max_input_tokens` (窓。0 は無視)・`capabilities.image_input.supported` (画像)。本体に `id` が無い・404・接続の誤りは、事実が無いものとして行の欄 (`context_length`・`images`) を使います。この種類は思考を「いつも考える」(`always`) と見なします (切れるモデルは管理者が `toggle` にします)。
- **下ろす**: ありません。クラウド (か、モデルを常駐させるゲートウェイ) の行は、GPU のグループを渡すときも何も送りません。

## 要求と応答

### 送る欄 (`POST {root}/v1/messages`)

| 欄 | 値 | いつ送るか |
| --- | --- | --- |
| `model` | 行の `model` | いつも |
| `max_tokens` | 数 | いつも (既定 16384。呼び手が指せばその値) |
| `messages` | 下の形 | いつも |
| `system` | 文字列 | 発言があるとき。`system`・`developer` の発言を `\n\n` でつないだもの |
| `stream` | `true` | ストリームのときだけ |
| `tools` | `[{"name", "description", "input_schema"}]` | 呼び手が渡したとき。OpenAI の形 (`function.parameters`) は `input_schema` に直す (`type` が無ければ `"object"`) |
| `tool_choice` | `{"type":"any"}`・`{"type":"tool","name":...}` | `tools` があり、呼び手が強いたとき |
| `stop_sequences` | 文字列の並び | 呼び手が指したとき |
| `thinking` | 下の表 | 思考の指示があるとき |
| `output_config.effort` | `low`・`medium`・`high`・`xhigh`・`max` | 思考の深さがあるとき |
| `output_config.format` | `{"type":"json_schema","schema":...}` | 呼び手がスキーマを指したとき (`json_object` だけの指定は、行がコードで断る) |

ヘッダ: `anthropic-version`・`x-api-key` と、途中の `system` に `clear_at` があるときの `anthropic-beta: mid-conversation-system-clear-at-2026-08-21`。

### messages

```json
[
  {"role": "user", "content": [
    {"type": "text", "text": "この写真は何?"},
    {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": "/9j/4AAQ..."}}
  ]},
  {"role": "assistant", "content": [
    {"type": "thinking", "thinking": "...", "signature": "..."},
    {"type": "tool_use", "id": "toolu_1", "name": "get_weather", "input": {"city": "Tokyo"}}
  ]},
  {"role": "user", "content": [
    {"type": "tool_result", "tool_use_id": "toolu_1", "content": "{\"temp\": 18}"}
  ]}
]
```

- 役割は `user` と `assistant` が交互に並びます。同じ役割が続く発言は 1 つのメッセージにまとめます。
- 道具の結果は、答える `user` のメッセージの**先頭**の `tool_result` です (テキストの部品の前)。結果に画像があるときは、`content` が `[{"type":"text",...},{"type":"image",...}]` になります。呼び出しの id (`tool_use_id`) は `[A-Za-z0-9_-]` だけにして送ります。
- 画像は base64 の `image` ブロックだけです (mime は先頭のバイトから決めます)。
- 思考のあった返事 (`assistant`) は、返ってきたブロック (`thinking`・`redacted_thinking`・`text`・`tool_use`) を、署名ごとそのまま送り返します。署名は、作られたときの `tools` と行に結び付くので、ツールの一覧が変わったとき・別の行が受けるときは、思考のブロックを外して (本文と `tool_use` だけ) 送ります。
- 途中の `system` ([../ai-router.md](../ai-router.md#post-v1chatcompletionspost-v1messages) の「途中の `system`」): 本家の API (`https://api.anthropic.com`) で、Anthropic の文書が挙げるモデルの行だけ、`{"role": "system", "content": "..."}` を会話の位置のまま送ります (turn-scoped は `"clear_at": "next_user_message"` つき)。ほかの行 (互換のサーバー・ゲートウェイ・ほかのモデル) は、最上位の `system` の文字列に足して送ります (どのサーバーも受けます)。

### 思考

| 指示 | 送る欄 |
| --- | --- |
| 頼む (深さなし) | `"thinking": {"type": "adaptive", "display": "summarized"}` |
| 頼む (深さあり) | 上に加えて `"output_config": {"effort": "<深さ>"}` |
| 切る (既定。`thinking_wire` が `disabled`) | `"thinking": {"type": "disabled"}` |
| 切る (行の `thinking_wire` が `between_tools`) | `"thinking": {"type": "between_tools"}` |
| 何も指示が無い | 何も送らない |

- `display: "summarized"` は、思考の要約を見せるための指定です (無いと、現在のモデルは思考を空で返します)。
- サーバーが 4xx で断り、メッセージに `think`・`reasoning`・`effort` のどれかを含む (`signature` を含まない) と、AI-Router は欄を外して 1 回だけ送り直し、その行には AI-Router を再起動するまで送りません。深さだけ断られたときは、その深さを送りません。
- 返事の思考は、非ストリームの `thinking` ブロック、ストリームの `thinking_delta` から読みます。

### 応答の読み方

**非ストリーム**: JSON の本体を 16 MiB まで読みます。

| 読む欄 | 使い道 |
| --- | --- |
| `content[]` の `text` | 本文 (連結) |
| `content[]` の `thinking` | 思考 |
| `content[]` の `tool_use` (`id`・`name`・`input`) | 道具の呼び出し (`name` が空なら捨てる。`input` がオブジェクトでなければ `{}`) |
| `content[]` の `thinking`・`redacted_thinking` を含むとき | 返事のブロック全体を、次の要求に署名ごと返すために覚える |
| `stop_reason` | 終わり方 |
| `usage` | `prompt_tokens` = `input_tokens` + `cache_creation_input_tokens` + `cache_read_input_tokens`、`completion_tokens` = `output_tokens` |
| `type: "error"` | 200 でも失敗 |

`stop_reason` の読み: `end_turn`→普通の終わり・`stop_sequence`→止め文字・`tool_use`→道具・`max_tokens` (`model_context_window_exceeded`)→長さで切れた・`refusal`→断った。`pause_turn` などは何も言わない扱いです。

**ストリーム**: Server-Sent Events です。`data:` の行の JSON だけを読み、その `type` で分けます (`event:` の行は読みません)。

```text
event: message_start
data: {"type":"message_start","message":{"id":"msg_1","role":"assistant","content":[],"usage":{"input_tokens":5,"output_tokens":1}}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hello "}}

event: content_block_stop
data: {"type":"content_block_stop","index":0}

event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":3}}

event: message_stop
data: {"type":"message_stop"}
```

- `message_start` の `message.usage` (入力の数) を、返事より先に読みます。`message_delta` の `usage.output_tokens` が出力の数です (`message_delta` の `usage` に入力の数があれば、`message_start` で 0 だったときの補いにします)。
- `content_block_start` で、`text`・`thinking`・`redacted_thinking`・`tool_use` のブロックを始めます。`content_block_delta` の `text_delta`・`thinking_delta`・`signature_delta`・`input_json_delta` (`partial_json`) を、同じ `index` に足します。`partial_json` は連結して 1 つの JSON のオブジェクトとして読みます。
- `ping`・`content_block_stop` は読み飛ばします。知らない `type` は読まずに、AI-Router が呼び手へそのまま渡します。
- `{"type": "error", "error": {...}}` の出来事は失敗です。1 つの行は 8 MiB まで、全体は 32 MiB までです。

### 誤り

```json
{"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}
```

`error.message` を読みます。状態ごとの添え書き: `401`・`403` はキーの誤り、`404` は「モデルが無い・または URL が Anthropic の API でない」、`429` は呼び出しの制限、`529` は過負荷 (あとでやり直し)。強いる `tool_choice` (`any`・`tool`) を断るモデルがありますが、AI-Router は断らずに送り、サーバーの 400 は呼び手に `502 upstream_error` で返ります。

## ジョブの流れ

無し。1 回の要求で返し (ストリームでも 1 つの要求)、ジョブにしません。

## エラー

上の「誤り」のとおりです。呼び手には `502 upstream_error` などとして伝わります ([../ai-router.md](../ai-router.md#エラー))。

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| 1 回の呼び出し | 600 秒 |
| 非ストリームの本体 | 16 MiB |
| ストリームの全体 | 32 MiB (1 つの行は 8 MiB) |
| `GET /v1/models` の本体 | 1 MiB |
| 死活の巡回 | 2 秒 (15 秒ごと) |
| `GET /v1/models/{model}` | 5 秒 (本体は 16 MiB まで) |
| 行の枠 (`max_parallel`) | 既定 1 |

## 最小の模擬サーバーと curl での確かめ

Python の標準ライブラリだけの模擬 (非ストリーム・ストリーム・道具の呼び出し・モデルの一覧と詳細)。`python3 mock_anthropic.py` で `127.0.0.1:8091` に立ちます。

```python
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

MODEL = "mock-claude"
KEY = ""  # 空でなければ x-api-key を要求する


class Handler(BaseHTTPRequestHandler):
    def reply(self, code, body):
        data = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def error(self, code, kind, message):
        self.reply(code, {"type": "error", "error": {"type": kind, "message": message}})

    def refused(self):
        if KEY and self.headers.get("x-api-key") != KEY:
            self.error(401, "authentication_error", "invalid x-api-key")
            return True
        if not self.headers.get("anthropic-version"):
            self.error(400, "invalid_request_error", "anthropic-version header is required")
            return True
        return False

    def do_GET(self):
        if self.refused():
            return
        info = {"type": "model", "id": MODEL, "display_name": "Mock", "max_input_tokens": 200000,
                "capabilities": {"image_input": {"supported": False}}}
        if self.path.rstrip("/") == "/v1/models":
            self.reply(200, {"data": [info], "has_more": False, "first_id": MODEL, "last_id": MODEL})
        elif self.path == "/v1/models/" + MODEL:
            self.reply(200, info)
        else:
            self.error(404, "not_found_error", "not found")

    def do_POST(self):
        if self.refused():
            return
        body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))))
        if self.path != "/v1/messages":
            return self.error(404, "not_found_error", "not found")
        if body.get("model") != MODEL:
            return self.error(404, "not_found_error", "model: %s" % body.get("model"))
        if "max_tokens" not in body:
            return self.error(400, "invalid_request_error", "max_tokens: Field required")
        usage = {"input_tokens": 5, "output_tokens": 3}
        if body.get("tools"):
            blocks = [{"type": "tool_use", "id": "toolu_1", "name": body["tools"][0]["name"], "input": {"city": "Tokyo"}}]
            stop = "tool_use"
        else:
            blocks = [{"type": "text", "text": "Hello from the mock."}]
            stop = "end_turn"
        message = {"id": "msg_1", "type": "message", "role": "assistant", "model": MODEL, "content": blocks,
                   "stop_reason": stop, "stop_sequence": None, "usage": usage}
        if not body.get("stream"):
            return self.reply(200, message)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        self.end_headers()

        def send(kind, data):
            data["type"] = kind
            self.wfile.write(("event: %s\ndata: %s\n\n" % (kind, json.dumps(data))).encode())
            self.wfile.flush()

        send("message_start", {"message": dict(message, content=[], stop_reason=None, usage={"input_tokens": 5, "output_tokens": 1})})
        block = blocks[0]
        if block["type"] == "text":
            send("content_block_start", {"index": 0, "content_block": {"type": "text", "text": ""}})
            for piece in ["Hello ", "from the mock."]:
                send("content_block_delta", {"index": 0, "delta": {"type": "text_delta", "text": piece}})
        else:
            send("content_block_start", {"index": 0, "content_block": {"type": "tool_use", "id": block["id"], "name": block["name"], "input": {}}})
            send("content_block_delta", {"index": 0, "delta": {"type": "input_json_delta", "partial_json": json.dumps(block["input"])}})
        send("content_block_stop", {"index": 0})
        send("message_delta", {"delta": {"stop_reason": stop, "stop_sequence": None}, "usage": {"output_tokens": 3}})
        send("message_stop", {})


ThreadingHTTPServer(("127.0.0.1", 8091), Handler).serve_forever()
```

確かめる (別の端末で。期待する応答つき):

```bash
H='-H anthropic-version:2023-06-01 -H content-type:application/json'

# 1. 一覧 → 200 {"data": [{"id": "mock-claude", ...}], ...}
curl -s $H http://127.0.0.1:8091/v1/models

# 2. 詳細 → 200 {"id": "mock-claude", "max_input_tokens": 200000, "capabilities": {...}}
curl -s $H http://127.0.0.1:8091/v1/models/mock-claude

# 3. 非ストリーム → 200。content[0].text が "Hello from the mock."、stop_reason が "end_turn"
curl -s $H http://127.0.0.1:8091/v1/messages \
  -d '{"model":"mock-claude","max_tokens":100,"messages":[{"role":"user","content":[{"type":"text","text":"hi"}]}]}'

# 4. ストリーム → message_start から message_stop までの出来事
curl -sN $H http://127.0.0.1:8091/v1/messages \
  -d '{"model":"mock-claude","max_tokens":100,"stream":true,"messages":[{"role":"user","content":[{"type":"text","text":"hi"}]}]}'

# 5. 道具 → content[0].type が "tool_use"、stop_reason が "tool_use"
curl -s $H http://127.0.0.1:8091/v1/messages \
  -d '{"model":"mock-claude","max_tokens":100,"tools":[{"name":"get_weather","input_schema":{"type":"object"}}],"messages":[{"role":"user","content":"hi"}]}'

# 6. anthropic-version が無い → 400 {"type":"error","error":{"type":"invalid_request_error",...}}
curl -s http://127.0.0.1:8091/v1/models
```

キーを確かめる場合は、模擬の `KEY` に値を入れ、`-H x-api-key:<値>` を付けます (付けないと 401 で、AI-Router の行は `down` になります)。

## 管理画面で足す

[README.md](README.md#管理画面で行を足す) の手順で、`service` に `anthropic` を選びます。

| 欄 | 意味 |
| --- | --- |
| `url` | 根 (`https://api.anthropic.com`)。末尾の `/v1` はあってもなくてもよい |
| `model` | モデルの名前。1 行 1 モデル |
| `group` | GPU のグループ。既定は `cloud` |
| `api_key` | `x-api-key` で送るキー。環境変数 `ANTHROPIC_API_KEY` でも足せる |
| `label` | 画面の名前。空なら `モデル @ グループ` |
| `context_length` | 窓 (トークン)。無ければモデルの `max_input_tokens` |
| `images` | 画像を取るか。`GET /v1/models/{model}` が答えないときだけ |
| `thinking`・`thinking_level`・`thinking_levels`・`thinking_wire` | 思考の設定 (`thinking_wire` は `disabled` か `between_tools`。思考を切る形) |
| `max_parallel` | 同時に受ける呼び出しの数 (既定 1) |

`temperature` の欄は、この種類にはありません。

## 出どころ

- `apps/backend-rs/llm-wire/src/anthropic_compat.rs` (`build_chat_body_as`・`convert_messages_as`・`convert_tools_with`・`apply_thinking`・`StreamAccumulator`・`parse_non_stream`・`send_message`・`model_info`・`error_text`)。
- `apps/backend-rs/llm-wire/src/llm.rs` (`LlmServer::probe`・`read_facts`・`send_chat`)・`llm_call.rs` (呼び出しの欄の表)。
- `apps/backend-rs/core/src/ai_backends.rs` (行の欄)。
- 方針の記録: [../AI/prs/thinking-levels-all-2026-10-24.md](../AI/prs/thinking-levels-all-2026-10-24.md)。

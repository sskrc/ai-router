# ollama: Ollama のサーバー

種類 `ollama` (family `llm`、用途: 文章)。**公開された標準の API** (Ollama のネイティブ API、`/api/chat` など) を話すサーバーです。Ollama 本体のほか、同じ道を話す互換サーバーも行にできます (OpenAI 互換の口は使いません。そちらは [openai.md](openai.md))。AI-Router が実際に送る欄・読む欄と、モデルの取得 (`/api/pull`)・下ろす操作を書きます。行の URL の例は `http://127.0.0.1:11434`。GPU のグループの既定は `gpu1` で、この機械の Ollama は AI-Router のセットアップが入れて起こします (ポートは `OLLAMA_HOST`)。

共通の前提 (つなぎ方・認証・タイムアウト・管理画面での足し方) は [README.md](README.md) にあります。この種類は `/api/ai/*` の共通の約束を**使いません**。

## 実装依頼のプロンプト

次の文面をそのまま AI エージェントに渡せます。

```text
あなたは、Ollama のネイティブ API と互換のサーバーを実装する (または、Ollama を AI-Router につなぐ設定を作る)。AI-Router は、LLM を呼ぶ側として次の API を呼ぶ。Ollama の API の仕様に従うこと。

# つなぎ方
- AI-Router の「行」の URL は根 (例 http://127.0.0.1:11434。末尾の / は付いても付かなくてもよい)。以下の {根} はこの URL。
- HTTP の JSON。ストリームは NDJSON (1 行 1 つの JSON)。AI-Router はリダイレクトを辿らない (3xx は誤り)。
- 認証: Ollama 自身は鍵を取らない。行にキーがあれば、全部の要求に「Authorization: Bearer <キー>」を付ける (前に置いたゲートウェイのため)。キーが空なら何も付けない。

# 実装する道
1. GET {根}/api/version  死活の巡回 (15 秒ごと・2 秒の待ち)。2xx で {"version":"0.12.0"} を返す。2xx 以外は「down」。巡回は、続けて GET {根}/api/ps も呼ぶ。
2. GET {根}/api/ps  メモリにあるモデル。{"models":[{"name":"gemma4:e4b","size_vram":4000000000}]}。name と size_vram (GPU のメモリのバイト数。無くてもよい) を読む。
3. POST {根}/api/show  {"model":"<名前>","verbose":false}。そのモデルの事実。モデルが無ければ 404 (または、本体の error に model と not found / does not exist / pull it / try pulling を含む)。読む欄: capabilities (文字列の並び。"vision"・"thinking"・"tools" を含むか)・projector_info (空でないオブジェクトがあれば画像を取る)・model_info の「*.context_length」の最大の値 (モデル自身の窓)。20 秒の待ち、結果は 1 分覚える。
4. POST {根}/api/chat  チャット。ストリームと非ストリームの両方 (下)。
5. 任意 (モデルの取得を AI-Router にさせるなら): POST {根}/api/pull  {"model":"<名前>","stream":true}。NDJSON で {"status":"pulling manifest"}・{"status":"pulling sha256:...","digest":"...","total":N,"completed":M}・最後に {"status":"success"}。途中の誤りは {"error":"..."} の行 (200 のまま)。

# POST {根}/api/chat: AI-Router が送る欄
{
  "model": "<行の model>",
  "messages": [...],
  "stream": true または false,
  "options": {"num_ctx": 8192, "temperature": 0.2, "num_predict": 1024, "top_p": 0.9, "stop": ["..."]},   (num_ctx はいつも。ほかは行の値・呼び手が指したときだけ)
  "tools": [{"type":"function","function":{"name":"...","description":"...","parameters":{...}}}],   (あるときだけ)
  "format": "json" または {JSON スキーマ},   (呼び手が構造化出力を指したときだけ)
  "think": true または false または "low"|"medium"|"high"   (思考の指示。あるときだけ)
}
keep_alive は普通の呼び出しでは送らない。tool_choice は送らない (Ollama は強いられない。強いる要求は AI-Router が呼び手に 400 で断る)。

# messages の形
- role は system・user・assistant・tool。content は文字列。
- 画像: user のメッセージに "images": ["<base64>", ...] (data: URL でなく、base64 だけ)。
- assistant の道具の呼び出し: {"role":"assistant","content":"","tool_calls":[{"id":"call_1","function":{"name":"get_weather","arguments":{"city":"Tokyo"}}}]} (arguments は JSON のオブジェクト)。
- 道具の結果: {"role":"tool","tool_call_id":"call_1","tool_name":"get_weather","content":"<文字列>"}。

# 応答
- 非ストリーム (stream が false): 200 の JSON 1 つ。{"model":"...","message":{"role":"assistant","content":"...","thinking":"(思考。あれば)","tool_calls":[{"function":{"name":"...","arguments":{...}}}]},"done":true,"done_reason":"stop","prompt_eval_count":5,"eval_count":3}
- ストリーム (stream が true): 1 行 1 JSON。途中の行は {"message":{"content":"断片","thinking":"断片","tool_calls":[...]},"done":false}。最後の行は "done":true と done_reason・prompt_eval_count・eval_count を持つ。
- AI-Router が読むのは message.content・message.thinking・message.tool_calls (function.name・function.arguments がオブジェクトまたは JSON の文字列、id は無ければ AI-Router が作る)・done・done_reason (stop・length・load・unload など。stop と length だけ意味を持つ)・prompt_eval_count (入力のトークン)・eval_count (出力のトークン)。
- 誤りは 2xx 以外で {"error":"メッセージ"}。モデルが無いときは 404 (または error に model と not found などの語)。そのとき AI-Router は POST /api/pull でモデルを取り、1 回だけ送り直す。
- 非ストリームの本体は 16 MiB まで、ストリームは全体で 32 MiB まで (1 行は 8 MiB まで)。

# モデルを下ろす
POST {根}/api/chat {"model":"<名前>","messages":[],"keep_alive":0,"stream":false} を、GPU のグループを別のモデルに渡すときに送る (成功の状態だけ見る)。AI-Router は、その前後に GET {根}/api/ps を読み、モデルの name が一覧に無くなるまで、1 秒おきに最大 30 回繰り返す (名前の ":latest" は付いても付かなくても同じモデルと見る)。

# 確かめ方 (curl)
curl -s {根}/api/version
curl -s {根}/api/show -d '{"model":"<モデル>"}'
curl -sN {根}/api/chat -d '{"model":"<モデル>","stream":true,"messages":[{"role":"user","content":"hi"}]}'
curl -s {根}/api/ps
curl -s {根}/api/chat -d '{"model":"<モデル>","messages":[],"keep_alive":0,"stream":false}'
curl -s {根}/api/ps
最後の /api/ps で、モデルが一覧から消えていること。
```

## 概要

AI-Router の `ollama` の行 1 つは、サーバー 1 つの**モデル 1 つ**です。行の `url` は根、行の `model` は Ollama のモデルの名前 (`gemma4:e4b`) です。呼び手が `POST /v1/chat/completions` か `POST /v1/messages` で行 (か束) を指すと、AI-Router はその要求を、Ollama の `POST /api/chat` の形に読み替えて送ります ([../ai-router.md](../ai-router.md#post-v1chatcompletionspost-v1messages))。

- モデルが無いとき、AI-Router は **取得 (`POST /api/pull`) まで引き受けます** (呼び出しの前に `/api/show` で見て、無ければ取り、取り終えてから呼びます)。
- 窓 (`num_ctx`) は、呼び出しごとに同じ値で頼みます (違う値で頼むとモデルが読み直されるため)。行の `context_length` があればそれ、無ければモデル自身の窓を `AI_OLLAMA_NUM_CTX_MIN`〜`AI_OLLAMA_NUM_CTX_MAX` (既定 8192〜32768) に収めた値 (モデルが言わなければ上限)。
- 下ろせる種類です (GPU のグループを別のモデルに渡すときに下ろします)。

## エンドポイント

| 道 | 使い方 | いつ |
| --- | --- | --- |
| `GET /api/version` | 死活 | 15 秒ごとの巡回 |
| `GET /api/ps` | メモリにあるモデル (名前・GPU のメモリ) | 巡回・下ろす前後・読み込みの待ち |
| `POST /api/show` | モデルの事実 (画像・思考・道具・窓)・モデルの有無 | 呼び出しの前 (1 分覚える) |
| `POST /api/chat` | チャット・下ろす | 呼び出しごと |
| `POST /api/pull` | モデルの取得 | `/api/show` や `/api/chat` が「モデルが無い」と答えたとき |

## 認証

Ollama 自身は鍵を取りません。行にキーがあれば、全部の要求に `Authorization: Bearer <キー>` を付けます ([README.md](README.md#認証))。前に置いたゲートウェイ (AI ノードの入口) のための欄で、Ollama 本体は読みません。この系統には、環境変数の補いがありません (キーは行の欄だけ)。

## 状態と下ろす

- **死活**: `GET /api/version` が 2xx なら `up` (本体の `version` を画面に出します。読めなくても `up`)。2xx 以外は `down` で、状態とサーバーの言葉が理由に出ます。続けて `GET /api/ps` を読み、メモリにあるモデルを巡回の結果に載せます (読めなくても `up`)。
- **モデルの有無**: `POST /api/show` が `404`、または本体の `error` に `model` と `not found`・`does not exist`・`pull it`・`try pulling` のどれかを含めば、「モデルが無い」と見ます。巡回の事実の読み取りはモデルを取りません (巡回が取得を始めないため)。呼び出しのときだけ取ります。
- **取得の流れ**: `POST /api/pull {"model": ..., "stream": true}` を送り、NDJSON の行を読みます。接続は 30 秒で諦め、次の行が来ない時間は 300 秒まで待ちます (全体の上限は無い: 進んでいるかぎり終わるまで待ちます)。`{"status": "success"}` で成功、`{"error": ...}` の行は失敗、成功が来ないまま閉じたら失敗です。画面には `total`・`completed` (バイト) から進み具合を出します。
- **読み込み中**: Ollama の行の「読み込み済みか」は、`GET /api/ps` の `name` に行のモデルがあるか (`:latest` の有無は同じとして比べる) です。
- **下ろす**: `POST /api/chat {"model": ..., "messages": [], "keep_alive": 0, "stream": false}` を送り (60 秒の待ち)、`GET /api/ps` (10 秒の待ち) で一覧から消えたか確かめます。消えるまで 1 秒おきに最大 30 回繰り返します。消えなければログに残して先へ進みます。

## 要求と応答

### 送る欄 (`POST /api/chat`)

| 欄 | 値 | いつ送るか |
| --- | --- | --- |
| `model` | 行の `model` | いつも |
| `messages` | 下の形 | いつも (`wire_blocks` という欄は取り除きます) |
| `stream` | `true`・`false` | いつも |
| `options.num_ctx` | 数 | いつも (上の窓の決め方) |
| `options.temperature` | 数 | 行の値 (既定 0.2。空欄なら送らない)。呼び手の値が先 |
| `options.num_predict` | 数 | 呼び手が `max_tokens` を指したとき |
| `options.top_p`・`options.stop` | | 呼び手が指したとき |
| `tools` | OpenAI の形 `[{"type":"function","function":{name, description, parameters}}]` | 呼び手が渡したとき。そのまま渡す |
| `format` | `"json"` (`json_object`)・スキーマ (`json_schema` のスキーマそのもの) | 呼び手が構造化出力を指したとき |
| `think` | `true`・`false`・`"low"`・`"medium"`・`"high"` | 思考の指示があるとき |

`tool_choice` は送りません (Ollama には強いる道が無く、`required`・名指しは AI-Router が呼び手へ `400` で断ります)。

### messages

```json
[
  {"role": "system", "content": "..."},
  {"role": "user", "content": "この写真は何?", "images": ["/9j/4AAQ..."]},
  {"role": "assistant", "content": "", "tool_calls": [
    {"id": "call_1", "function": {"name": "get_weather", "arguments": {"city": "Tokyo"}}}
  ]},
  {"role": "tool", "tool_call_id": "call_1", "tool_name": "get_weather", "content": "{\"temp\": 18}"}
]
```

- 役割は `system`・`user`・`assistant`・`tool`。内容は文字列です。
- 画像は `user` のメッセージの `images` に、base64 だけ (`data:` URL ではない) を並べます。
- `assistant` の `tool_calls[].function.arguments` は JSON のオブジェクトで送ります (OpenAI 互換の口と違い、文字列にしません)。
- 道具の結果は `tool` のメッセージで、`tool_name` (呼び出しの名前) を添えます。

### 思考

| 指示 | 送る欄 |
| --- | --- |
| 頼む (深さなし) | `"think": true` |
| 頼む (深さあり) | `"think": "low"`・`"medium"`・`"high"` |
| 切る | `"think": false` |
| 何も指示が無い | 送らない |

- 思考を持つモデルは、`/api/show` の `capabilities` に `thinking` を含みます (含めば「切り替えられる」、含まなければ「思考なし」と見ます)。
- サーバーが 4xx で断り、メッセージに `think`・`reasoning`・`effort` のどれかを含むと、AI-Router は `think` を外して 1 回だけ送り直し、その行には AI-Router を再起動するまで送りません。深さだけ断られたときは、その深さを送りません。
- 返事の思考は、`message.thinking` から読みます。

### モデルの事実 (`POST /api/show`)

```json
{
  "capabilities": ["completion", "tools", "thinking", "vision"],
  "projector_info": {"clip.vision.image_size": 896},
  "model_info": {"gemma3.context_length": 131072}
}
```

| 読む欄 | 使い道 |
| --- | --- |
| `capabilities` に `vision`、`projector_info` が空でない、`details` の同じ欄、`model_info` のキーか値に `projector`・`vision` を含む | 画像を取るか |
| `capabilities` に `thinking` | 思考を切り替えられるか |
| `capabilities` に `tools` (`capabilities` の並びが無ければ分からない扱い) | 道具を呼べるか |
| `model_info` の `*.context_length` (複数なら最大) | モデル自身の窓 |

### 応答の読み方

**非ストリーム**: JSON 1 つ (16 MiB まで)。`message.content`・`message.thinking`・`message.tool_calls[]`・`done_reason`・`prompt_eval_count`・`eval_count` を読みます。道具の呼び出しは、`function.name` (空なら捨てる)・`function.arguments` (オブジェクト、または JSON の文字列)・`id` (無ければ AI-Router が作る)。

**ストリーム**: NDJSON。1 行 1 つの JSON を読み、読めない行は読み飛ばします。

```text
{"model":"gemma4:e4b","message":{"role":"assistant","content":"Hello "},"done":false}
{"model":"gemma4:e4b","message":{"role":"assistant","content":"from the mock."},"done":false}
{"model":"gemma4:e4b","message":{"role":"assistant","content":""},"done":true,"done_reason":"stop","prompt_eval_count":5,"eval_count":3}
```

- `message.thinking` の断片は思考として、`message.content` の断片は本文として流します。`message.tool_calls` は届いた分を集めます (Ollama は呼び出しを丸ごと 1 回で渡します)。
- `done: true` の行で終わります (使用量と `done_reason` をその行から読みます)。`done` が来ないまま閉じたときは、最後の行から使用量を読みます。
- 使用量は `prompt_eval_count` (入力)・`eval_count` (出力) で、窓は呼び出しの `num_ctx` を使います。
- `done_reason`: `stop`→普通の終わり・`length`→長さで切れた。`load`・`unload` などは何も言わない扱いです。
- 1 つの行は 8 MiB まで、全体は 32 MiB までで、超えると失敗です。

### 誤り

```json
{"error": "model 'nope' not found"}
```

`{"error": "..."}` の文字列を読みます (JSON でなければ本文)。2xx 以外は `HTTP <状態>: <メッセージ>` として呼び手に伝わります。

## ジョブの流れ

無し。1 回の要求で返し、ジョブにしません (取得 `POST /api/pull` だけが長い NDJSON の流れです)。

## エラー

上の「誤り」のとおりです。呼び手には `502 upstream_error` などとして伝わります ([../ai-router.md](../ai-router.md#エラー))。

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| 1 回の呼び出し | 600 秒 |
| 非ストリームの本体 | 16 MiB |
| ストリームの全体 | 32 MiB (1 つの行は 8 MiB) |
| `GET /api/version`・`/api/ps` の本体 | 1 MiB |
| 死活の巡回 | 2 秒 (15 秒ごと) |
| `POST /api/show` | 20 秒 (結果は 1 分覚える) |
| `POST /api/pull` | 接続 30 秒・行の間 300 秒・全体の上限なし。進み具合の 1 行は 64 KiB まで |
| 下ろす | `/api/chat` 60 秒・`/api/ps` 10 秒・最大 30 回 (1 秒おき) |
| 行の枠 (`max_parallel`) | 既定 1 |

## 最小の模擬サーバーと curl での確かめ

Python の標準ライブラリだけの模擬 (版・メモリにあるモデル・モデルの事実・チャット (ストリーム・非ストリーム・道具)・下ろす・取得)。`python3 mock_ollama.py` で `127.0.0.1:11500` に立ちます。

```python
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

MODEL = "mock:latest"
loaded = set()  # /api/ps に出るモデル


class Handler(BaseHTTPRequestHandler):
    def reply(self, code, body):
        data = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path == "/api/version":
            self.reply(200, {"version": "0.12.0"})
        elif self.path == "/api/ps":
            self.reply(200, {"models": [{"name": m, "size_vram": 4_000_000_000} for m in sorted(loaded)]})
        else:
            self.reply(404, {"error": "not found"})

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"{}")
        model = body.get("model", "")
        if self.path == "/api/show":
            if model not in (MODEL, "mock"):
                return self.reply(404, {"error": "model '%s' not found" % model})
            return self.reply(200, {"capabilities": ["completion", "tools", "thinking"],
                                    "model_info": {"mock.context_length": 8192}})
        if self.path == "/api/pull":  # 任意。無いモデルを AI-Router が取りに来る
            self.send_response(200)
            self.send_header("Content-Type", "application/x-ndjson")
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.write(b'{"status":"pulling manifest"}\n{"status":"success"}\n')
            return
        if self.path != "/api/chat":
            return self.reply(404, {"error": "not found"})
        if model not in (MODEL, "mock"):
            return self.reply(404, {"error": "model '%s' not found" % model})
        if body.get("keep_alive") == 0:  # 下ろす
            loaded.discard(model)
            return self.reply(200, {"model": model, "done": True, "done_reason": "unload", "message": {"role": "assistant", "content": ""}})
        loaded.add(model)
        if body.get("tools"):
            message = {"role": "assistant", "content": "",
                       "tool_calls": [{"function": {"name": body["tools"][0]["function"]["name"], "arguments": {"city": "Tokyo"}}}]}
        else:
            message = {"role": "assistant", "content": "Hello from the mock."}
        tail = {"model": model, "done": True, "done_reason": "stop", "prompt_eval_count": 5, "eval_count": 3}
        if not body.get("stream", True):
            return self.reply(200, dict(tail, message=message))
        self.send_response(200)
        self.send_header("Content-Type", "application/x-ndjson")
        self.send_header("Connection", "close")
        self.end_headers()
        if message.get("tool_calls"):
            lines = [{"model": model, "done": False, "message": message}]
        else:
            lines = [{"model": model, "done": False, "message": {"role": "assistant", "content": piece}}
                     for piece in ["Hello ", "from the mock."]]
        lines.append(dict(tail, message={"role": "assistant", "content": ""}))
        for line in lines:
            self.wfile.write((json.dumps(line) + "\n").encode())
            self.wfile.flush()


ThreadingHTTPServer(("127.0.0.1", 11500), Handler).serve_forever()
```

確かめる (別の端末で。期待する応答つき):

```bash
# 1. 版 → 200 {"version": "0.12.0"}
curl -s http://127.0.0.1:11500/api/version

# 2. 事実 → 200。capabilities に tools と thinking、model_info に context_length
curl -s http://127.0.0.1:11500/api/show -d '{"model":"mock:latest"}'

# 3. ストリーム → 1 行 1 JSON。最後の行が "done": true で prompt_eval_count・eval_count を持つ
curl -sN http://127.0.0.1:11500/api/chat -d '{"model":"mock:latest","stream":true,"messages":[{"role":"user","content":"hi"}]}'

# 4. 非ストリーム → 200。message.content が "Hello from the mock."
curl -s http://127.0.0.1:11500/api/chat -d '{"model":"mock:latest","stream":false,"messages":[{"role":"user","content":"hi"}]}'

# 5. メモリにあるモデル → {"models": [{"name": "mock:latest", "size_vram": 4000000000}]}
curl -s http://127.0.0.1:11500/api/ps

# 6. 下ろす → 200。そのあと /api/ps が {"models": []}
curl -s http://127.0.0.1:11500/api/chat -d '{"model":"mock:latest","messages":[],"keep_alive":0,"stream":false}'
curl -s http://127.0.0.1:11500/api/ps

# 7. 道具 → message.tool_calls[0].function.name が "get_weather"、arguments がオブジェクト
curl -s http://127.0.0.1:11500/api/chat -d '{"model":"mock","stream":false,"tools":[{"type":"function","function":{"name":"get_weather","parameters":{"type":"object"}}}],"messages":[{"role":"user","content":"hi"}]}'

# 8. 無いモデル → 404 {"error": "model 'nope' not found"} (AI-Router はここで取得を始める)
curl -s -w '\n%{http_code}\n' http://127.0.0.1:11500/api/chat -d '{"model":"nope","messages":[]}'
```

## 管理画面で足す

[README.md](README.md#管理画面で行を足す) の手順で、`service` に `ollama` を選びます。

| 欄 | 意味 |
| --- | --- |
| `url` | 根 (`http://127.0.0.1:11434`) |
| `model` | Ollama のモデルの名前。1 行 1 モデル。サーバーに無ければ AI-Router が取る |
| `group` | GPU のグループ。既定は `gpu1` |
| `api_key` | 前のゲートウェイが求めるときだけ |
| `label` | 画面の名前。空なら `モデル @ グループ` |
| `temperature` | 文字列。空にすると送らない。既定 `0.2` |
| `context_length` | `num_ctx` として頼む窓 (トークン) |
| `thinking`・`thinking_level`・`thinking_levels` | 思考の設定 (思考の送り方は 1 つなので `thinking_wire` はありません) |
| `max_parallel` | 同時に受ける呼び出しの数 (既定 1) |

画像を取るかは、`/api/show` が答えるので、この種類には `images` の欄がありません。

## 出どころ

- `apps/backend-rs/llm-wire/src/ollama.rs` (`Ollama::chat`・`chat_stream`・`show`・`ps`・`unload`・`unload_and_wait`・`pull`・`supports_images`・`supports_thinking`・`supports_tools`・`context_length`・`apply_thinking`・`is_missing_model`)。
- `apps/backend-rs/llm-wire/src/llm.rs` (`LlmServer::probe`・`read_facts`・`send_chat`・`read_ollama_reply`・`ollama_usage`・`ollama_tool_call`)・`llm_call.rs` (呼び出しの欄の表)。
- `apps/backend-rs/core/src/ai_backends.rs` (行の欄)。
- 方針の記録: [../AI/prs/ollama-pull-progress-in-chat-2026-09-20.md](../AI/prs/ollama-pull-progress-in-chat-2026-09-20.md) (取得の進み具合)。

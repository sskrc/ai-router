# kokoro: 読み上げ (AI サービスの約束)

文から音声 (WAV) を作るエンジンを、AI-Router の `kokoro` の行につなぐための仕様です。
種類 (kind) は `tts`、用途は「音」、**独自 API** (AI サービスの共通の約束 `/api/ai/*` の「1 回で返す要求」)、family は `tts`。行の URL の例は `http://127.0.0.1:8605`。

このリポジトリは、最初のエンジンとして Kokoro (hexgrad/Kokoro-82M) を AI-Router と同じ機械の ai-worker のモードで動かします (systemd のユニット `ai-kokoro`、ポート 8605、ループバックだけ)。通常は自作しません。この文書は、**同じ約束で話す別のエンジンに替える人**のためのものです。同じ機械の中の実装の見本は `apps/ai-worker/tts_worker.py` と `main.py` の `_tts_routes` です。

VOICEVOX・COEIROINK のラッパーは、同じ `tts` の仕事を別の約束 (エンジン自身の API) で受ける別の種類で、[tts-wrapper.md](tts-wrapper.md) です。呼び手の `POST /v1/audio/speech` は、どちらの種類の行でも同じです。

共通の部分 (つなぎ方・認証・状態・エラーの形) は [README.md](README.md) にあります。この文書は、`kokoro` (family `tts`) だけが求めることを書きます。

## 実装依頼のプロンプト

次の文面を、そのまま AI エージェントに渡せます。

```text
あなたは「読み上げ (TTS) エンジン」の HTTP サーバーを実装する。AI-Router (呼び出し側) は、次の API を呼ぶ。この文面だけで実装を始められる。

## 全体
- 読み上げはジョブにせず、1 回の要求で WAV を返す。1 文ごとに数百ミリ秒で返ること (最初の音が早く出ることが大事)。
- 認証: AI-Router が設定の「API キー」を持つ場合だけ、すべての要求に `Authorization: Bearer <鍵>` を付ける。合わなければ 401。鍵を持たない設定では何も付かない。
- リダイレクト (3xx) は返さない。JSON の応答は 1 MiB まで。
- 呼び出し元のファイルシステムを前提にしない。

## エンドポイント
| メソッド・パス | 内容 |
| --- | --- |
| GET /api/ai/status | 死活と状態。モデルを載せてはいけない。15 秒ごとに 2 秒の待ちで呼ばれる |
| GET /api/ai/voices | 声の一覧。AI-Router は、声の一覧と about の両方が取れて初めて、この行を読み上げに使える行として扱う |
| GET /api/ai/about | エンジンの名前・版・ライセンス・クレジット (必須。下) |
| POST /api/ai/speech | 読み上げ。WAV を返す |
| POST /api/ai/unload | モデルを下ろして GPU のメモリを空ける。200 {"status": "ok"}。下ろしていても成功。仕事の最中は 409 busy でもよい |
| POST /api/ai/load | モデルを載せる。200 {"status": "ok"} (AI-Router は呼ばないが約束として持つ) |

## GET /api/ai/status
  {"status": "ok", "loaded": true, "busy": false, "vram_bytes": null, "model": "my-model"}
loaded (bool、必須) と busy (bool) を入れる。vram_bytes (載っていて分かるときだけ整数、他は null) と model は任意。

## GET /api/ai/voices
  {"voices": [{"id": "jf_alpha", "name": "Alpha", "lang": "ja"}, {"id": "af_heart", "name": "Heart", "lang": "en"}]}
- id: 半角英数と _ . - の 1 から 64 字。name: 画面に出す名前 (64 字まで)。lang: 言語の主な札 (ja, en など。半角英数と - の 16 字まで)。
- 形に合わない声は AI-Router が捨てる。画面の声の選択と、吹き替えで使える言語は、この一覧から作られる。声を指定しない呼び手には、一覧の先頭の声が使われる。

## GET /api/ai/about
  {"engine": "kokoro", "version": "0.9.4", "model": "hexgrad/Kokoro-82M", "license": "Apache-2.0",
   "credits": [{"text": "Training data includes ... (CC BY 3.0)", "url": "https://..."}]}
- engine は必須 (64 字まで)。version・model・license は任意の文字列 (version は 64 字、model と license は 200 字まで)。
- credits は画面の「クレジット」にそのまま出す行。1 行 500 字まで、32 行まで。url は http:// か https:// で始まるものだけがリンクになる。無ければ空の配列。

## POST /api/ai/speech
リクエスト (JSON):
  {"text": "こんにちは。", "voice": "jf_alpha", "speed": 1.0, "lang": "ja"}
- text: 1 から 1000 字 (Unicode の文字の数)。長い文は AI-Router が文の終わりで区切って順に送る。
- voice: 声の一覧の id。lang: その声の lang。speed: 0.5 から 2.0。
応答: 200、Content-Type: audio/wav、PCM の WAV (先頭が RIFF....WAVE。16 bit、モノラル。標本化周波数はエンジンが決める)。32 MiB まで。
- 区切った文は 1 つずつ別の要求で送られ、返った WAV を AI-Router が 1 つに繋ぐ。**同じ要求の中の WAV は、すべて同じ形式 (PCM・同じ標本化周波数・チャンネル数・ビット数) にすること** (違うと繋げずに失敗にする)。
- 知らない声・その声と合わない言語は 422 unsupported。長すぎる文は 413 too_large。欄の形・範囲が違うのは 400 invalid_request。

## エラーの形
2xx 以外の本体は {"error": {"code": "unsupported", "message": "unknown voice: jf_beta"}}。message は 1000 字まで、サービスの場所 (URL・パス) は入れない。400 invalid_request / 401 unauthorized / 409 busy / 413 too_large / 422 unsupported / 500 failed。

## 守ること
- AI-Router は応答を信じない。WAV は Content-Type が audio/wav で先頭が RIFF....WAVE で、32 MiB 以下でなければ捨てる。
- 1 回の読み上げは 120 秒、声の一覧は 30 秒で打ち切られる。

## 確かめ方 (BASE=http://127.0.0.1:9000)
  curl -s $BASE/api/ai/status
  curl -s $BASE/api/ai/voices
  curl -s $BASE/api/ai/about
  curl -s -XPOST $BASE/api/ai/speech -H 'Content-Type: application/json' -d '{"text":"こんにちは。","voice":"jf_alpha","speed":1.0,"lang":"ja"}' -o s.wav ; file s.wav   -> RIFF ... WAVE audio ... 16 bit, mono
  curl -s -XPOST $BASE/api/ai/speech -d '{"text":"x","voice":"nobody","speed":1.0,"lang":"ja"}'   -> 422 {"error": {"code": "unsupported", ...}}
  curl -s -XPOST $BASE/api/ai/unload   -> {"status": "ok"}
```

## 概要

- 呼び手が `POST /v1/audio/speech` (OpenAI 互換: `input`・`voice`・`speed`・`model`・`response_format` は `wav` だけ) を送ると、AI-Router は `tts` の行を選び、GPU の順番を取ってから (最大 600 秒待つ)、声を決め、本文を文の終わりで 1,000 字以内に区切って 1 片ずつ `POST /api/ai/speech` に送り、返った WAV を 1 つに繋いで返します。
- 声は、呼び手が `voice` を言えばその id (声の一覧にあるものだけ。無ければ 400 `unknown_voice`)、言わなければ一覧の先頭です。`lang` は選んだ声の `lang` を送ります。
- 呼び手の本文は 4,096 字まで、`speed` は 0.5〜2.0 です (範囲外は呼び手に 400 を返し、エンジンへは届きません)。

## エンドポイント

| メソッド・パス | いつ呼ばれるか | 応答 |
| --- | --- | --- |
| `GET /api/ai/status` | 15 秒ごとの巡回 (待ち 2 秒)。GPU の予算の読み (待ち 3 秒、10 秒ごと) | 200 の JSON |
| `GET /api/ai/voices` | 読み上げのたび (待ち 30 秒)。巡回のたび (待ち 5 秒) | 200 `{"voices": [...]}` |
| `GET /api/ai/about` | 巡回のたび (待ち 5 秒)。声の一覧と一緒に聞き、**両方答えないと**行の「できること」が出ない | 200 |
| `POST /api/ai/speech` | 1 片ごと (待ち 120 秒) | 200 WAV |
| `POST /api/ai/unload` | 同じ GPU グループを別のモデルに渡すとき (待ち 120 秒) | 200。失敗は無視される |
| `POST /api/ai/load` | AI-Router は呼びません (実装を探した範囲) | 200 |

## 認証

[README.md](README.md#認証) のとおり、行の API キーがあれば `Authorization: Bearer <鍵>` を付けます (空なら付けない)。同じ機械の ai-worker のモードは鍵を確かめず、ループバックでだけ待ち受けます。別の機械のエンジンに替えるときは、エンジンの側で鍵を確かめ、行に同じ値を書いてください。`X-API-Key` を使うのは [tts-wrapper.md](tts-wrapper.md) の種類で、この種類は Bearer です。URL を私的アドレスに限る検査はありません。

## 状態と下ろす

- `GET /api/ai/status` の読み方は [image-gen.md](image-gen.md#状態と下ろす) と同じです (2xx で上がっている・`busy`・`loaded`・`vram_bytes`・`model`)。巡回はモデルを載せてはいけません。ai-worker のモードは、これに加えて `tts: {"engine", "device", "voices", "missing"}` を返します (AI-Router は読みません)。
- 下ろすのは `POST /api/ai/unload` です。この種類は「下ろせる」ので、同じ GPU グループに他のサービスを置けます。仕事の最中は `409 busy` でかまいません。
- モデルは最初の読み上げで載せてかまいません。アイドルが続いたら自分で下ろしてもよく、そのとき `status` が `loaded: false` を返します。

## 要求と応答

声の一覧:

```json
{ "voices": [{ "id": "jf_alpha", "name": "Alpha", "lang": "ja" }] }
```

読み上げ (`POST /api/ai/speech`、JSON):

```json
{ "text": "こんにちは。", "voice": "jf_alpha", "speed": 1.0, "lang": "ja" }
```

| 欄 | 範囲 |
| --- | --- |
| `text` | 1〜1,000 字 (Unicode の文字の数)。送る前に AI-Router も確かめる |
| `voice` | 声の一覧の `id` |
| `speed` | 0.5〜2.0 |
| `lang` | 選んだ声の一覧の `lang` |

応答は `200`、`Content-Type: audio/wav`、PCM の WAV です (16 bit・モノラルが普通。標本化周波数はエンジンが決めます。ai-worker の Kokoro は 24 kHz)。AI-Router が受けるのは、`Content-Type` が `audio/wav` (`audio/x-wav`・`audio/wave` も可) で、先頭が `RIFF....WAVE` で、32 MiB 以下のものだけです。片を繋ぐ段では、全部の片が PCM で、`fmt ` の 16 バイト (形式・チャンネル数・標本化周波数・バイト率・ブロック・ビット数) が最初の片と同じでなければなりません。

`about` の形と上限は上のプロンプトのとおりです ([README.md](README.md#about) にも共通の説明があります)。

## ジョブの流れ

無い (読み上げは 1 回の要求で返します)。長い文は AI-Router が片に区切って、順に (同時にではなく) 1 片ずつ送ります。最初の片は他の片と同じ待ち (120 秒) です。

## エラー

[README.md](README.md#エラーの形) の表のとおりです。この種類で使う code は `invalid_request` (400)・`unauthorized` (401)・`busy` (409)・`too_large` (413)・`unsupported` (422)・`failed` (500) です。AI-Router は、エンジンの応答の失敗を 1 行にして記録し、呼び手には `502 upstream_error` を返します。

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| JSON の応答 | 1 MiB まで |
| 読み上げの WAV 1 片 | 32 MiB まで |
| 1 片の文字数 | 1〜1,000 |
| 呼び手の本文 | 4,096 字まで (AI-Router が区切る) |
| `speed` | 0.5〜2.0 |
| 1 片の読み上げ | 120 秒 |
| 声の一覧 | 30 秒 (巡回では 5 秒) |
| `unload` | 120 秒 |
| `status` の巡回 | 15 秒おき、待ち 2 秒 |
| GPU の順番待ち (AI-Router の中) | 600 秒 |
| ai-worker のモードの要求の本文 | 64 KiB まで (超えると 413) |

## 最小の模擬サーバーと curl での確かめ

標準ライブラリだけの骨です (`python3 server.py 9000`)。文字数に比例した長さの無音の WAV (24 kHz・16 bit・モノラル) を返します (本物のエンジンは `speech` の中で合成します)。約束どおりの見本は実装の `mock.rs` の `speech` です。

```python
import io, json, sys, wave
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

KEY = None
VOICES = [{"id": "jf_alpha", "name": "Alpha", "lang": "ja"}, {"id": "af_heart", "name": "Heart", "lang": "en"}]
ABOUT = {"engine": "demo", "version": "1", "model": "demo", "license": "MIT",
         "credits": [{"text": "Demo voices", "url": "https://example.com/"}]}


def wav(chars):
    buf = io.BytesIO()
    with wave.open(buf, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(24000)
        w.writeframes(b"\x00\x00" * 2400 * chars)
    return buf.getvalue()


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send(self, status, body=b"", ctype="application/json"):
        if not isinstance(body, bytes):
            body = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def fail(self, status, code, message):
        self.send(status, {"error": {"code": code, "message": message}})

    def ok(self):
        if KEY is None or self.headers.get("Authorization") == f"Bearer {KEY}":
            return True
        self.fail(401, "unauthorized", "bad key")
        return False

    def do_GET(self):
        if not self.ok():
            return
        path = self.path.split("?")[0]
        if path == "/api/ai/status":
            return self.send(200, {"status": "ok", "loaded": True, "busy": False, "vram_bytes": None})
        if path == "/api/ai/voices":
            return self.send(200, {"voices": VOICES})
        if path == "/api/ai/about":
            return self.send(200, ABOUT)
        self.fail(404, "not_found", "no such route")

    def do_POST(self):
        if not self.ok():
            return
        path = self.path.split("?")[0]
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if path in ("/api/ai/load", "/api/ai/unload"):
            return self.send(200, {"status": "ok"})
        if path == "/api/ai/speech":
            try:
                req = json.loads(body)
                text, voice, speed, lang = req["text"], req["voice"], req["speed"], req["lang"]
                assert isinstance(text, str) and text and isinstance(speed, (int, float)) and 0.5 <= speed <= 2.0
            except Exception:
                return self.fail(400, "invalid_request", "bad fields")
            if len(text) > 1000:
                return self.fail(413, "too_large", "text must be at most 1000 characters")
            known = {v["id"]: v["lang"] for v in VOICES}
            if known.get(voice) != lang:
                return self.fail(422, "unsupported", f"unknown voice or language: {str(voice)[:64]}")
            return self.send(200, wav(len(text)), "audio/wav")
        self.fail(404, "not_found", "no such route")


ThreadingHTTPServer(("0.0.0.0", int(sys.argv[1])), Handler).serve_forever()
```

確かめ (`BASE=http://127.0.0.1:9000`)。

```sh
curl -s $BASE/api/ai/voices
# {"voices": [{"id": "jf_alpha", "name": "Alpha", "lang": "ja"}, {"id": "af_heart", "name": "Heart", "lang": "en"}]}
curl -s -XPOST $BASE/api/ai/speech -H 'Content-Type: application/json' \
  -d '{"text":"こんにちは。","voice":"jf_alpha","speed":1.0,"lang":"ja"}' -o s.wav && file s.wav
# s.wav: RIFF (little-endian) data, WAVE audio, Microsoft PCM, 16 bit, mono 24000 Hz
curl -s -w '\n%{http_code}\n' -XPOST $BASE/api/ai/speech \
  -d '{"text":"x","voice":"nobody","speed":1.0,"lang":"ja"}'
# {"error": {"code": "unsupported", "message": "unknown voice or language: nobody"}}  と 422
curl -s -XPOST $BASE/api/ai/unload
# {"status": "ok"}
```

そのあと AI-Router の管理画面で行を足し、`curl -H "Authorization: Bearer <トークン>" -d '{"input":"こんにちは。"}' <AI-Router>/v1/audio/speech -o out.wav` で通しを確かめます ([../ai-router.md](../ai-router.md#post-v1audiospeech))。

## 管理画面で足す

[README.md](README.md#管理画面で行を足す) の手順で、種類 `kokoro` の行を足します。

| 欄 | 内容 |
| --- | --- |
| 種類 (`service`) | `kokoro` (family `tts` の行。別のエンジンを同じ約束で話させるときも、この種類の行を使う) |
| URL | エンジンの URL (この機械の ai-worker は `http://127.0.0.1:8605`)。`/api/ai/...` の手前まで |
| API キー | エンジンが鍵を確かめるなら同じ値。空なら何も送らない |
| GPU グループ | エンジンの機械の名前。既定は `gpu1` |

この種類の行には、ほかの固有の欄はありません。

## 出どころ

- `apps/backend-rs/core/src/ai_service_client/heavy.rs` (`voices`・`speech`・`about`)・`speech.rs` (`SpeechEngine`)
- `apps/backend-rs/core/src/ai_service_client/mock.rs` (`voices`・`speech`・`about`、約束どおりの見本)
- `apps/backend-rs/router/src/audio_api.rs` (`speech`)・`speech_text.rs` (`pieces`・`join`)・`engine_info.rs`
- `apps/backend-rs/contract/src/engine.rs` (上限)・`core/src/ai_backends.rs` (行の欄)
- `apps/ai-worker/tts_worker.py` (`check_request`・`voices`・`ABOUT`)・`main.py` (`_tts_routes`)・`heavy_protocol.py` (実物の見本)
- `docs/ai-service-protocols.md`

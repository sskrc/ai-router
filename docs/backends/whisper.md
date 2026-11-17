# whisper: 文字起こし (Whisper)

種類 `whisper` (サービス名 `whisper`・系統 `whisper`)。用途の分類は「音」(録音・動画の音声を文字にする)。**AI-Router の独自の約束**で話す (標準 API ではない。呼び手に出す `POST /v1/audio/transcriptions` は OpenAI 互換だが、AI-Router が背後に求めるのは下の `/api/ai/*`)。行の URL の例は `http://127.0.0.1:8604`、ポートは 8604。この機械では Rust の `whisper_service` (ユニット `ai-whisper`) が whisper.cpp の `whisper-server` を子に持って動かす。別のエンジンに替える人は、この文書の約束で話すサーバーを用意し、行の URL をそちらへ向ける。

## 実装依頼のプロンプト

次の文面をそのまま AI エージェントに渡せる。

```text
あなたは、AI-Router の「whisper」行の向こうに置く文字起こしサーバーを実装する。AI-Router は次の HTTP API を呼ぶ。この文面だけで実装できる。

[前提]
- HTTP/1.1 のサーバー。JSON は UTF-8。AI-Router は redirect (3xx) をたどらず、HTTP プロキシも使わない。接続の時間切れは 5 秒。
- 認証: AI-Router の行に「API キー」があれば、その行の URL への要求すべてに `Authorization: Bearer <鍵>` を付ける。鍵が空なら認証のヘッダは何も付けない。鍵を確かめるなら、合わない要求は 401 で断る (本体は {"error": {"code": "unauthorized", "message": "..."}} が望ましい)。確かめなくてもよい (その場合はループバックか私的アドレスだけで待ち受け、ファイアウォールで AI-Router の機械だけを通す)。
- 呼び出し元のファイルシステムを前提にしない。パスを受け取って読んではいけない。要求の本文で受け取ったものだけを読む。

[エンドポイント]
1. GET /api/ai/status  -> 200 JSON。AI-Router は 15 秒ごとに 2 秒の時間切れで呼ぶ (死活の巡回)。
   {"status": "ok", "mode": "whisper", "loaded": false, "busy": false, "vram_bytes": null}
   - "status" は "ok"。"loaded" (bool) は必須: モデルがメモリにあるか。"busy" (bool、省いてよい): 文字起こしの最中なら true。"vram_bytes" (整数 または null、省いてよい): モデルが GPU のメモリを使っている量 (バイト)。載っていて分かるときだけ数、そうでなければ null。省くか null なら AI-Router はこのモデルを GPU に 1 つずつ載せる。
   - この要求でモデルを載せてはいけない (載せると、アイドルで下ろす仕組みが効かなくなる)。
   - 文字起こしの最中でも、2 秒以内に答える (推論の鍵を待たない)。
   - 本文は 1 MiB まで。
2. POST /api/ai/unload -> 200 {"status": "ok"}。モデルを下ろして GPU のメモリを空ける。載っていなくても成功する。AI-Router は別のモデルに GPU を譲るとき、120 秒の時間切れで送る。AI-Router は失敗しても先へ進む。文字起こしの最中なら、終わるのを待ってから下ろすか、409 {"error": {"code": "busy", ...}} で断ってよい。返ったとき、メモリは戻っていること。
3. POST /api/ai/load -> 200 {"status": "ok", "loaded": true, "busy": false}。モデルを前もって載せる。載っていれば何もしない。(今の AI-Router は送らない。実装は任意。最初の /api/ai/transcribe で載せればよい。)
4. POST /api/ai/transcribe  (multipart/form-data) -> 200 JSON (stream=true のときは text/event-stream)
   - 欄 `file` (ファイル) のほか、任意で `language` (言語コード)・`prompt` (初期プロンプト)・`stream` ("true" で SSE ストリーミング) を送ることがある。ほかの欄は読み捨てる。ファイル名は `audio.wav`・`audio.mp3`・`audio.mp4`・`audio.webm` のように `audio.<拡張子>` で、拡張子は容れ物の手がかり。
   - 本文は Content-Length が無く Transfer-Encoding: chunked のことがある (AI-Router は録音をストリームで送る)。両方読めること。大きい動画もありうるので、本文全体をメモリに積まず、一時ファイルに書く。
   - 録音は音声または動画の任意の容れ物 (WAV・FLAC・MP3・Ogg・AAC・AIFF・MP4/M4A・WebM・QuickTime ほか)。AI-Router は変換して送らない。サーバーの中で ffmpeg などで音声を取り出し、モデルの形 (whisper.cpp なら 16 kHz・モノラル) に直す (すでに 16 kHz・モノラル・16-bit PCM WAV なら変換を省いてよい)。呼び元に長さの上限は無い (1 時間の録音も来る)。
   - 応答 (200):
     {"text": "こんにちは 世界", "language": "ja", "provider": "whisper.cpp", "model": "large-v3-turbo", "device": "cuda",
      "chunks": [{"text": "こんにちは", "start": 0.0, "end": 1.5, "avg_logprob": -0.2, "no_speech_prob": 0.01}, {"text": "世界", "start": 1.5, "end": 3.0}], "warnings": []}
     - 必須は "text" (文字列) だけ。"language"・"provider"・"model"・"device" は文字列、"chunks" は {text, start, end, avg_logprob?, no_speech_prob?} の配列 (start・end は秒の小数)、"warnings" は文字列の配列。どれも省くと空の値になる。
     - AI-Router はこれを SRT・VTT・verbose_json の segments に直すので、時刻つきの区切り (chunks) を返すと字幕になる。区切りが無ければ空の配列。
   - `stream=true` のときは SSE (`event: delta` で `{"type":"delta","delta":"...","chunk":...}`、最後に `event: done` で `{"type":"done","result":<上の JSON>}`) を返す。SSE に未対応のサーバーが JSON を返した場合も、AI-Router 側で SSE に変換して呼び手へ返す。
   - `temperature`・単語ごとの時刻は、AI-Router が送らない (呼び手が書いても、AI-Router は読み捨てて、サーバーへは渡さない)。`language` が無いとき、サーバーは言語を自分で判定する。

[エラー]
- 2xx でない応答は AI-Router にとって失敗で、呼び手には 502 upstream_error になる (サーバーの言葉は呼び手に出ない)。本体は {"error": {"code": "...", "message": "..."}} (message は 1,000 字まで、URL やパスを入れない) が望ましい。コード: 400 invalid_request (欄 file が無い)・401 unauthorized・409 busy・500 failed・503 (モデルが設定されていない)。
- モデルが壊れたとき (同じ文を繰り返すだけの出力など) は、サーバーの中で立て直してから答えるとよい。

[時間切れ・上限]
- /api/ai/transcribe を AI-Router は最長 3,600 秒待つ。/api/ai/status は 2 秒。/api/ai/unload は 120 秒。
- AI-Router は 1 つの行に同時に 1 件しか送らない (行の枠は 1)。サーバーは複数来ても 1 件ずつ順に処理すればよい。
- 応答の JSON は 16 MiB まで (超えると失敗)。

[確かめ方]
  curl -s http://127.0.0.1:8604/api/ai/status
  curl -s -F file=@sample.wav http://127.0.0.1:8604/api/ai/transcribe
  curl -s -X POST http://127.0.0.1:8604/api/ai/unload
status が loaded false で始まり、transcribe の後に loaded true になり、unload の後に false に戻ること。
```

## 概要

AI-Router は文字起こしの要求 (呼び手の `POST /v1/audio/transcriptions`) を受けると、録音を一時ファイルに受け、行を選び、GPU の順番待ち (行のモデルの使用) を取ってから、行の URL へ `POST /api/ai/transcribe` を 1 回送る。1 回の要求で全文を返す (ジョブではない)。同じ録音 (中身のハッシュ) を同じトークンが同じ行で頼むと、AI-Router が前の結果を使うので、エンジンへは来ない。

このリポジトリの `whisper_service` は、`whisper-server` の子をモデルとして持ち、`unload` で子を殺してメモリが戻ったことを保証する。別のエンジンもこの形 (載せる・下ろすの意味が明確) に合わせると、GPU の共有が正しく働く。

## エンドポイント

| 要求 | 応答 | 意味 |
| --- | --- | --- |
| `GET /api/ai/status` | `200 {"status": "ok", "loaded": bool, "busy": bool?, "vram_bytes": int?, ...}` | 死活とモデルの状態。モデルを載せない |
| `POST /api/ai/unload` | `200 {"status": "ok"}` | モデルを下ろす |
| `POST /api/ai/load` | `200 {"status": "ok", "loaded": true, "busy": bool}` | モデルを載せる (今の AI-Router は送らない) |
| `POST /api/ai/transcribe` | `200 <文字起こし>` | multipart の `file` を文字にする |

`GET /api/ai/about` は無い (この種類では AI-Router は呼ばない)。`/health`・`/v1/models` も持たない。

## 認証

鍵は行の「API キー」で、あれば `Authorization: Bearer` で送られる ([README.md](README.md#認証))。このリポジトリの `whisper_service` は鍵を確かめず、ループバック (127.0.0.1) でだけ待ち受ける。別の機械のエンジンは、自分で確かめるか、ファイアウォールで AI-Router の機械だけを通す。

## 状態と下ろす

状態・読み込み・下ろすの共通の約束は [README.md](README.md#状態と読み込みと下ろす) にある。この種類での値:

- `status` の本文の例: `{"status": "ok", "mode": "whisper", "enabled": true, "loaded": false, "busy": false, "model": "ggml-large-v3-turbo.bin", "vram_bytes": null}`。AI-Router が読むのは `loaded`・`busy`・`vram_bytes` だけで、`mode`・`enabled`・`model` は参考 (`model` はモデルのファイル名で、同じ URL の行の同一性の手がかりに使う)。
- 本文が JSON で読めない 2xx は、AI-Router は「上がっている」とだけ見る。非 2xx と接続の失敗は「下がっている」で、`GET /v1/capabilities` の行の `state` は `down` になる。
- `unload`: `whisper_service` は、文字起こしの最中なら終わるのを待ってから子を止める (`409` では断らない)。返ったとき子のプロセスは無い。

## 要求と応答

要求 (AI-Router が送る形):

```text
POST /api/ai/transcribe HTTP/1.1
Content-Type: multipart/form-data; boundary=...
Transfer-Encoding: chunked
Authorization: Bearer <鍵>        (行に鍵があるときだけ)

--...
Content-Disposition: form-data; name="file"; filename="audio.mp4"

<録音のバイト列>
--...--
```

応答 (200):

```json
{
  "text": "こんにちは 世界",
  "language": "ja",
  "provider": "whisper.cpp",
  "model": "large-v3-turbo",
  "device": "cuda",
  "chunks": [
    { "text": "こんにちは", "start": 0.0, "end": 1.5 },
    { "text": "世界", "start": 1.5, "end": 3.0 }
  ],
  "warnings": []
}
```

- 読まれる欄は `text` (必須)・`language`・`provider`・`model`・`device`・`chunks[].text|start|end|avg_logprob|no_speech_prob`・`warnings`。これ以外の欄は読み捨てる。`chunks` の `start`・`end` は秒。
- AI-Router は応答を `response_format` に応じて作り直す: `json` は `{"text"}`、`text` は本文だけ、`srt`・`vtt` は `chunks` から字幕、`verbose_json` は `task`・`language`・`duration`・`text`・`segments[]` (`id`・`start`・`end`・`text`・`avg_logprob?`・`no_speech_prob?`)。`stream=true` のときは SSE (`transcript.text.delta` / `transcript.text.done`) で返す。呼び手の API は [../ai-router.md](../ai-router.md#ai-サービスの-api) にある。
- 参考: `whisper_service` は、whisper-server の応答が同じ句の繰り返しに崩れたとき (長い曲など) は子を殺して CLI で作り直す。別のエンジンでも、こうした崩れた出力をそのまま返さないほうがよい。

## ジョブの流れ

無い。文字起こしは 1 回の要求で返す。取り消し (呼び手が切れたとき) は、AI-Router が接続を切るだけで、エンジンへ `DELETE` などは送らない。接続が切れたら、エンジンは仕事を止めるのが望ましい。

## エラー

AI-Router は HTTP の状態だけで扱う (本体の形は読まない。ログに本体の先頭が残る)。共通のエラーの形は [README.md](README.md#エラーの形) にある。

| HTTP | 意味 |
| --- | --- |
| 400 | 欄 `file` が無い・multipart が壊れている |
| 401 | 鍵が違う (鍵を確かめるエンジンだけ) |
| 409 | `unload` が文字起こしの最中に来た (断る実装だけ) |
| 500 | エンジンの中の失敗 (`whisper_service` は本体が文字列) |
| 503 | モデルが設定されていない (`whisper_service` は `whisper model is not configured`) |

`whisper_service` は誤りの本体を JSON ではなく文字列で返す。AI-Router はどちらも読める (呼び手には `502 upstream_error` になり、本体は出ない)。

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| `transcribe` を待つ時間 | 3,600 秒 (AI-Router の側) |
| `status` の時間切れ | 2 秒 (死活の巡回は 15 秒ごと) |
| `unload` の時間切れ | 120 秒 |
| 接続の時間切れ | 5 秒 |
| 応答の JSON の上限 | 16 MiB (`status` は 1 MiB) |
| `whisper_service` の受ける本文 | 8 GiB まで |
| AI-Router が呼び手から受ける録音 | 設定 `[files] max_file_mb` まで ([../ai-router.md](../ai-router.md#ai-サービスの-api)) |
| 1 行に同時に送る数 | 1 |

## 最小の模擬サーバーと curl での確かめ

標準ライブラリだけの模擬 (文字起こしの中身は固定)。chunked の本文も読む。

```python
# AI-Router の whisper 行が話す約束の最小の模擬 (標準ライブラリだけ)。
# 実行: python3 whisper_mock.py   (127.0.0.1:8604)
import json
from email import message_from_bytes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

STATE = {"loaded": False}


class Handler(BaseHTTPRequestHandler):
    def send_json(self, status, body):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def read_body(self):
        # AI-Router は録音をストリームで送るので、Content-Length が無く
        # Transfer-Encoding: chunked のことがある。両方読めること。
        if self.headers.get("Transfer-Encoding", "").lower() == "chunked":
            body = b""
            while True:
                size = int(self.rfile.readline().split(b";")[0], 16)
                if size == 0:
                    self.rfile.readline()
                    return body
                body += self.rfile.read(size)
                self.rfile.readline()
        return self.rfile.read(int(self.headers.get("Content-Length", "0")))

    def do_GET(self):
        if self.path == "/api/ai/status":
            # 状態の問い合わせでモデルを載せてはいけない。
            self.send_json(200, {"status": "ok", "mode": "whisper", "loaded": STATE["loaded"], "busy": False, "vram_bytes": None})
        else:
            self.send_json(404, {"error": {"code": "not_found", "message": self.path}})

    def do_POST(self):
        body = self.read_body()
        if self.path == "/api/ai/load":
            STATE["loaded"] = True
            self.send_json(200, {"status": "ok", "loaded": True, "busy": False})
        elif self.path == "/api/ai/unload":
            STATE["loaded"] = False
            self.send_json(200, {"status": "ok"})
        elif self.path == "/api/ai/transcribe":
            message = message_from_bytes(b"Content-Type: " + self.headers.get("Content-Type", "").encode() + b"\r\n\r\n" + body)
            media = next((p.get_payload(decode=True) for p in message.walk() if p.get_param("name", header="content-disposition") == "file"), None)
            if media is None:
                self.send_json(400, {"error": {"code": "invalid_request", "message": "multipart field 'file' is required"}})
                return
            STATE["loaded"] = True  # 最初の要求でモデルを載せる
            self.send_json(200, {
                "text": "こんにちは 世界",
                "language": "ja",
                "provider": "mock",
                "model": "mock-whisper",
                "device": "cpu",
                "chunks": [{"text": "こんにちは", "start": 0.0, "end": 1.5}, {"text": "世界", "start": 1.5, "end": 3.0}],
                "warnings": [],
            })
        else:
            self.send_json(404, {"error": {"code": "not_found", "message": self.path}})


ThreadingHTTPServer(("127.0.0.1", 8604), Handler).serve_forever()
```

別の端末で:

```bash
curl -s http://127.0.0.1:8604/api/ai/status
printf 'RIFFxxxxWAVE' > sample.wav
curl -s -F file=@sample.wav http://127.0.0.1:8604/api/ai/transcribe
curl -s -H 'Transfer-Encoding: chunked' -F file=@sample.wav http://127.0.0.1:8604/api/ai/transcribe   # chunked でも読める
curl -s -X POST http://127.0.0.1:8604/api/ai/transcribe                                                 # 400 (file が無い)
curl -s -X POST http://127.0.0.1:8604/api/ai/unload
```

つながったら、AI-Router の管理画面で行を足し (下)、`GET /v1/capabilities` の `services` の `whisper` が `up` になり、`POST /v1/audio/transcriptions` が通ることを確かめる。

## 管理画面で足す

行の欄は、サービス `whisper`・URL (例 `http://127.0.0.1:8604`)・API キー (任意)・GPU グループ (既定 `gpu1`) だけで、この種類に固有の欄は無い (`ai_backends.rs` の `RowField` に該当なし)。共通の手順は [README.md](README.md#管理画面で行を足す) にある。`unload` で下ろせる種類なので、同じ GPU グループに他のモデルと同居できる。

## 出どころ

- `apps/backend-rs/core/src/whisper_service/mod.rs`・`runtime.rs` (この機械のサービス。道と応答の形の見本)
- `apps/backend-rs/core/src/ai_service_client/mod.rs` (`AiService::transcribe`・`status`・`unload`)
- `apps/backend-rs/router/src/audio_api.rs` (呼び手の API と 3,600 秒)
- `apps/backend-rs/contract/src/transcription.rs` (応答の型 `TranscriptionResult`)
- `apps/backend-rs/router/src/liveness.rs`・`vram.rs` (`status` のどの欄を読むか)
- `docs/ai-service-protocols.md`・`docs/ai-service-lifecycle.json`

# separator: 音源の分離

録音を声・伴奏などの stem に分けるエンジンを、AI-Router の `separator` の行につなぐための仕様です。
種類 (kind) は `separation`、用途は「音」、**独自 API** (AI サービスの共通の約束 `/api/ai/*` のジョブ + `GET /api/ai/models`)、family は `separation`。行の URL の例は `http://127.0.0.1:8606`。

このリポジトリは、最初のエンジンとして python-audio-separator (UVR-MDX-NET) を AI-Router と同じ機械の ai-worker のモードで動かします (systemd のユニット `ai-separator`、ポート 8606、ループバックだけ)。通常は自作しません。この文書は、**同じ約束で話す別のエンジンに替える人**のためのものです。同じ機械の中の実装の見本は `apps/ai-worker/separator_worker.py` と `main.py` の `_separator_routes` です。

共通の部分 (つなぎ方・認証・状態・ジョブの形・エラーの形) は [README.md](README.md) にあります。この文書は、`separator` だけが求めることを書きます。

## 実装依頼のプロンプト

次の文面を、そのまま AI エージェントに渡せます。

```text
あなたは「音源分離エンジン」の HTTP サーバーを実装する。AI-Router (呼び出し側) は、次の API を呼ぶ。この文面だけで実装を始められる。

## 全体
- 分離は「ジョブ」で行う。AI-Router が WAV を送ってジョブを作る -> 1 秒ごとに様子を聞く -> 終わったら stem を 1 つずつ取る -> 消す。
- 同時に走らせるジョブは 1 つでよい。走っている間に来た次のジョブは 409 busy で断ってよい (AI-Router は同じ GPU グループの中で 1 つずつ送る)。
- 認証: AI-Router が設定の「API キー」を持つ場合だけ、すべての要求に `Authorization: Bearer <鍵>` を付ける。合わなければ 401。鍵を持たない設定では何も付かない。
- リダイレクト (3xx) は返さない。応答の JSON は 1 MiB まで。
- 呼び出し元のファイルシステムを前提にしない。入力はすべて要求の本文で受け取る。

## エンドポイント
| メソッド・パス | 内容 |
| --- | --- |
| GET /api/ai/status | 死活と状態。モデルを載せてはいけない。15 秒ごとに 2 秒の待ちで呼ばれる |
| GET /api/ai/models | 使えるモデルの一覧。先頭が既定のモデル |
| POST /api/ai/separate | ジョブを作る (multipart/form-data)。202 {"job": <ジョブ>} |
| GET /api/ai/jobs/{id} | ジョブの様子。200 <ジョブ> (job の入れ物は付けない) |
| GET /api/ai/jobs/{id}/outputs/{index} | 終わったジョブの出力 index (0 から) の本体 |
| DELETE /api/ai/jobs/{id} | ジョブを消す。走っていれば GPU の仕事をその場で止めて捨てる。204。無ければ 404 |
| POST /api/ai/unload | モデルを下ろして GPU のメモリを空ける。200 {"status": "ok"}。ジョブの最中は 409 busy でよい。下ろしていても成功 |
| POST /api/ai/load | モデルを載せる。200 {"status": "ok"} (AI-Router は呼ばないが、約束として持つ) |
| GET /api/ai/about | 任意。{"engine", "version", "model", "license", "credits": []} |

## GET /api/ai/status
  {"status": "ok", "loaded": true, "busy": false, "vram_bytes": null, "model": "UVR-MDX-NET-Inst_HQ_3"}
loaded (bool、必須) と busy (bool: ジョブがある間 true) を入れる。vram_bytes (載っていて分かるときだけ整数) と model は任意。

## GET /api/ai/models
  {"models": [{"id": "UVR-MDX-NET-Inst_HQ_3", "label": "UVR-MDX-NET Inst HQ 3", "stems": ["vocals", "instrumental"]}]}
- id: 半角英数と _ . - の 1 から 128 字。stems: 1 から 16 個の名前 (半角英数と _ - の 1 から 32 字。小文字にすること。出力の name になる)。label: 128 字までの文字列 (省略可)。
- 形に合わない項目は、AI-Router が捨てる。先頭が既定のモデル。AI-Router は、管理者が許したモデル以外 (許しが無い設定では先頭の 1 つ以外) を送らない。

## POST /api/ai/separate
multipart/form-data。部品は 2 つ、この順で送られる。
- options (テキスト、JSON の文字列): {"model": "<モデルの id>", "stems": ["vocals", "instrumental"]}。stems は省かれることがある (省かれたら、そのモデルの全部の stem を作る)。
- audio (ファイル、ファイル名 audio.wav、Content-Type audio/wav): AI-Router が ffmpeg で作った PCM の WAV だけが届く (16 bit・44.1 kHz・ステレオ・最長 20 分 = 約 212 MB)。利用者のファイル (mp4 など) の容れ物は届かない。長い音声は、エンジンの中で区切って処理する。
応答: 202 {"job": {"id": "...", "state": "queued", "progress": null, "outputs": []}}。アップロードを含めて 120 秒以内に返すこと。
断り方 (本体は {"error": {"code", "message"}}): WAV でない (先頭が RIFF....WAVE でない) は 415 unsupported_media、知らないモデル・stem は 422 unsupported、options が JSON でない・audio が無いは 400 invalid_request、大きすぎるは 413 too_large、別のジョブの最中は 409 busy。黙って別のモデルや stem に変えてはいけない。

## ジョブの形
  {"id": "4f0c2a9e", "state": "running", "progress": 0.42, "stage": "separating", "error": null, "outputs": []}
- id: 半角英数と _ と - の 1 から 64 字。GET で返す id は要求した id と同じ。
- state: queued, running, done, failed, cancelled (小文字)。
- progress: 0 から 1 の数、または null (分からなければ null でよい)。stage: 80 字までの文字列または null。
- error: failed のとき {"code": "failed", "message": "..."} (message は 1000 字まで、サービスの場所は入れない)。
- outputs: done のときだけ (他の state で入っていると捨てられる)。stem ごとに 1 つ、1 から 16 個。
  {"name": "vocals", "content_type": "audio/wav", "bytes": 52428800}
  name は stem の名前 (小文字・数字・_ ・- の 1 から 32 字)。content_type は audio/wav か audio/flac (audio/mpeg・audio/ogg でも受ける)。
- 終わったジョブは 15 分以上残してよい。

## GET /api/ai/jobs/{id}/outputs/{index}
200。Content-Type は JSON の content_type と同じ文字列 (パラメータなし)、Content-Length は bytes と同じ、本体は WAV (RIFF....WAVE) か FLAC (fLaC) などのバイト列。1 つが「送られた WAV の 2 倍 + 1 MiB」を超えてはいけない (32 bit の WAV で返してよい)。範囲外の index、done でないジョブは 404 not_found。

## エラーの形
2xx 以外の本体は {"error": {"code": "<code>", "message": "<説明>"}}。400 invalid_request / 401 unauthorized / 404 not_found / 409 busy / 413 too_large / 415 unsupported_media / 422 unsupported / 500 failed。

## 守ること
- AI-Router はエンジンの応答を信じない。長さ・Content-Type・先頭のバイト列が合わない出力は捨てる。
- 取り消しは DELETE で来る。受けたらすぐ GPU の仕事を止める。ジョブは最長 3 時間。

## 確かめ方 (BASE=http://127.0.0.1:9000)
  curl -s $BASE/api/ai/status
  curl -s $BASE/api/ai/models
  ffmpeg -f lavfi -i sine=frequency=440:duration=2 -ac 2 -ar 44100 -c:a pcm_s16le in.wav
  curl -s -XPOST $BASE/api/ai/separate -F 'options={"model":"demo"};type=text/plain' -F 'audio=@in.wav;type=audio/wav;filename=audio.wav'   -> 202 とジョブ
  curl -s $BASE/api/ai/jobs/<id>      -> running から done へ。outputs に stem ごとの項目
  curl -s $BASE/api/ai/jobs/<id>/outputs/0 -o s.wav ; file s.wav
  curl -s -XDELETE -o /dev/null -w '%{http_code}' $BASE/api/ai/jobs/<id>   -> 204
  WAV でないファイルを送ると 415 {"error": {"code": "unsupported_media", ...}}
```

## 概要

- 呼び手が `POST /v1/jobs` の `kind: "separation"` で頼むと、AI-Router は行を選び、GPU の順番を取ってから (最大 30 分待つ)、`GET /api/ai/models` でモデルを確かめ、入力のファイルを ffmpeg で **16 bit・44.1 kHz・ステレオの PCM WAV** (先頭から最長 20 分) に作り直して `POST /api/ai/separate` に送ります。エンジンには呼び手のファイルの容れ物は届きません。
- 出来上がった stem は、AI-Router がファイルとして預かります (ファイル名は `<stem の name>.<拡張子>`、拡張子は `content_type` から決めます)。
- 入力が 20 分より長いときは、先頭の 20 分だけが送られ、呼び手の job に注意 `truncated` が付きます。

## エンドポイント

| メソッド・パス | いつ呼ばれるか | 応答 |
| --- | --- | --- |
| `GET /api/ai/status` | 15 秒ごとの巡回 (待ち 2 秒)。GPU の予算の読み (待ち 3 秒、10 秒ごと) | 200 の JSON |
| `GET /api/ai/models` | 依頼のたび (待ち 30 秒)。巡回のたび (待ち 5 秒) | 200 `{"models": [...]}` |
| `POST /api/ai/separate` | 依頼ごと。アップロードを含めて 120 秒 | 202 `{"job": ...}` |
| `GET /api/ai/jobs/{id}` | 1 秒ごと (各回の待ち 30 秒) | 200 ジョブ |
| `GET /api/ai/jobs/{id}/outputs/{index}` | `done` のあと 1 つずつ (待ち 600 秒) | 200 音 |
| `DELETE /api/ai/jobs/{id}` | 取り出したあと・取り消し・失敗・時間切れ (待ち 30 秒) | 204 (404 も成功と見る) |
| `POST /api/ai/unload` | 同じ GPU グループを別のモデルに渡すとき (待ち 120 秒) | 200。失敗は無視される |
| `POST /api/ai/load` | AI-Router は呼びません (実装を探した範囲) | 200 |
| `GET /api/ai/about` | `separator` では呼びません。任意 | 200 |

## 認証

[README.md](README.md#認証) のとおり、行の API キーがあれば `Authorization: Bearer <鍵>` を付けます (空なら付けない)。同じ機械の ai-worker のモードは鍵を確かめず、ループバックでだけ待ち受けます。別の機械のエンジンに替えるときは、エンジンの側で鍵を確かめ、行に同じ値を書いてください。URL を私的アドレスに限る検査はありません。

## 状態と下ろす

- `GET /api/ai/status` の読み方は [image-gen.md](image-gen.md#状態と下ろす) と同じです (2xx で上がっている・`busy`・`loaded`・`vram_bytes`・`model`)。巡回はモデルを載せてはいけません。ai-worker のモードは、これに加えて `separator: {"models": [...], "jobs": n}` を返します (AI-Router は読みません)。
- 下ろすのは `POST /api/ai/unload` です。この種類は「下ろせる」ので、同じ GPU グループに他のサービスを置けます。ジョブの最中は `409 busy` で断ってかまいません (ai-worker のモードはそうします)。
- モデルは最初のジョブで載せてかまいません。アイドルが続いたら自分で下ろしてもよく、そのとき `status` が `loaded: false` を返します。

## 要求と応答

`GET /api/ai/models`:

```json
{ "models": [{ "id": "UVR-MDX-NET-Inst_HQ_3", "label": "UVR-MDX-NET Inst HQ 3", "stems": ["vocals", "instrumental"] }] }
```

AI-Router が読む前に落とすもの: `id` が `[A-Za-z0-9_.-]` の 128 字以内でない・`stems` に `[A-Za-z0-9_-]` の 32 字以内でない名前がある・`stems` が空または 17 個以上のモデル。`label` は 128 字に切ります。**先頭のモデルが既定**です。管理者が行に許したモデルの一覧 (`allowed_models`) があれば、それに含まれるものだけを送ります。一覧が無い行は、先頭の 1 つだけを許したことになります。

`POST /api/ai/separate` は `multipart/form-data` で、部品は次の順です。

| 部品 | 内容 |
| --- | --- |
| `options` | テキスト。`{"model": "<id>", "stems": ["vocals", "instrumental"]}`。`stems` は呼び手が指定しなかったとき省かれる (全部の stem) |
| `audio` | ファイル `audio.wav` (`audio/wav`)。16 bit・44.1 kHz・ステレオの PCM、最長 20 分 (約 212 MB)。先頭は `RIFF....WAVE` |

応答は `202 {"job": {...}}` です。出力は stem ごとに 1 つで、`name` は stem の名前です (呼び手が選んだ stem と、エンジンが返す stem の対応を AI-Router は確かめません。`stems` で絞られたときは、エンジンは頼まれた stem だけを出力してください)。

呼び手の頼みに対する AI-Router の前検査 (エンジンには届きません): `separation_model` が許したモデルの中に無ければ 400 `unknown_separation_model`、`stems` が空・モデルに無い stem を含めば 400 `invalid_stems`、`separation_model` を指定しない依頼で許したモデルが 1 つも無ければ 502。

## ジョブの流れ

[README.md](README.md#ジョブの流れ) の流れと同じです。この種類で違う点:

1. 開始の `POST` は、WAV のアップロードを含めて 120 秒で終わらせます (約 212 MB を送る時間を含みます)。
2. 1 秒ごとに `GET /api/ai/jobs/{id}` を送り、`progress` (あれば) と `stage` を呼び手の job の進み具合にします。`progress` が `null` でもかまいません (ai-worker のモードは常に `null` で、`stage` は `separating`)。
3. `done` になったら `outputs` を前から順に取ります。1 つの上限は「送った WAV の大きさの 2 倍 + 1 MiB」です。`content_type` が音の種類 (WAV・FLAC・MP3・Ogg) でない出力があると、失敗として扱います。
4. 取り終えたら `DELETE` を送ります。取り消し・失敗・3 時間の時間切れでも `DELETE` を送ります。エンジンはその場で止め、入力と出力を捨ててください。
5. ジョブを同時に 2 つ走らせられないエンジンは、2 つ目に `409 busy` を返してかまいません (AI-Router は同じ GPU グループの中で 1 つずつ送ります)。

## エラー

[README.md](README.md#エラーの形) の表のとおりです。この種類で使う code は `invalid_request` (400)・`unauthorized` (401)・`not_found` (404)・`busy` (409)・`too_large` (413)・`unsupported_media` (415)・`unsupported` (422)・`failed` (500) です。エンジンの失敗は、呼び手の job には `engine_failed`、入力を WAV に直せなかったときは `conversion_failed` として見えます。

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| JSON の応答 | 1 MiB まで |
| 送る WAV | 16 bit・44.1 kHz・ステレオ、先頭の 20 分まで (約 212 MB)。ai-worker のモードの受け入れの上限は 1 GiB |
| stem 1 つ | 送った WAV の 2 倍 + 1 MiB まで |
| ジョブの出力の数 | 1〜16 |
| モデルの stem の数 | 1〜16 |
| `separate` の待ち | 120 秒 (アップロードを含む) |
| 様子の問い合わせ | 1 秒おき、各回 30 秒、5 回続けて失敗で諦める |
| 出力 1 つの取り出し | 600 秒 |
| `DELETE` | 30 秒 |
| `unload` | 120 秒 |
| `status` の巡回 | 15 秒おき、待ち 2 秒 |
| ジョブ全体 | 3 時間 |
| GPU の順番待ち (AI-Router の中) | 30 分 |
| ffmpeg での WAV への変換 | 30 分 |
| 終わったジョブの保持 | 15 分以上 (ai-worker のモードは 15 分、最大 16 件) |

## 最小の模擬サーバーと curl での確かめ

標準ライブラリだけの骨です (`python3 server.py 9000`)。受け取った WAV をそのまま各 stem として返します (本物のエンジンは `separate` の中で分離します)。約束どおりの見本は実装の `mock.rs` の `separate` です。

```python
import json, sys, time, uuid
from email.parser import BytesParser
from email.policy import default
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

KEY = None
MODELS = [{"id": "demo", "label": "Demo", "stems": ["vocals", "instrumental"]}]
JOBS = {}


def running(job):
    return time.time() - job["t"] < 2


def parts(headers, body):
    head = b"Content-Type: " + headers["Content-Type"].encode() + b"\r\n\r\n"
    message = BytesParser(policy=default).parsebytes(head + body)
    return {p.get_param("name", header="content-disposition"): p.get_payload(decode=True) for p in message.iter_parts()}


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

    def view(self, id):
        job = JOBS[id]
        if running(job):
            return {"id": id, "state": "running", "progress": None, "stage": "separating", "error": None, "outputs": []}
        outputs = [{"name": n, "content_type": "audio/wav", "bytes": len(b)} for n, b in job["outputs"]]
        return {"id": id, "state": "done", "progress": 1.0, "stage": None, "error": None, "outputs": outputs}

    def do_GET(self):
        if not self.ok():
            return
        p = self.path.split("?")[0].strip("/").split("/")
        if p == ["api", "ai", "status"]:
            return self.send(200, {"status": "ok", "loaded": True, "busy": any(running(j) for j in JOBS.values()), "vram_bytes": None})
        if p == ["api", "ai", "models"]:
            return self.send(200, {"models": MODELS})
        if p[:3] == ["api", "ai", "jobs"] and len(p) == 4 and p[3] in JOBS:
            return self.send(200, self.view(p[3]))
        if p[:3] == ["api", "ai", "jobs"] and len(p) == 6 and p[3] in JOBS and p[5].isdigit():
            outs = JOBS[p[3]]["outputs"]
            if int(p[5]) < len(outs) and not running(JOBS[p[3]]):
                return self.send(200, outs[int(p[5])][1], "audio/wav")
        self.fail(404, "not_found", "no such route or job")

    def do_POST(self):
        if not self.ok():
            return
        path = self.path.split("?")[0]
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if path in ("/api/ai/load", "/api/ai/unload"):
            if path.endswith("unload") and any(running(j) for j in JOBS.values()):
                return self.fail(409, "busy", "a job is running")
            return self.send(200, {"status": "ok"})
        if path == "/api/ai/separate":
            try:
                form = parts(self.headers, body)
                options = json.loads(form["options"])
                audio = form["audio"]
            except Exception:
                return self.fail(400, "invalid_request", "options and audio are required")
            model = next((m for m in MODELS if m["id"] == options.get("model")), None)
            if model is None:
                return self.fail(422, "unsupported", "unknown model")
            if not (audio[:4] == b"RIFF" and audio[8:12] == b"WAVE"):
                return self.fail(415, "unsupported_media", "not a WAV")
            stems = options.get("stems") or model["stems"]
            if any(s not in model["stems"] for s in stems):
                return self.fail(422, "unsupported", "unknown stem")
            id = uuid.uuid4().hex
            JOBS[id] = {"t": time.time(), "outputs": [(s, audio) for s in stems]}
            return self.send(202, {"job": {"id": id, "state": "queued", "progress": None, "outputs": []}})
        self.fail(404, "not_found", "no such route")

    def do_DELETE(self):
        if not self.ok():
            return
        p = self.path.split("?")[0].strip("/").split("/")
        if p[:3] == ["api", "ai", "jobs"] and len(p) == 4 and JOBS.pop(p[3], None) is not None:
            self.send_response(204)
            self.end_headers()
            return
        self.fail(404, "not_found", "no such job")


ThreadingHTTPServer(("0.0.0.0", int(sys.argv[1])), Handler).serve_forever()
```

確かめ (`BASE=http://127.0.0.1:9000`)。

```sh
curl -s $BASE/api/ai/models
# {"models": [{"id": "demo", "label": "Demo", "stems": ["vocals", "instrumental"]}]}
ffmpeg -loglevel error -f lavfi -i sine=frequency=440:duration=2 -ac 2 -ar 44100 -c:a pcm_s16le in.wav
curl -s -XPOST $BASE/api/ai/separate -F 'options={"model":"demo"}' -F 'audio=@in.wav;type=audio/wav;filename=audio.wav'
# {"job": {"id": "<id>", "state": "queued", ...}}   (HTTP 202)
curl -s $BASE/api/ai/jobs/<id>
# 2 秒の間は "running"。そのあと "done" と outputs (vocals, instrumental)
curl -s $BASE/api/ai/jobs/<id>/outputs/0 -o s.wav && file s.wav
# s.wav: RIFF (little-endian) data, WAVE audio, Microsoft PCM, 16 bit, stereo 44100 Hz
curl -s -o /dev/null -w '%{http_code}\n' -XDELETE $BASE/api/ai/jobs/<id>      # 204
echo notawav > bad.bin
curl -s -w '\n%{http_code}\n' -XPOST $BASE/api/ai/separate -F 'options={"model":"demo"}' -F 'audio=@bad.bin'
# {"error": {"code": "unsupported_media", "message": "not a WAV"}}  と 415
```

そのあと AI-Router の管理画面で行を足し、録音を `POST /v1/files` で預けて `POST /v1/jobs` に `{"kind":"separation","input":{"file_id":"<id>"}}` を送って通しを確かめます ([../ai-router.md](../ai-router.md#ジョブ))。

## 管理画面で足す

[README.md](README.md#管理画面で行を足す) の手順で、種類 `separator` の行を足します。

| 欄 | 内容 |
| --- | --- |
| 種類 (`service`) | `separator` |
| URL | エンジンの URL (この機械の ai-worker は `http://127.0.0.1:8606`)。`/api/ai/...` の手前まで |
| API キー | エンジンが鍵を確かめるなら同じ値。空なら何も送らない |
| GPU グループ | エンジンの機械の名前。既定は `gpu1` |
| 許すモデル (`allowed_models`) | モデルの id の一覧 (最大 32 個、`[A-Za-z0-9_.-]`)。空欄 = エンジンの先頭のモデルだけ。空の一覧 = 1 つも許さない |

## 出どころ

- `apps/backend-rs/core/src/ai_service_client/heavy.rs` (`separation_models`・`separate`・`await_job`・`fetch_job_output`・`delete_job`)
- `apps/backend-rs/core/src/ai_service_client/mock.rs` (`models`・`separate`、約束どおりの見本)
- `apps/backend-rs/router/src/job_api.rs` (`separation_options`)・`job_runner.rs` (`separate`)・`engine_jobs.rs`・`engine_info.rs`
- `apps/backend-rs/core/src/transcription.rs` (`extract_audio_section_wav`)・`contract/src/engine.rs` (`separation_stem_max_bytes`)
- `apps/backend-rs/core/src/ai_backends.rs`・`config.rs` (`permitted_models`・`allowed_models`)
- `apps/ai-worker/separator_worker.py`・`main.py` (`_separator_routes`)・`heavy_protocol.py` (実物の見本)
- `docs/ai-service-protocols.md`

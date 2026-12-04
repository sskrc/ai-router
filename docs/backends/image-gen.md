# image-gen: 画像の生成

プロンプトから画像 (PNG) を作るエンジンを、AI-Router の `image-gen` の行につなぐための仕様です。
種類 (kind) は `image-gen`、用途は「画像」、**独自 API** (AI サービスの共通の約束 `/api/ai/*` のジョブ)、family は `image-gen`。行の URL の例は `http://10.0.0.5:9000`。別の機械に自分で用意します (このリポジトリは動かしません)。GPU のグループには、そのエンジンの機械の名前 (`remote1` など) を書きます。

共通の部分 (つなぎ方・認証・状態・ジョブの形・エラーの形) は [README.md](README.md) にあります。この文書は、それに加えて `image-gen` だけが求めることを書きます。

## 実装依頼のプロンプト

次の文面を、そのまま AI エージェントに渡せます。

```text
あなたは「画像生成エンジン」の HTTP サーバーを実装する。AI-Router (呼び出し側) は、次の API を呼ぶ。この文面だけで実装を始められる。

## 全体
- 画像の生成は「ジョブ」で行う。AI-Router が作る -> 1 秒ごとに様子を聞く -> 終わったら出力を 1 つずつ取る -> 消す、の 4 種類の要求を送る。
- 同時に走らせるジョブは 1 つでよい。走っている間に来た次のジョブは、順に待たせるか 409 busy で断る (AI-Router は同じ GPU グループの中で 1 つずつ送る)。
- 認証: AI-Router が設定の「API キー」を持つ場合だけ、すべての要求に `Authorization: Bearer <鍵>` を付ける。鍵が合わなければ 401 を返す。鍵を持たない設定では何も付いてこない。
- リダイレクト (3xx) は返さない。AI-Router は追わず、誤りとして扱う。
- 応答の JSON は 1 MiB まで。

## エンドポイント
| メソッド・パス | 内容 |
| --- | --- |
| GET /api/ai/status | 死活と状態。モデルを載せてはいけない (15 秒ごとに呼ばれる)。2 秒で答えること |
| POST /api/ai/load | 省いてよい。モデルを載せる (前もって温める)。載っていれば何もしない。200 {"status": "ok"}。AI-Router は画像の生成の前に呼ばない (最初の generate が載せてよい)。無い (404・405) エンジンも使える |
| POST /api/ai/unload | モデルを下ろして GPU のメモリを空ける。200 {"status": "ok"}。ジョブの最中なら 409 {"error": {"code": "busy", ...}} で断ってよい。下ろしていても成功にする |
| GET /api/ai/about | 任意。{"engine": "...", "version": "...", "model": "...", "license": "...", "credits": []} |
| GET /api/ai/image | 任意。エンジンが受ける steps・negative・最小の辺・入力画像 (下の「エンジンが受けるもの」)。無ければ 404 でよい |
| POST /api/ai/generate | ジョブを作る。202 {"job": <ジョブ>} |
| GET /api/ai/jobs/{id} | ジョブの様子。200 <ジョブ> (job の入れ物は付けない) |
| GET /api/ai/jobs/{id}/outputs/{index} | 終わったジョブの出力 index (0 から) の本体 |
| DELETE /api/ai/jobs/{id} | ジョブを消す。走っていれば GPU の仕事をその場で止めて捨てる。204。無ければ 404 |

## GET /api/ai/status
200 の JSON。`loaded` (bool、必須: モデルがメモリにあるか) と `busy` (bool: ジョブを処理している間 true) を必ず入れる。例:
  {"status": "ok", "loaded": true, "busy": false, "vram_bytes": 8589934592, "model": "my-model"}
`vram_bytes` は、載っていて分かるときだけ整数 (バイト)、そうでなければ null。モデルを別プロセスの推論サーバー (ComfyUI など) が持ち、その前に立つ層が API を話すときは、層には「モデルを動かすプロセスの量」が見えない。その推論サーバーが申告する量 (PyTorch の確保量など。やや少なくてよい) を使ってよい。前に立つ層は、背後が落ちているとき status を 500 failed で返す (AI-Router は「落ちている」と見る。200 で loaded: false にしない)。`model` は載せている(載せる)モデル名の文字列 (あれば)。2xx で答えれば「上がっている」。2xx 以外・接続できない・2 秒で答えない場合は「落ちている」と見られる。

## POST /api/ai/generate
リクエスト (JSON。AI-Router は下の欄を全部送る。値が無い欄も null で送る):
  {"prompt": "a lighthouse at dawn", "negative": null, "width": 1024, "height": 1024, "count": 1, "seed": null, "steps": null}
- prompt: 1 から 4000 字。
- negative: 4000 字まで、または null。
- width, height: 64 から 4096 の 16 の倍数。
- count: 1 から 8。
- seed: 0 から 4294967295、または null (エンジンが決める)。
- steps: 1 から 200、または null (エンジンの既定)。
エンジンが受けない値 (使えない寸法・効かない negative・受けない steps など) は 400 invalid_request で断る。黙って別の値に変えてはいけない。message に、何がなぜ受けられないかを書く (呼び手に 422 engine_rejected の理由 (error.detail) として届く。URL・パスは入れない。AI-Router も入れてあれば <removed> に置き換える)。

エンジンが受けるもの (任意の `GET /api/ai/image`): 蒸留したモデルのように、受ける値が決まっているエンジンは、200 で次を答える。どの欄も省いてよい (省くと「言わない」であって「何でも」ではない)。AI-Router は巡回で聞き、`GET /v1/engines` の `image-gen` に写す。
  {"steps": [2, 3, 4], "negative": false, "min_side": 64}
- steps: 受ける steps の一覧 (1〜200)。null や省略は「1〜200 のどれか、または言わない」。
- negative: ネガティブプロンプトに効果があるか。false のエンジンは、文字の入った negative を 400 で断る。
- min_side: 作れる最も小さい辺 (64〜4096 の 16 の倍数)。
- image_input: 入力画像からも作れるか (img2img・画像の編集)。true のエンジンだけに、下の「入力画像付きの要求」が届く。省けば「作れない」。
応答: 202 {"job": <ジョブ>}。120 秒以内に返すこと。

入力画像付きの要求 (`image_input: true` のエンジンだけ): `POST /api/ai/generate` を `multipart/form-data` でも送る。欄は `options` (上の JSON を文字列で。`strength` が加わることがある) と `image` (入力画像 1 つ)。
- image: AI-Router の画像の子 (`ai_router_image`) が書き直した PNG (向きを直し、長辺を要求の長辺まで縮め、透明な所は白に合成した 8 ビット)。子が入っていない機械では、呼び手の PNG か JPEG がそのまま届く (8 MiB まで)。
- strength: 入力画像からどれだけ離れてよいか。0 より大きく 1 以下 (1 は新しく描く)。省けばエンジンの既定。入力画像の無い JSON の要求には付かない。
- width, height: 作る画像の寸法。入力画像と縦横比が違えば、エンジンが合わせ方 (切る・伸ばす) を決めてよい。
- 入力画像を受けないエンジン (`image_input` を言わない) にこの形の要求が来たら、400 か 422 で断る。黙ってプロンプトだけで作ってはいけない。

## ジョブの形
  {"id": "4f0c2a9e", "state": "running", "progress": 0.42, "stage": "sampling", "error": null, "outputs": []}
- id: 半角英数と _ と - の 1 から 64 字。GET /api/ai/jobs/{id} が返す id は、要求した id と同じでなければならない。
- state: queued, running, done, failed, cancelled のどれか (小文字)。
- progress: 0 から 1 の数、または null。stage: 80 字までの文字列、または null。
- error: failed のとき {"code": "failed", "message": "out of memory"}。message は 1000 字まで。サービスの場所 (URL・パス) は入れない。
- outputs: done のときだけ入れる (done 以外で入っていると AI-Router は誤りとして捨てる)。画像 1 枚につき 1 つ、count 個ちょうど、1 から 16 個。
  {"name": "image-1", "content_type": "image/png", "bytes": 123456}
  name は image-1, image-2, ... (小文字・数字・_ ・-)。AI-Router は `image-` で始まる name だけを画像として取る。
- 終わったジョブ (done, failed, cancelled) は 15 分以上残してよい。そのあとは消してよい。

## GET /api/ai/jobs/{id}/outputs/{index}
200。Content-Type は JSON の content_type と同じ (パラメータを付けない: `image/png`。付けても AI-Router は両方の `;` 以降を落として比べる)、本体は PNG (先頭が 89 50 4E 47 0D 0A 1A 0A) のバイト列、Content-Length は JSON の bytes と同じ。1 枚が 64 MiB を超えてはいけない。範囲外の index と、done でないジョブの出力は 404 not_found。

## エラーの形
2xx 以外の本体は {"error": {"code": "<code>", "message": "<人が読む説明、1000 字まで>"}}。
- 400 invalid_request: 欄の形・範囲が違う・エンジンが受けない値 (呼び手には 422 engine_rejected と message で届く)
- 401 unauthorized: 鍵が無い・違う
- 404 not_found: ジョブが無い (消した・期限切れ)・done でないジョブの出力・範囲外の index
- 409 busy: 別のジョブの最中で受けられない / ジョブの最中の unload
- 422 unsupported: 知らないモデル
- 500 failed: エンジンの中の失敗

## 守ること
- AI-Router はエンジンの応答を信じない。JSON は 1 MiB、画像は 1 枚 64 MiB まで読み、content_type・bytes・先頭のバイト列が合わなければ捨てる。
- ジョブは最長 3 時間。それを超えると AI-Router が DELETE を送って諦める。
- 取り消しは DELETE で来る。受けたらすぐ GPU の仕事を止める。
- 呼び出し元のファイルシステムを前提にしない (全部リクエスト本文と応答本文で渡す)。

## 確かめ方
curl で次を順に確かめる (BASE=http://127.0.0.1:9000)。
  curl -s $BASE/api/ai/status                      -> loaded と busy が入った JSON
  curl -s -XPOST $BASE/api/ai/generate -H 'Content-Type: application/json' -d '{"prompt":"x","negative":null,"width":64,"height":64,"count":2,"seed":null,"steps":null}'   -> 202 とジョブ
  curl -s $BASE/api/ai/jobs/<id>                   -> running から done へ。outputs に image-1, image-2
  curl -s $BASE/api/ai/jobs/<id>/outputs/0 -o a.png ; file a.png   -> PNG image data
  curl -s -XDELETE -o /dev/null -w '%{http_code}' $BASE/api/ai/jobs/<id>   -> 204
  curl -s -XPOST $BASE/api/ai/unload               -> {"status": "ok"}
```

## 概要

- AI-Router が `POST /v1/images/generations` (OpenAI 互換) か、入力画像付きの `POST /v1/images/edits` を受けると、行 (`image-gen`) を選び、GPU の順番を取ってから (最大 600 秒待つ)、エンジンに 1 つのジョブを作ります。呼び手が切れたらジョブを `DELETE` で止めます。
- エンジンの出力は PNG だけです。`response_format` が `b64_json` なら AI-Router が読んで base64 にして返し、`url` ならファイルとして預かります。
- AI-Router が OpenAI の欄から読んで捨てるもの (`quality`・`style`・`background`・`output_format`・`output_compression`・`moderation`・`user`) はエンジンに届きません。`negative_prompt`・`seed`・`steps` は届きます。

## エンドポイント

| メソッド・パス | いつ呼ばれるか | 応答 |
| --- | --- | --- |
| `GET /api/ai/status` | 15 秒ごとの巡回 (待ち 2 秒)。GPU の予算を決める読み (待ち 3 秒、10 秒ごと) | 200 の JSON |
| `POST /api/ai/unload` | 同じ GPU グループを別のモデルに渡すとき (待ち 120 秒) | 200 `{"status":"ok"}`。失敗は無視される |
| `POST /api/ai/generate` | 画像の依頼ごと (待ち 120 秒) | 202 `{"job": ...}` |
| `GET /api/ai/jobs/{id}` | 1 秒ごと (各回の待ち 30 秒) | 200 ジョブ |
| `GET /api/ai/jobs/{id}/outputs/{index}` | ジョブが `done` になったあと 1 つずつ (待ち 600 秒) | 200 PNG |
| `DELETE /api/ai/jobs/{id}` | 取り出したあと・取り消し・失敗・時間切れのとき (待ち 30 秒) | 204 (404 も成功と見る) |
| `POST /api/ai/load` | 画像の生成では呼びません (ベンチマークだけが、時間を測る前に呼びます。`404`・`405` は気にしません)。省いてよい | 200 `{"status":"ok"}` |
| `GET /api/ai/image` | 巡回のたびに任意で聞く (待ち 5 秒) | 200 `{"steps": [...], "negative": bool, "min_side": int, "image_input": bool}`。無い (404・405) か読めなければ何も言わない |
| `GET /api/ai/about` | `image-gen` では呼びません。任意 | 200 |

## 認証

[README.md](README.md#認証) のとおり、行の API キーがあれば `Authorization: Bearer <鍵>` を付けます (空なら付けない)。この種類で違う点はありません。URL を私的アドレスに限る検査 (独自 API の 3 種類のもの) も、この種類にはありません。

## 状態と下ろす

- 状態は `GET /api/ai/status` です。AI-Router が読む欄は次のとおりです。
  - 2xx が返れば「上がっている」。JSON として読めなくても上がっていると見ます。2xx 以外・接続できない・2 秒の時間切れは「落ちている」です (巡回は 15 秒ごと)。
  - `busy` (bool): 画面の状態表示に出ます。
  - `loaded` (bool): GPU の予算の読みで使います。`loaded` が無い状態は「分からない」として扱われ、モデルが下りたとは見なされません。`false` なら、AI-Router はこのモデルを GPU の表から外します (アイドルで自分で下ろしたエンジンを AI-Router が知るため)。
  - `vram_bytes` (整数、`loaded: true` のときだけ): 同じ GPU グループに他のモデルと一緒に載せられるかを決めます。無ければ、このエンジンのモデルは 1 つずつ載ります。
  - `model` (文字列): 載せるモデルの識別に使います (変わると大きさの記憶を作り直します)。
- 巡回は**モデルを載せてはいけません** (アイドルの解放が効かなくなる)。
- 下ろすのは `POST /api/ai/unload` です。この種類は「下ろせる」ので、同じ GPU グループに他のサービスを置けます。ジョブの最中は `409 busy` で断ってかまいません (AI-Router は失敗を無視して先へ進みます)。
- モデルは最初の `generate` で載せてかまいません。アイドルが続いたら自分で下ろしてもよく、そのとき `status` が `loaded: false` を返します。

## 要求と応答

状態・ジョブ・エラーの共通の形は [README.md](README.md#ジョブの流れ) にあります。この種類の固有の要求は `POST /api/ai/generate` だけです。

```json
{ "prompt": "a lighthouse at dawn", "negative": null, "width": 1024, "height": 1024, "count": 1, "seed": null, "steps": null }
```

| 欄 | 範囲 |
| --- | --- |
| `prompt` | 1〜4,000 字 (空白だけは不可) |
| `negative` | 4,000 字まで、または `null` |
| `width`・`height` | 64〜4,096 の 16 の倍数 |
| `count` | 1〜8 |
| `seed` | 0〜4294967295、または `null` |
| `steps` | 1〜200、または `null` |

エンジンが受けない値は `400 invalid_request` で断られ、**呼び手には `422 engine_rejected` と理由 (`error.detail`) で届きます**。受ける値は任意の `GET /api/ai/image` で聞け、`GET /v1/engines` の `image-gen` (`steps`・`negative`・`min_side`) に出ます。

応答は `202 {"job": {"id": "...", "state": "queued", "progress": null, "outputs": []}}` です。出力は画像ごとに 1 つで、`name` は `image-1` から順に、`content_type` は `image/png` です。

AI-Router が送る値の決め方 (行の上限は管理画面で決めます。[管理画面で足す](#管理画面で足す)):

- 画像の大きさの既定は、`min(1024, 行の最長辺)` の正方形です。呼び手が `size` (`幅x高さ`) を言えばそれです。
- `count` は呼び手の `n` (既定 1) です。
- 行の上限を超える `n`・`size` は、エンジンに送らず AI-Router が呼び手へ 400 (`n_over_limit`・`size_over_limit`) で返します。切り詰めて送ることはしません。

## ジョブの流れ

1. AI-Router が `POST /api/ai/generate` を送る (120 秒以内に 202 とジョブを返すこと)。
2. 1 秒ごとに `GET /api/ai/jobs/{id}` を送る。1 回の待ちは 30 秒。5 回続けて答えが取れない (時間切れ・通信の失敗・形の誤り) とジョブを諦め、`DELETE` を送る。
3. `state` が `done` になったら、`outputs` を前から順に `GET /api/ai/jobs/{id}/outputs/{index}` で取る。`outputs` の数は呼び手が頼んだ `count` と同じでなければならず、違うと AI-Router は失敗として扱います。
4. 取り終えたら (失敗でも) `DELETE /api/ai/jobs/{id}` を送る。
5. `failed` ならエラーの `code` と `message` をログに残し、`DELETE` を送って失敗にします。`cancelled` は失敗として扱います (DELETE は送りません)。
6. 呼び手が切れたとき・全体が 3 時間を超えたとき、AI-Router は `DELETE` を送ります。エンジンはその場で GPU の仕事を止め、ジョブを捨てます。

## エラー

エラーの本体と code は [README.md](README.md#エラーの形) の表のとおりです。AI-Router は 2xx 以外の本体から `{"error": {"code", "message"}}` を読んで 1 行にして記録します。読めない本体は HTTP の状態だけで扱います。この種類で使う code は `invalid_request` (400)・`unauthorized` (401)・`not_found` (404)・`busy` (409)・`unsupported` (422)・`failed` (500) です。画像の依頼で、開始の `400`・`422` が code を言うとき (受けない値の断り) は、呼び手に `422 engine_rejected` と `error.detail` (`<code>: <message>`、300 字まで、URL・パスは `<removed>`) で届きます。ほかの失敗 (ジョブの `failed`・`401`・`5xx`・形の違う出力) は `502 upstream_error` で、エンジンの言葉は出ません。

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| JSON の応答 | 1 MiB まで |
| 画像 1 枚 | 64 MiB まで (先頭が PNG の署名であること) |
| ジョブの出力の数 | 1〜16 (画像は `count` ちょうど) |
| `generate` の待ち | 120 秒 |
| 様子の問い合わせ | 1 秒おき、各回 30 秒、5 回続けて失敗で諦める |
| 出力 1 つの取り出し | 600 秒 |
| `DELETE` | 30 秒 |
| `unload` | 120 秒 |
| `status` の巡回 | 15 秒おき、待ち 2 秒 |
| ジョブ全体 | 3 時間 (超えると AI-Router が諦めて `DELETE`) |
| GPU の順番待ち (AI-Router の中) | 600 秒 |
| 終わったジョブの保持 | 15 分以上 |

AI-Router が実際に確かめるのは、`Content-Type` (パラメータを除いたものが JSON の `content_type` と一致)・`Content-Length` (あれば `bytes` と一致)・本体の長さ (`bytes` ちょうど)・先頭の PNG の署名・ジョブ id の形・出力の name の形 (小文字・数字・`_`・`-`、32 字まで) です。`docs/ai-service-protocols.md` はデコードと寸法の確認も言いますが、`image_api.rs`・`engine_jobs.rs` には見当たりません (呼び手へは、そのまま base64 かファイルで渡ります)。エンジンは約束の寸法の PNG を返してください。

## 最小の模擬サーバーと curl での確かめ

標準ライブラリだけの骨です (`python3 server.py 9000`)。約束どおりの見本は実装の `mock.rs` です。実際のエンジンは `generate` の中で画像を作ります。

```python
import json, struct, sys, threading, time, uuid, zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

KEY = None  # 文字列にすると Authorization: Bearer <KEY> を検査する
JOBS = {}   # id -> {"t": 作った時刻, "outputs": [(name, PNG のバイト列)]}


def png(w, h):
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))
    rows = b"".join(b"\x00" + b"\x80\x80\x80" * w for _ in range(h))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def running(job):
    return time.time() - job["t"] < 2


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
            return {"id": id, "state": "running", "progress": (time.time() - job["t"]) / 2, "stage": "sampling", "error": None, "outputs": []}
        outputs = [{"name": n, "content_type": "image/png", "bytes": len(b)} for n, b in job["outputs"]]
        return {"id": id, "state": "done", "progress": 1.0, "stage": None, "error": None, "outputs": outputs}

    def do_GET(self):
        if not self.ok():
            return
        parts = self.path.split("?")[0].strip("/").split("/")
        if parts == ["api", "ai", "status"]:
            busy = any(running(j) for j in JOBS.values())
            return self.send(200, {"status": "ok", "loaded": True, "busy": busy, "vram_bytes": None, "model": "demo"})
        if parts == ["api", "ai", "about"]:
            return self.send(200, {"engine": "demo", "license": "MIT", "credits": []})
        if parts[:3] == ["api", "ai", "jobs"] and len(parts) == 4 and parts[3] in JOBS:
            return self.send(200, self.view(parts[3]))
        if parts[:3] == ["api", "ai", "jobs"] and len(parts) == 6 and parts[3] in JOBS and parts[4] == "outputs":
            outputs = JOBS[parts[3]]["outputs"]
            if parts[5].isdigit() and int(parts[5]) < len(outputs) and not running(JOBS[parts[3]]):
                return self.send(200, outputs[int(parts[5])][1], "image/png")
        self.fail(404, "not_found", "no such route or job")

    def do_POST(self):
        if not self.ok():
            return
        path = self.path.split("?")[0]
        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length)
        if path in ("/api/ai/load", "/api/ai/unload"):
            if path.endswith("unload") and any(running(j) for j in JOBS.values()):
                return self.fail(409, "busy", "a job is running")
            return self.send(200, {"status": "ok"})
        if path == "/api/ai/generate":
            try:
                req = json.loads(body)
                w, h, n = req["width"], req["height"], req["count"]
                assert isinstance(req["prompt"], str) and 1 <= len(req["prompt"]) <= 4000
                assert all(isinstance(s, int) and 64 <= s <= 4096 and s % 16 == 0 for s in (w, h)) and 1 <= n <= 8
            except Exception:
                return self.fail(400, "invalid_request", "bad fields")
            id = uuid.uuid4().hex
            JOBS[id] = {"t": time.time(), "outputs": [(f"image-{i}", png(w, h)) for i in range(1, n + 1)]}
            return self.send(202, {"job": {"id": id, "state": "queued", "progress": None, "outputs": []}})
        self.fail(404, "not_found", "no such route")

    def do_DELETE(self):
        if not self.ok():
            return
        parts = self.path.split("?")[0].strip("/").split("/")
        if parts[:3] == ["api", "ai", "jobs"] and len(parts) == 4 and JOBS.pop(parts[3], None) is not None:
            self.send_response(204)
            self.end_headers()
            return
        self.fail(404, "not_found", "no such job")


ThreadingHTTPServer(("0.0.0.0", int(sys.argv[1])), Handler).serve_forever()
```

確かめ (`BASE=http://127.0.0.1:9000`)。

```sh
curl -s $BASE/api/ai/status
# {"status": "ok", "loaded": true, "busy": false, "vram_bytes": null, "model": "demo"}
curl -s -XPOST $BASE/api/ai/generate -H 'Content-Type: application/json' \
  -d '{"prompt":"a lighthouse","negative":null,"width":64,"height":64,"count":2,"seed":null,"steps":null}'
# {"job": {"id": "<id>", "state": "queued", "progress": null, "outputs": []}}   (HTTP 202)
curl -s $BASE/api/ai/jobs/<id>
# 2 秒の間は "state": "running"。そのあと "state": "done" と outputs (image-1, image-2)
curl -s $BASE/api/ai/jobs/<id>/outputs/0 -o a.png && file a.png
# a.png: PNG image data, 64 x 64, 8-bit/color RGB, non-interlaced
curl -s -o /dev/null -w '%{http_code}\n' -XDELETE $BASE/api/ai/jobs/<id>
# 204
curl -s -XPOST $BASE/api/ai/unload
# {"status": "ok"}
curl -s -w '\n%{http_code}\n' -XPOST $BASE/api/ai/generate -d '{"prompt":"x","width":65,"height":64,"count":1}'
# {"error": {"code": "invalid_request", "message": "bad fields"}}  と 400
```

そのあと AI-Router の管理画面で行を足し、`curl -H "Authorization: Bearer <トークン>" -d '{"prompt":"x","model":"<行の id>"}' <AI-Router>/v1/images/generations` で通しを確かめます。

## 管理画面で足す

[README.md](README.md#管理画面で行を足す) の手順で、種類 `image-gen` の行を足します。

| 欄 | 内容 |
| --- | --- |
| 種類 (`service`) | `image-gen` |
| URL | エンジンの URL (例 `http://10.0.0.5:9000`)。`/api/ai/...` の手前まで |
| API キー | エンジンが鍵を確かめるなら同じ値。空なら何も送らない |
| GPU グループ | エンジンの機械の名前 (例 `remote1`)。既定は `gpu1` |
| 1 回の画像の数の上限 (`max_images`) | 1〜8、既定 4。`n` の上限になる。エンジンの上限以下にする |
| 最長辺の上限 (`max_image_side`) | 64〜4096 (16 の倍数に切り下げ)、既定 1024。`size` の上限になる。**エンジン自身の上限以下にする** (越えるとエンジンが 400 で断り、呼び手に 422 engine_rejected で届く) |
| ライセンスの注記 (`license_note`) | 管理者の言葉で、エンジンの版・ライセンス (200 字まで) |

## 出どころ

- `apps/backend-rs/router/src/calls.rs` (`upstream_failed`)・`engine_info.rs` (`GET /v1/engines` の画像の欄)
- `apps/backend-rs/core/src/ai_service_client/heavy.rs` (`image_capabilities`・`Refusal`・`generate_image`・`await_job`・`fetch_job_output`・`delete_job`・`RemoteJob::checked`)
- `apps/backend-rs/core/src/ai_service_client/mock.rs` (約束どおりの見本)
- `apps/backend-rs/router/src/image_api.rs`・`engine_jobs.rs`
- `apps/backend-rs/core/src/ai_backends.rs` (行の欄)・`config.rs` (行の上限の既定と範囲)
- `apps/backend-rs/router/src/liveness.rs`・`vram.rs` (状態の読み方)
- `apps/backend-rs/contract/src/engine.rs` (上限)・`docs/ai-service-protocols.md`

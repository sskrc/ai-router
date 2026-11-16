# yomitoku: 文字の読み取り (OCR)

種類 `ocr` (サービス名 `yomitoku`・系統 `ai-worker`)。用途の分類は「画像」(画像から文字と配置を読む)。**AI-Router の独自の約束**で話す (標準 API は無い。呼び手に出す `POST /v1/ocr` も AI-Router の独自 API)。行の URL の例は `http://127.0.0.1:8601`、ポートは 8601。この機械では `apps/ai-worker` の Python (FastAPI) の `yomitoku` モード (ユニット `ai-yomitoku`、エンジンは Yomitoku) が動かす。同じ約束で話す別の OCR エンジンに替える人は、この文書の約束のサーバーを用意し、行の URL を向ける。

## 実装依頼のプロンプト

次の文面をそのまま AI エージェントに渡せる。

```text
あなたは、AI-Router の「yomitoku」行 (OCR) の向こうに置く文字読み取りサーバーを実装する。AI-Router は次の HTTP API を呼ぶ。この文面だけで実装できる。

[前提]
- HTTP/1.1 のサーバー。AI-Router は redirect (3xx) をたどらず、HTTP プロキシも使わない。接続の時間切れは 5 秒。
- 認証: AI-Router の行に「API キー」があれば、その行の URL への要求すべてに `Authorization: Bearer <鍵>` を付ける。鍵が空なら認証のヘッダは付けない。鍵を確かめるなら、合わない要求は 401 で断る。確かめなくてもよい (その場合はループバックか私的アドレスだけで待ち受け、ファイアウォールで AI-Router の機械だけを通す)。
- 呼び出し元のファイルシステムを前提にしない。要求の本文で受け取った画像だけを読む。

[エンドポイント]
1. GET /api/ai/status  -> 200 JSON。AI-Router は 15 秒ごとに 2 秒の時間切れで呼ぶ。
   {"status": "ok", "ocr": {"provider": "yomitoku", "device": "cuda:0", "loaded": false, "status": "unloaded", ...}, "loaded": false, "vram_bytes": null}
   - "status" は "ok"。"loaded" (bool) は必須: モデルがメモリにあるか (最上位に置く)。"busy" (bool)・"vram_bytes" (整数 または null) は省いてよい。"vram_bytes" は載っていて分かるときだけ数 (GPU のメモリの量、バイト)。"ocr" の中身は自由 (参考)。
   - クエリ `?device=auto|cpu|cuda:<n>` と `?ensure_loaded=true` が付くことがある (付けるのは前もって温める呼び出し。今の AI-Router の通常の経路は付けない)。device は使う機器の希望で、使えなければ無視してよい。ensure_loaded は、付いたときだけモデルを載せる。付かない status でモデルを載せてはいけない (アイドルで下ろす仕組みが効かなくなる)。
   - 推論の最中でも 2 秒以内に答える。本文は 1 MiB まで。
2. POST /api/ai/unload -> 200 {"status": "ok"}。モデルを下ろして GPU のメモリを空ける。載っていなくても成功する。AI-Router は別のモデルに GPU を譲るとき、120 秒の時間切れで送る (失敗しても先へ進む)。推論の最中なら、終わるのを待ってから下ろすか、409 {"error": {"code": "busy", ...}} で断ってよい。
3. POST /api/ai/load[?device=...] -> 200 {"status": "ok"}。前もって載せる。(今の AI-Router は送らない。実装は任意。最初の /api/ai/ocr で載せればよい。)
4. POST /api/ai/ocr[?device=auto|cpu|cuda:<n>]  (multipart/form-data) -> 200 JSON
   - 欄 `image` (ファイル 1 つ) だけを読む。画像は PNG・JPEG・GIF・WebP・BMP・TIFF のどれか (AI-Router が中身を見て確かめてから送る。縮めずに、呼び手が送ったまま)。画像 1 枚は 64 MiB まで。ファイル名は拡張子の手がかり (`scan.png` など)。
   - query の device は、行ではなく呼び手の `POST /v1/ocr` の `device` (既定 auto) がそのまま来る。AI-Router は auto・cpu・cuda:<0〜99> しか送らない。守れない機器は無視してよい。
   - 応答 (200):
     {"text": "請求書\n合計 1,000 円",
      "layout": {"paragraphs": [{"order": 0, "box": [0.1, 0.05, 0.4, 0.1], "contents": "請求書"}]},
      "coordinate_space": "normalized",
      "image_size": {"width": 800, "height": 1000},
      "provider": "yomitoku", "device": "cuda:0", "warnings": []}
     - "text": 読み取った全文 (読み順に段落を並べ、表は行ごとに " | " で区切る)。必須。
     - "layout": 配置の情報 (自由な JSON の連想配列。Yomitoku は paragraphs・tables・figures・words を持ち、各要素が box (または bbox) = [x1, y1, x2, y2]・points・order・contents を持つ)。AI-Router は中身を読まず、そのまま呼び手に返す。
     - "coordinate_space": "normalized" (座標は送った画像に対する 0〜1 の比率)。"image_size": 読んだ画像の {width, height} (画素)。"provider": エンジン名。"device": 実際に使った機器。"warnings": 文字列の配列。呼び手はこれらも読むので、全部返す。
     - 画像が読めず文字が無いときは、text が空の 200 に warnings を付けてよい。モデルの失敗 (メモリ不足など) を「文字が無い」の 200 で隠してはいけない: 500 にする (失敗として呼び手に伝わり、頼み直せる)。

[エラー]
- 2xx でない応答は AI-Router にとって失敗で、呼び手には 502 upstream_error になる (サーバーの言葉は呼び手に出ない)。本体は {"error": {"code": "...", "message": "..."}} が望ましい (message は 1,000 字まで、URL やパスを入れない)。このリポジトリの実装は FastAPI の {"detail": "..."} を返し、AI-Router はどちらも読める。コード: 400 (欄 image が無い・multipart が壊れている)・401 (鍵が違う)・409 busy・413・500。

[時間切れ・上限]
- /api/ai/ocr を AI-Router は最長 600 秒待つ。/api/ai/status は 2 秒。/api/ai/unload は 120 秒。
- AI-Router は 1 つの行に同時に 1 件しか送らない (行の枠は 1)。サーバーは複数来ても 1 件ずつ順に処理すればよい。
- 応答の JSON は 16 MiB まで。

[確かめ方]
  curl -s http://127.0.0.1:8601/api/ai/status
  curl -s -F image=@scan.png 'http://127.0.0.1:8601/api/ai/ocr?device=auto'
  curl -s -X POST http://127.0.0.1:8601/api/ai/unload
```

## 概要

呼び手が `POST /v1/ocr` (multipart の `image`、`device`) を送ると、AI-Router は画像を検査し (形式・64 MiB)、行を選び、GPU の順番待ちを取ってから、行の URL へ `POST /api/ai/ocr?device=...` を 1 回送る。1 回の要求で結果を返す (ジョブではない)。同じ画像 (中身のハッシュ)・同じ行・同じ `device` を同じトークンが頼むと、AI-Router が前の結果で答えるので、エンジンへは来ない。

## エンドポイント

| 要求 | 応答 | 意味 |
| --- | --- | --- |
| `GET /api/ai/status[?device=&ensure_loaded=true]` | `200 {"status": "ok", "ocr": {...}, "loaded": bool, "busy": bool?, "vram_bytes": int?}` | 死活とモデルの状態。付かない限りモデルを載せない |
| `POST /api/ai/unload` | `200 {"status": "ok"}` | モデルを下ろす |
| `POST /api/ai/load[?device=]` | `200 {"status": "ok"}` | モデルを載せる (今の AI-Router は送らない) |
| `POST /api/ai/ocr[?device=]` | `200 <読み取り>` | multipart の `image` を読む |

`GET /api/ai/about` は、このモードの実装には無い (AI-Router もこの種類では呼ばない)。

## 認証

鍵は行の「API キー」で、あれば `Authorization: Bearer` で送られる ([README.md](README.md#認証))。`apps/ai-worker` は鍵を確かめず、127.0.0.1 でだけ待ち受ける。

## 状態と下ろす

共通の約束は [README.md](README.md#状態と読み込みと下ろす)。この種類で AI-Router が `status` から読むのは `loaded`・`busy`・`vram_bytes` の 3 つだけ (`ocr` の中は読まない)。`apps/ai-worker` は、`status` の本文に `{"status": "ok", "ocr": {...}}` に `loaded` と `vram_bytes` を最上位に足して返す。`unload` は推論の鍵を待つ (進行中の推論が終わってから下ろす。`409` では断らない)。アイドルの解放 (設定 `AI_WORKER_MODEL_IDLE_TIMEOUT`) と、解放後にメモリが戻らないときのプロセスの再起動は、この実装の内部の工夫で、約束ではない。

## 要求と応答

要求:

```text
POST /api/ai/ocr?device=auto HTTP/1.1
Content-Type: multipart/form-data; boundary=...
Authorization: Bearer <鍵>        (行に鍵があるときだけ)

--...
Content-Disposition: form-data; name="image"; filename="scan.png"
Content-Type: image/png

<画像のバイト列>
--...--
```

応答 (200) の例:

```json
{
  "text": "請求書\n合計 1,000 円",
  "layout": {
    "paragraphs": [
      { "order": 0, "box": [0.1, 0.05, 0.4, 0.1], "contents": "請求書" },
      { "order": 1, "box": [0.1, 0.2, 0.6, 0.25], "contents": "合計 1,000 円" }
    ],
    "tables": [],
    "figures": [],
    "words": []
  },
  "coordinate_space": "normalized",
  "image_size": { "width": 800, "height": 1000 },
  "provider": "yomitoku",
  "device": "cuda:0",
  "warnings": []
}
```

- `apps/ai-worker` は Yomitoku の結果の座標が画素のときは、画像の幅と高さで 0〜1 に直してから返す。座標は `box`・`bbox`・`points` の名前の欄にある。`coordinate_space` は常に `"normalized"`。
- 画像を読めなかったとき (OpenCV が開けない) は `{"text": "", "layout": {}, ..., "provider": "yomitoku", "warnings": ["cv2 failed to load image"]}` の 200。
- `text` の作り方: `paragraphs` を `order` (無ければ上から下・左から右) で並べ、`tables` は行ごとに " | " で区切り、`figures`、無ければ `words` を足して、段落の間を空行で区切る。別のエンジンは自分の流儀でよい。
- 呼び手の API (`POST /v1/ocr`) は [../ai-router.md](../ai-router.md#ai-サービスの-api) にある。呼び手が読む欄はこの応答のとおり (AI-Router は変えずに返す)。

## ジョブの流れ

無い。1 回の要求で返す。

## エラー

AI-Router は HTTP の状態だけで扱う (本体の形は読まず、ログに先頭が残る)。共通の形は [README.md](README.md#エラーの形) にある。

| HTTP | 意味 |
| --- | --- |
| 400 | 欄 `image` が無い・multipart が壊れている |
| 401 | 鍵が違う (鍵を確かめるエンジンだけ) |
| 409 | `unload` が推論の最中に来た (断る実装だけ) |
| 500 | モデルの失敗 (読み込めない・メモリ不足)。「文字が無い」の 200 にしない |

`apps/ai-worker` は FastAPI の `{"detail": "..."}` を返す。

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| `ocr` を待つ時間 | 600 秒 (AI-Router の側) |
| `status` の時間切れ | 2 秒 (死活の巡回は 15 秒ごと) |
| `unload` の時間切れ | 120 秒 |
| 接続の時間切れ | 5 秒 |
| 画像 1 枚 | 64 MiB まで (AI-Router が呼び手から受ける上限。エンジンへはそのまま届く) |
| 応答の JSON | 16 MiB まで (`status` は 1 MiB) |
| 1 行に同時に送る数 | 1 |

## 最小の模擬サーバーと curl での確かめ

標準ライブラリだけの模擬 (読み取りの結果は固定)。

```python
# AI-Router の yomitoku 行 (OCR) が話す約束の最小の模擬 (標準ライブラリだけ)。
# 実行: python3 ocr_mock.py   (127.0.0.1:8601)
import json
from email import message_from_bytes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse


def parts(headers, body):
    """multipart/form-data を {欄の名前: [中身のバイト列, ...]} にする。"""
    message = message_from_bytes(b"Content-Type: " + headers.get("Content-Type", "").encode() + b"\r\n\r\n" + body)
    found = {}
    for part in message.walk():
        name = part.get_param("name", header="content-disposition")
        if name:
            found.setdefault(name, []).append(part.get_payload(decode=True))
    return found


class Base(BaseHTTPRequestHandler):
    def send_json(self, status, body):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def body(self):
        if self.headers.get("Transfer-Encoding", "").lower() == "chunked":
            data = b""
            while True:
                size = int(self.rfile.readline().split(b";")[0], 16)
                if size == 0:
                    self.rfile.readline()
                    return data
                data += self.rfile.read(size)
                self.rfile.readline()
        return self.rfile.read(int(self.headers.get("Content-Length", "0")))


LOADED = {"loaded": False}


class Handler(Base):
    def do_GET(self):
        if urlparse(self.path).path == "/api/ai/status":
            self.send_json(200, {"status": "ok", "ocr": {"provider": "mock", "loaded": LOADED["loaded"]},
                                 "loaded": LOADED["loaded"], "busy": False, "vram_bytes": None})
        else:
            self.send_json(404, {"detail": "not found"})

    def do_POST(self):
        url = urlparse(self.path)
        body = self.body()
        if url.path == "/api/ai/unload":
            LOADED["loaded"] = False
            self.send_json(200, {"status": "ok"})
        elif url.path == "/api/ai/load":
            LOADED["loaded"] = True
            self.send_json(200, {"status": "ok"})
        elif url.path == "/api/ai/ocr":
            device = parse_qs(url.query).get("device", ["auto"])[0]
            images = parts(self.headers, body).get("image")
            if not images:
                self.send_json(400, {"detail": "image part is required"})
                return
            LOADED["loaded"] = True
            self.send_json(200, {
                "text": "請求書\n合計 1,000 円",
                "layout": {"paragraphs": [
                    {"order": 0, "box": [0.1, 0.05, 0.4, 0.1], "contents": "請求書"},
                    {"order": 1, "box": [0.1, 0.2, 0.6, 0.25], "contents": "合計 1,000 円"}]},
                "coordinate_space": "normalized",
                "image_size": {"width": 800, "height": 1000},
                "provider": "mock",
                "device": "cpu" if device == "auto" else device,
                "warnings": [],
            })
        else:
            self.send_json(404, {"detail": "not found"})


ThreadingHTTPServer(("127.0.0.1", 8601), Handler).serve_forever()
```

別の端末で:

```bash
curl -s http://127.0.0.1:8601/api/ai/status
printf '\x89PNG' > scan.png
curl -s -F image=@scan.png 'http://127.0.0.1:8601/api/ai/ocr?device=cuda:0'
curl -s -X POST http://127.0.0.1:8601/api/ai/ocr      # 400 (image が無い)
curl -s -X POST http://127.0.0.1:8601/api/ai/unload
```

つながったら、AI-Router の管理画面で行を足し、`GET /v1/capabilities` の `services` の `ocr` が `up` になり、`POST /v1/ocr` が通ることを確かめる。

## 管理画面で足す

行の欄は、サービス `yomitoku`・URL (例 `http://127.0.0.1:8601`)・API キー (任意)・GPU グループ (既定 `gpu1`) だけで、この種類に固有の欄は無い。`device` は行の欄ではなく、呼び手が `POST /v1/ocr` で付ける。共通の手順は [README.md](README.md#管理画面で行を足す) にある。`unload` で下ろせる種類なので、同じ GPU グループに他のモデルと同居できる。

## 出どころ

- `apps/ai-worker/main.py` (`_ocr_routes`・`create_app`)・`apps/ai-worker/ocr_worker.py` (応答の形・座標の正規化・`text` の作り方)
- `apps/backend-rs/core/src/ai_service_client/mod.rs` (`AiService::ocr`・`status`・`unload`)
- `apps/backend-rs/router/src/vision_api.rs` (呼び手の API・64 MiB・600 秒・結果の覚え書き)
- `apps/backend-rs/core/src/config.rs` (`ocr_device_query`)
- `apps/backend-rs/router/src/liveness.rs`・`vram.rs` (`status` のどの欄を読むか)
- `docs/ai-service-protocols.md`・`docs/ai-service-lifecycle.json`

# face: 顔の検出と顔ベクトル

種類 `faces` (サービス名 `face`・系統 `ai-worker`)。用途の分類は「画像」(画像から顔の位置と顔ベクトルを取る)。**AI-Router の独自の約束**で話す (標準 API は無い。呼び手に出す `POST /v1/faces` も AI-Router の独自 API)。行の URL の例は `http://127.0.0.1:8602`、ポートは 8602。この機械では `apps/ai-worker` の Python (FastAPI) の `face` モード (ユニット `ai-face`、エンジンは InsightFace の buffalo_l。モデルが読めないときは OpenCV の Haar で位置だけ返す) が動かす。同じ約束で話す別のエンジンに替える人は、この文書の約束のサーバーを用意し、行の URL を向ける。

## 実装依頼のプロンプト

次の文面をそのまま AI エージェントに渡せる。

```text
あなたは、AI-Router の「face」行の向こうに置く顔検出サーバーを実装する。AI-Router は次の HTTP API を呼ぶ。この文面だけで実装できる。

[前提]
- HTTP/1.1 のサーバー。AI-Router は redirect (3xx) をたどらず、HTTP プロキシも使わない。接続の時間切れは 5 秒。
- 認証: AI-Router の行に「API キー」があれば、その行の URL への要求すべてに `Authorization: Bearer <鍵>` を付ける。鍵が空なら認証のヘッダは付けない。鍵を確かめるなら、合わない要求は 401 で断る。確かめなくてもよい (その場合はループバックか私的アドレスだけで待ち受け、ファイアウォールで AI-Router の機械だけを通す)。
- 呼び出し元のファイルシステムを前提にしない。要求の本文で受け取った画像だけを読む。

[エンドポイント]
1. GET /api/ai/status  -> 200 JSON。AI-Router は 15 秒ごとに 2 秒の時間切れで呼ぶ。
   {"status": "ok", "face": {"provider": "insightface", "device": "cuda", "loaded": false, "state": "idle", ...}, "loaded": false, "vram_bytes": null}
   - "status" は "ok"。"loaded" (bool) は必須 (最上位): モデルがメモリにあるか。"busy" (bool)・"vram_bytes" (整数 または null) は省いてよい。"vram_bytes" は載っていて分かるときだけ数 (GPU のメモリの量、バイト)。"face" の中身は自由 (参考)。
   - この要求でモデルを載せてはいけない (アイドルで下ろす仕組みが効かなくなる)。推論の最中でも 2 秒以内に答える。本文は 1 MiB まで。
2. POST /api/ai/unload -> 200 {"status": "ok"}。モデルを下ろして GPU のメモリを空ける。載っていなくても成功する。AI-Router は別のモデルに GPU を譲るとき、120 秒の時間切れで送る (失敗しても先へ進む)。推論の最中なら、終わるのを待ってから下ろすか、409 {"error": {"code": "busy", ...}} で断ってよい。
3. POST /api/ai/load -> 200 {"status": "ok"}。前もって載せる。(今の AI-Router は送らない。実装は任意。最初の /api/ai/faces で載せればよい。)
4. POST /api/ai/faces  (multipart/form-data) -> 200 JSON
   - 欄 `images` (ファイル。同じ名前で何枚も。並びが入力の順)・欄 `options` (ファイル名の無い文字の欄。JSON の文字列)。
     options = {"frame_ms": [0, 1500, null]}   画像と同じ数の配列。動画から切った 1 枚の時刻 (ミリ秒の整数)、静止画は null。無い・短いときは null として扱う。
   - 1 回に最大 32 枚・合計 32 MiB (最初の 1 枚はどんな大きさでも入る)。AI-Router は、これを超える枚数を 32 枚ずつに分け、順に送って、答えを入力の順につなぐ。
   - 画像は PNG・JPEG・GIF・WebP・BMP・TIFF のどれか (AI-Router が中身を見て確かめてから、縮めずに呼び手が送ったまま渡す。1 枚 64 MiB まで)。向き (EXIF) を直して RGB で読む。part のファイル名は `image-0`・`image-1`… でログ用。
   - 応答 (200): 入力と同じ数・同じ順の配列。
     {"results": [
       {"faces": [{"frame_ms": 0, "detector_face_id": "insightface:0:0",
                   "bbox_x": 0.25, "bbox_y": 0.2, "bbox_w": 0.3, "bbox_h": 0.4,
                   "confidence": 0.99, "embedding_model": "insightface/buffalo_l", "embedding": [0.01, ...]}]},
       {"faces": []},
       {"error": "failed to read image: ..."} ]}
     - 顔が無い画像は {"faces": []}。1 枚が読めない・失敗したときは、その要素だけ {"error": "文字列"} にし、ほかの画像は答える。
     - bbox_x・bbox_y (左上)・bbox_w・bbox_h は、**送られた画像に対する 0〜1 の比率** (画素ではない。AI-Router は画像を縮めないが、呼び手は縮めた画像を送ってくる)。
     - frame_ms は options の同じ位置の値をそのまま返す。detector_face_id は、画像の中で一意な文字列 ("<エンジン>:<frame_ms または 0>:<顔の通し番号>")。
     - embedding は、L2 正規化した実数の配列 (InsightFace の buffalo_l は 512 次元) と、それを作ったモデル名 embedding_model。顔ベクトルを作れないエンジン (Haar だけ) は、confidence・embedding_model・embedding を null にしてよい。
   - 要素の数が画像の数と違うと、AI-Router は全体を失敗にする。必ず同じ数を返す。
   - 欄 images が 1 つも無い、multipart が壊れているときは 400。

[エラー]
- 2xx でない応答は AI-Router にとって失敗で、呼び手には 502 upstream_error になる (サーバーの言葉は呼び手に出ない)。本体は {"error": {"code": "...", "message": "..."}} が望ましい (message は 1,000 字まで)。このリポジトリの実装は FastAPI の {"detail": "..."} を返し、AI-Router はどちらも読める。コード: 400・401 (鍵が違う)・409 busy・413・500。

[時間切れ・上限]
- /api/ai/faces を AI-Router は 1 回ごとに最長 600 秒待つ。/api/ai/status は 2 秒。/api/ai/unload は 120 秒。
- AI-Router は 1 つの行に同時に 1 件しか送らない。サーバーは複数来ても 1 件ずつ順に処理すればよい。大きな要求の中は、サーバーの都合の大きさ (例 12 枚) に区切って推論してよい。
- 応答の JSON は 16 MiB まで。

[確かめ方]
  curl -s http://127.0.0.1:8602/api/ai/status
  curl -s -F images=@a.jpg -F images=@b.png -F 'options={"frame_ms":[0,1500]}' http://127.0.0.1:8602/api/ai/faces
  curl -s -X POST http://127.0.0.1:8602/api/ai/unload
```

## 概要

呼び手が `POST /v1/faces` (multipart の `images` と `file_id`、`frame_ms`) を送ると、AI-Router は画像を検査し (形式・1 枚 64 MiB・32 枚・合計 128 MiB)、行を選び、GPU の順番待ちを取ってから、行の URL へ `POST /api/ai/faces` を送る。AI-Router の client は、画像を 32 枚・32 MiB ごとに分けて送り、結果を入力の順に連ねる。1 回の要求で結果を返す (ジョブではない)。

## エンドポイント

| 要求 | 応答 | 意味 |
| --- | --- | --- |
| `GET /api/ai/status` | `200 {"status": "ok", "face": {...}, "loaded": bool, "busy": bool?, "vram_bytes": int?}` | 死活とモデルの状態。モデルを載せない |
| `POST /api/ai/unload` | `200 {"status": "ok"}` | モデルを下ろす |
| `POST /api/ai/load` | `200 {"status": "ok"}` | モデルを載せる (今の AI-Router は送らない) |
| `POST /api/ai/faces` | `200 {"results": [...]}` | multipart の `images` ごとの顔 |

`GET /api/ai/about` は、このモードの実装には無い (AI-Router もこの種類では呼ばない)。

## 認証

鍵は行の「API キー」で、あれば `Authorization: Bearer` で送られる ([README.md](README.md#認証))。`apps/ai-worker` は鍵を確かめず、127.0.0.1 でだけ待ち受ける。

## 状態と下ろす

共通の約束は [README.md](README.md#状態と読み込みと下ろす)。AI-Router が `status` から読むのは `loaded`・`busy`・`vram_bytes` の 3 つだけ (`face` の中は読まない)。`apps/ai-worker` は、`{"status": "ok", "face": {...}}` に `loaded` と `vram_bytes` を最上位に足して返す。`face` の中は `provider` (`insightface`・`opencv_cpu_fallback`・`disabled`)・`device`・`loaded`・`state` (`loaded`・`idle`・`fallback`・`unverified`・`disabled`)・`detector_model`・`execution_provider`・`det_size`・`error` など。`unload` は推論の鍵を待つ (進行中の推論が終わってから下ろす。`409` では断らない)。

## 要求と応答

要求:

```text
POST /api/ai/faces HTTP/1.1
Content-Type: multipart/form-data; boundary=...
Authorization: Bearer <鍵>        (行に鍵があるときだけ)

--...
Content-Disposition: form-data; name="images"; filename="image-0"

<画像 1 のバイト列>
--...
Content-Disposition: form-data; name="images"; filename="image-1"

<画像 2 のバイト列>
--...
Content-Disposition: form-data; name="options"

{"frame_ms":[0,1500]}
--...--
```

応答 (200) の例:

```json
{
  "results": [
    {
      "faces": [
        {
          "frame_ms": 0,
          "detector_face_id": "insightface:0:0",
          "bbox_x": 0.25, "bbox_y": 0.2, "bbox_w": 0.3, "bbox_h": 0.4,
          "confidence": 0.99,
          "embedding_model": "insightface/buffalo_l",
          "embedding": [0.0123, -0.0456, 0.0789]
        }
      ]
    },
    { "faces": [] },
    { "error": "failed to read image: cannot identify image file" }
  ]
}
```

- `embedding` は実際には 512 個 (buffalo_l)。上は省略。L2 正規化済み。顔ベクトルを作れない構成 (OpenCV の Haar の代替) は `confidence`・`embedding_model`・`embedding` が `null`、`detector_face_id` は `opencv-haar:<frame_ms>:<番号>`。
- `bbox_*` は 0〜1 の比率で、画素ではない。理由: 検出器は縮めた画像を見るが、呼び手は元の画像から顔を切り出すので、画素は縮尺が変わると意味を失い、比率は残る。
- AI-Router は `results` を中身を読まずにそのまま呼び手へ返す (`POST /v1/faces` の応答も `{"results": [...]}`)。client が確かめるのは、`results` が配列で、要素の数が送った画像の数と同じことだけ。
- `options` に入る欄は `frame_ms` だけ (`POST /v1/clip/image` の `include_perceptual_hash` は clip の種類のもの。[clip.md](clip.md))。
- 呼び手の API は [../ai-router.md](../ai-router.md#ai-サービスの-api) にある。

## ジョブの流れ

無い。1 回の要求で返す。

## エラー

AI-Router は HTTP の状態だけで扱う (本体の形は読まず、ログに先頭が残る)。共通の形は [README.md](README.md#エラーの形) にある。

| HTTP | 意味 |
| --- | --- |
| 400 | 欄 `images` が無い・multipart が壊れている・`options` が JSON でない |
| 401 | 鍵が違う (鍵を確かめるエンジンだけ) |
| 409 | `unload` が推論の最中に来た (断る実装だけ) |
| 500 | モデル全体の失敗 (1 枚だけの失敗は、その要素の `error` にする) |

画像 1 枚の失敗は HTTP の誤りにせず、その要素を `{"error": "..."}` にして 200 で返す (ほかの画像を巻き込まない)。

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| 1 回の要求の画像 | 32 枚・合計 32 MiB まで (最初の 1 枚は大きさを問わない)。超える分は AI-Router が分けて送る |
| `faces` を待つ時間 | 600 秒 (1 回の要求ごと) |
| `status` の時間切れ | 2 秒 (死活の巡回は 15 秒ごと) |
| `unload` の時間切れ | 120 秒 |
| 接続の時間切れ | 5 秒 |
| 画像 1 枚 | 64 MiB まで (呼び手が AI-Router に送れる上限) |
| 応答の JSON | 16 MiB まで (`status` は 1 MiB) |
| 1 行に同時に送る数 | 1 |

## 最小の模擬サーバーと curl での確かめ

標準ライブラリだけの模擬 (顔は画像ごとに 1 つ、固定の値)。

```python
# AI-Router の face 行が話す約束の最小の模擬 (標準ライブラリだけ)。
# 実行: python3 face_mock.py   (127.0.0.1:8602)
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
            self.send_json(200, {"status": "ok", "face": {"provider": "mock", "loaded": LOADED["loaded"]},
                                 "loaded": LOADED["loaded"], "busy": False, "vram_bytes": None})
        else:
            self.send_json(404, {"detail": "not found"})

    def do_POST(self):
        path = urlparse(self.path).path
        body = self.body()
        if path == "/api/ai/unload":
            LOADED["loaded"] = False
            self.send_json(200, {"status": "ok"})
        elif path == "/api/ai/faces":
            fields = parts(self.headers, body)
            images = fields.get("images")
            if not images:
                self.send_json(400, {"detail": "images part is required"})
                return
            options = json.loads((fields.get("options") or [b"{}"])[0] or b"{}")
            frame_ms = options.get("frame_ms") or []
            LOADED["loaded"] = True
            results = []
            for index, image in enumerate(images):
                if not image:
                    results.append({"error": "failed to read image: empty"})  # 1 枚の失敗は、その要素の error。
                    continue
                at = frame_ms[index] if index < len(frame_ms) else None
                results.append({"faces": [{
                    "frame_ms": at,
                    "detector_face_id": "mock:%s:0" % (at or 0),
                    "bbox_x": 0.25, "bbox_y": 0.2, "bbox_w": 0.3, "bbox_h": 0.4,  # 送られた画像に対する 0〜1 の比率
                    "confidence": 0.99,
                    "embedding_model": "mock/face",
                    "embedding": [0.6, 0.8],  # L2 正規化した向き。本物は 512 個
                }]})
            self.send_json(200, {"results": results})  # 入れた順・同じ数
        else:
            self.send_json(404, {"detail": "not found"})


ThreadingHTTPServer(("127.0.0.1", 8602), Handler).serve_forever()
```

別の端末で:

```bash
curl -s http://127.0.0.1:8602/api/ai/status
printf 'abc' > a.png
curl -s -F images=@a.png -F images=@a.png -F 'options={"frame_ms":[0,1500]}' http://127.0.0.1:8602/api/ai/faces
curl -s -X POST http://127.0.0.1:8602/api/ai/faces    # 400 (images が無い)
curl -s -X POST http://127.0.0.1:8602/api/ai/unload
```

つながったら、AI-Router の管理画面で行を足し、`GET /v1/capabilities` の `services` の `faces` が `up` になり、`POST /v1/faces` が通ることを確かめる。

## 管理画面で足す

行の欄は、サービス `face`・URL (例 `http://127.0.0.1:8602`)・API キー (任意)・GPU グループ (既定 `gpu1`) だけで、この種類に固有の欄は無い。共通の手順は [README.md](README.md#管理画面で行を足す) にある。`unload` で下ろせる種類なので、同じ GPU グループに他のモデルと同居できる。

## 出どころ

- `apps/ai-worker/main.py` (`_face_routes`・`_read_images`・`create_app`)・`apps/ai-worker/face_worker.py` (応答の形・正規化した bbox・Haar の代替)
- `apps/backend-rs/core/src/ai_service_client/mod.rs` (`AiService::faces`・`batch`・`batch_ranges`)
- `apps/backend-rs/router/src/vision_api.rs` (呼び手の API・上限・600 秒)
- `apps/backend-rs/router/src/liveness.rs`・`vram.rs` (`status` のどの欄を読むか)
- `docs/ai-service-protocols.md`・`docs/ai-service-lifecycle.json`

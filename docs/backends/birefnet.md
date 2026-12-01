# birefnet: 画像の背景を消す

画像の背景を消す (前景だけを残して透明にする) エンジンを、AI-Router の `birefnet` の行につなぐための仕様です。
種類 (kind) は `background-removal`、用途は「画像」、**AI-Router の独自の約束** (AI サービスの共通の約束 `/api/ai/status`・`load`・`unload` + `GET /api/ai/background-removal`・`POST /api/ai/remove-background`)、family は `background-removal`。行の URL の例は `http://127.0.0.1:8607`。

このリポジトリは、最初のエンジンとして BiRefNet (ZhengPeng7/BiRefNet、MIT) の ONNX の重みを、AI-Router と同じ機械の ai-worker のモードで動かします (systemd のユニット `ai-birefnet`、ポート 8607、ループバックだけ、設定 `INSTALL_AI_BIREFNET`)。通常は自作しません。この文書は、**同じ約束で話す別のエンジンに替える人**のためのものです。同じ機械の中の実装の見本は `apps/ai-worker/birefnet_worker.py`・`birefnet_engine.py` と `main.py` の `_birefnet_routes` です。

呼び手が使う API (`POST /v1/images/background-removal`) は [../api/reference.md](../api/reference.md#317-画像の背景を消す-post-v1imagesbackground-removal) にあります。共通の部分 (つなぎ方・認証・状態・エラーの形) は [README.md](README.md) にあります。この文書は、`birefnet` だけが求めることを書きます。

## 実装依頼のプロンプト

次の文面を、そのまま AI エージェントに渡せます。

```text
あなたは「画像の背景を消すエンジン」の HTTP サーバーを実装する。AI-Router (呼び出し側) は、次の API を呼ぶ。この文面だけで実装を始められる。

## 全体
- 1 枚の画像を受け取り、同じ要求の応答で PNG を返す (ジョブではない)。1 枚は GPU で 1〜2 秒、CPU で 10〜20 秒を目安にする (BiRefNet の general は CPU 6 コアで約 18 秒)。
- 同時に来た要求は、来た順に 1 つずつ処理してよい (AI-Router は同じ GPU グループの中で 1 つずつ送る)。
- 認証: AI-Router が設定の「API キー」を持つ場合だけ、すべての要求に `Authorization: Bearer <鍵>` を付ける。合わなければ 401。鍵を持たない設定では何も付かない。
- リダイレクト (3xx) は返さない。JSON の応答は 1 MiB まで。
- 呼び出し元のファイルシステムを前提にしない。画像は要求の本文で受け取る。

## エンドポイント
| メソッド・パス | 内容 |
| --- | --- |
| GET /api/ai/status | 死活と状態。モデルを載せてはいけない。15 秒ごとに 2 秒の待ちで呼ばれる |
| GET /api/ai/background-removal | 使えるモデルと、受ける画素数の上限。先頭が既定のモデル |
| POST /api/ai/remove-background | 画像 1 枚の背景を消す (multipart/form-data)。200 image/png |
| POST /api/ai/unload | モデルを下ろして GPU のメモリを空ける。200 {"status": "ok"}。下ろしていても成功 |
| POST /api/ai/load | 既定のモデルを載せる。200 {"status": "ok"} |
| GET /api/ai/about | 任意。{"engine", "version", "model", "license", "credits": []} |

## GET /api/ai/status
  {"status": "ok", "loaded": true, "busy": false, "vram_bytes": 1288490188}
loaded (bool、必須) と busy (bool: 処理中は true) を入れる。vram_bytes (載っていて分かるときだけ整数) は任意。

## GET /api/ai/background-removal
  {"models": [{"id": "general", "label": "BiRefNet general", "description": "..."}], "max_pixels": 36000000}
- id: 半角英数と _ . - の 1 から 64 字。label (128 字まで)・description (300 字まで) は省略可。形に合わないモデルは AI-Router が捨てる。先頭が既定のモデル。
- max_pixels: 受ける画像の画素数 (幅 × 高さ) の上限。省略可。

## POST /api/ai/remove-background
multipart/form-data。部品は 2 つ。
- image (ファイル): 呼び手が送った画像をそのまま (PNG・JPEG・GIF・WebP・BMP・TIFF。64 MiB まで)。ファイル名は image.<拡張子>、Content-Type は中身の種類。
- options (テキスト、JSON の文字列): {"output": "rgba"} か {"output": "mask", "model": "matting"}。
  - output: "rgba" = 元の色に、前景の確からしさを透明 (alpha) として付けた RGBA の PNG。"mask" = 透明だけの灰色 (8 bit、L) の PNG (白が前景)。
  - model: GET /api/ai/background-removal の id。無ければ先頭のモデル。
応答: 200、Content-Type: image/png、本体は PNG (先頭 \x89PNG\r\n\x1a\n)。160 MiB まで。
- 出力の大きさは、EXIF の向きを直した後の入力と同じにする (モデルが内部で縮めても、マスクを元の大きさに戻す)。
- 入力が透明を持つなら、元から透明な所は出力でも透明にする (出力の alpha = 推論 × 元の alpha)。
- アニメーションの画像は最初の 1 枚。
断り方 (本体は {"error": {"code", "message"}}): 画素数の上限を超える・本体が大きすぎるは 413 too_large、画像として読めない・空は 415 unsupported_media、知らないモデルは 422 unsupported、options が JSON でない・知らない欄・output が rgba/mask でない・image が無いは 400 invalid_request、エンジンの中の失敗は 500 failed。黙って別のモデルに変えたり縮めたりしてはいけない。

## エラーの形
2xx 以外の本体は {"error": {"code": "<code>", "message": "<説明>"}}。message は 1000 字まで、サービスの場所 (URL・パス) を入れない。

## 守ること
- AI-Router はエンジンの応答を信じない。Content-Type が image/png でない・先頭が PNG の署名でない・160 MiB を超える応答は捨てる。
- 下ろす要求ではメモリを本当に空ける (セッションを捨ててもメモリを持ち続けるランタイムなら、推論を子プロセスで動かし、子を止める)。

## 確かめ方 (BASE=http://127.0.0.1:9000)
  curl -s $BASE/api/ai/status
  curl -s $BASE/api/ai/background-removal
  curl -s -XPOST $BASE/api/ai/remove-background -F 'image=@photo.jpg;type=image/jpeg' -F 'options={"output":"rgba"}' -o cut.png ; file cut.png
  curl -s -XPOST $BASE/api/ai/remove-background -F 'image=@photo.jpg;type=image/jpeg' -F 'options={"output":"mask"}' -o mask.png
  画像でないファイルを送ると 415 {"error": {"code": "unsupported_media", ...}}
```

## 概要

- 呼び手が `POST /v1/images/background-removal` に画像を送ると、AI-Router は中身で画像か確かめ (PNG・JPEG・GIF・WebP・BMP・TIFF、64 MiB まで)、行を選び、GPU の順番を取ってから (最大 10 分待つ)、画像を**そのまま** `POST /api/ai/remove-background` に送ります。AI-Router は画像をデコードしません。デコード・EXIF の向き・画素数の上限は、エンジンの仕事です。
- エンジンの PNG を、そのまま呼び手に返します (`Content-Type: image/png`)。AI-Router は何も預かりません。
- `background_removal_model` を名指した依頼は、巡回で知ったモデルを持つ行を先に選びます。どの行も持たなければ、選んだ行のエンジンが `422 unsupported` で断り、呼び手には `422 engine_rejected` として届きます。

## エンドポイント

| メソッド・パス | いつ呼ばれるか | 応答 |
| --- | --- | --- |
| `GET /api/ai/status` | 15 秒ごとの巡回 (待ち 2 秒)。GPU の予算の読み | 200 の JSON |
| `GET /api/ai/background-removal` | 巡回のたび (待ち 5 秒)。`GET /v1/engines` の `background-removal` になる | 200 `{"models": [...], "max_pixels": n}` |
| `POST /api/ai/remove-background` | 依頼ごと (待ち 300 秒)。ベンチマークでは 2 回 | 200 PNG |
| `POST /api/ai/unload` | 同じ GPU グループを別のモデルに渡すとき | 200。失敗は無視される |
| `POST /api/ai/load` | ベンチマークの前 | 200 |
| `GET /api/ai/about` | 呼びません。任意 | 200 |

## 認証

[README.md](README.md#認証) のとおり、行の API キーがあれば `Authorization: Bearer <鍵>` を付けます (空なら付けない)。同じ機械の ai-worker のモードは鍵を確かめず、ループバックでだけ待ち受けます。別の機械のエンジンに替えるときは、エンジンの側で鍵を確かめ、行に同じ値を書いてください。URL を私的アドレスに限る検査はありません。

## 状態と下ろす

- `GET /api/ai/status` の読み方は [image-gen.md](image-gen.md#状態と下ろす) と同じです (2xx で上がっている・`busy`・`loaded`・`vram_bytes`)。巡回はモデルを載せてはいけません。ai-worker のモードは、これに加えて `background_removal: {"models": [...], "device": "cuda" | "cpu" | null}` を返します (AI-Router は読みません)。
- 下ろすのは `POST /api/ai/unload` です。この種類は「下ろせる」ので、同じ GPU グループに他のサービスを置けます。
- ai-worker のモードは、onnxruntime のセッションを**子のプロセス**に持たせ、下ろす・アイドル (`AI_WORKER_MODEL_IDLE_TIMEOUT`)・失敗・モデルの切り替えのときに子を止めます。onnxruntime は、セッションを捨ててもプロセスの GPU のメモリを返さないからです ([birefnet-onnx-probe-2026-12-01.md](../AI/research/done/birefnet-onnx-probe-2026-12-01.md))。`vram_bytes` は子のプロセスの量で、general のモデルで約 1.2 GB (CUDA の文脈を含む)。
- 装置は写真の AI と同じ `PHOTO_AI_DEVICE_POLICY` (`auto`・`cpu`・`cuda:<n>`) で決まります。CUDA の provider が無ければ CPU で動きます。

## 要求と応答

`GET /api/ai/background-removal`:

```json
{
  "models": [
    { "id": "general", "label": "BiRefNet general", "description": "General-purpose foreground: objects, people, products (1024 x 1024)." },
    { "id": "matting", "label": "BiRefNet matting", "description": "Soft edges: hair, fur and see-through parts (1024 x 1024)." },
    { "id": "lite", "label": "BiRefNet lite", "description": "The general model on the small Swin backbone: faster and lighter, rougher edges (1024 x 1024)." }
  ],
  "max_pixels": 36000000
}
```

AI-Router が読む前に落とすもの: `id` が `[A-Za-z0-9_.-]` の 64 字以内でないモデル。`label` は 128 字、`description` は 300 字に切ります。`max_pixels` が 0 なら「言わない」と同じです。複数の行が答えるとき、`GET /v1/engines` のモデルは全部の行のものを 1 つずつ並べ、`max_pixels` は言った行の小さい方です。

`POST /api/ai/remove-background` は `multipart/form-data` で、部品は次のとおりです。

| 部品 | 内容 |
| --- | --- |
| `image` | ファイル `image.<拡張子>` (Content-Type は AI-Router が中身から決めたもの)。呼び手の画像そのまま、64 MiB まで |
| `options` | テキスト。`{"output": "rgba"}`。呼び手が `background_removal_model` を書いたときは `{"output": "rgba", "model": "<id>"}` |

応答は `200` で `Content-Type: image/png`、本体は PNG です。

| `output` | 出力 |
| --- | --- |
| `rgba` (既定) | 元の色 (RGB) に、前景の確からしさ (0〜255) を alpha として付けた RGBA の PNG |
| `mask` | alpha だけの 8 bit の灰色 (L) の PNG。白が前景、黒が背景 |

どちらも、大きさは EXIF の向きを直した後の入力と同じです。元から透明な所は、出力でも透明です。

ai-worker のモードの処理: 画像を開き (上限を超える画素数は、画素を読む前に `413`)、EXIF の向きを直し、RGB を 1024×1024 に縮めて ImageNet の平均・分散で正規化し、ONNX のモデルに通し、出力 (ロジット) に sigmoid をかけて 0〜255 にし、元の大きさに戻して (双線形) alpha にします。PNG は圧縮の段 3 で書きます。

## エラー

[README.md](README.md#エラーの形) の表のとおりです。この種類で使う code と、呼び手に見える形:

| エンジン | 呼び手 (`POST /v1/images/background-removal`) |
| --- | --- |
| `413 too_large` | `413 image_too_large` |
| `415 unsupported_media` | `415 unreadable_image` |
| `400 invalid_request`・`422 unsupported` (`code` あり) | `422 engine_rejected` (`error.detail` にエンジンの言葉) |
| `500 failed`・答えない・PNG でない・160 MiB を超える | `502 upstream_error` |

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| 送る画像 | 64 MiB まで (AI-Router が中身で画像と確かめたもの) |
| 画素数 (ai-worker のモード) | 36,000,000 (6000×6000) まで |
| 応答の PNG | 160 MiB まで (36 メガピクセルの RGBA は生で 144 MB) |
| JSON の応答 | 1 MiB まで |
| `remove-background` の待ち | 300 秒 (BiRefNet は GPU で約 1.2 秒、CPU 6 コアで general 約 18 秒・lite 約 9 秒) |
| `background-removal` の問い合わせ | 巡回ごと、待ち 5 秒 |
| `status` の巡回 | 15 秒おき、待ち 2 秒 |
| GPU の順番待ち (AI-Router の中) | 10 分 |
| ai-worker のモードの子が答えない | 300 秒で子を止めて `500 failed` |

## 最小の模擬サーバーと curl での確かめ

AI-Router につなぐ前に、作ったサーバーが約束どおり答えるかを確かめるための、標準ライブラリだけの模擬です。画像は読まず、左半分を前景とした 2×2 の PNG を返します。

```python
# AI-Router の birefnet 行 (画像の背景を消す) が話す約束の最小の模擬 (標準ライブラリだけ)。
# 実行: python3 birefnet_mock.py   (127.0.0.1:8607)
import json, struct, zlib
from email.parser import BytesParser
from email.policy import default
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

MODELS = [{"id": "demo", "label": "Demo", "description": "left half is the foreground"}]
loaded = False

def png(mode):
    # 2x2: 左の列が前景。rgba は 8 bit RGBA (色型 6)、mask は 8 bit の灰色 (色型 0)。
    if mode == "mask":
        rows, color = [b"\x00" + bytes([255, 0])] * 2, 0
    else:
        rows, color = [b"\x00" + bytes([200, 30, 30, 255, 200, 30, 30, 0])] * 2, 6
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    header = struct.pack(">IIBBBBB", 2, 2, 8, color, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(b"".join(rows))) + chunk(b"IEND", b"")

class Handler(BaseHTTPRequestHandler):
    def send(self, status, body, kind="application/json"):
        data = body if isinstance(body, bytes) else json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def refuse(self, status, code, message):
        self.send(status, {"error": {"code": code, "message": message}})

    def do_GET(self):
        if self.path.startswith("/api/ai/status"):
            self.send(200, {"status": "ok", "loaded": loaded, "busy": False, "vram_bytes": None})
        elif self.path == "/api/ai/background-removal":
            self.send(200, {"models": MODELS, "max_pixels": 36_000_000})
        else:
            self.refuse(404, "not_found", "no such path")

    def do_POST(self):
        global loaded
        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length)
        if self.path in ("/api/ai/load", "/api/ai/unload"):
            loaded = self.path.endswith("load") and not self.path.endswith("unload")
            return self.send(200, {"status": "ok"})
        if self.path != "/api/ai/remove-background":
            return self.refuse(404, "not_found", "no such path")
        message = BytesParser(policy=default).parsebytes(b"Content-Type: " + self.headers["Content-Type"].encode() + b"\r\n\r\n" + body)
        parts = {part.get_param("name", header="content-disposition"): part for part in message.iter_parts()}
        try:
            options = json.loads(parts["options"].get_content()) if "options" in parts else {}
        except ValueError:
            return self.refuse(400, "invalid_request", "options is not JSON")
        if "image" not in parts:
            return self.refuse(400, "invalid_request", "the image part is required")
        if options.get("output", "rgba") not in ("rgba", "mask"):
            return self.refuse(400, "invalid_request", "output is rgba or mask")
        if options.get("model", "demo") != "demo":
            return self.refuse(422, "unsupported", "unknown model")
        picture = parts["image"].get_payload(decode=True) or b""
        signatures = (b"\x89PNG", b"\xff\xd8\xff", b"GIF8", b"RIFF", b"BM", b"II*\x00", b"MM\x00*")
        if not picture.startswith(signatures):
            return self.refuse(415, "unsupported_media", "the picture cannot be read")
        loaded = True
        self.send(200, png(options.get("output", "rgba")), "image/png")

ThreadingHTTPServer(("127.0.0.1", 8607), Handler).serve_forever()
```

```bash
python3 birefnet_mock.py &
curl -s http://127.0.0.1:8607/api/ai/status
# {"status": "ok", "loaded": false, "busy": false, "vram_bytes": null}
curl -s http://127.0.0.1:8607/api/ai/background-removal
# {"models": [{"id": "demo", ...}], "max_pixels": 36000000}
printf '\x89PNG\r\n\x1a\n' > in.png
curl -s -XPOST http://127.0.0.1:8607/api/ai/remove-background -F 'image=@in.png;type=image/png' -F 'options={"output":"rgba"}' -o cut.png ; file cut.png
# cut.png: PNG image data, 2 x 2, 8-bit/color RGBA, non-interlaced
echo hello > in.txt
curl -s -XPOST http://127.0.0.1:8607/api/ai/remove-background -F 'image=@in.txt' -F 'options={}'
# {"error": {"code": "unsupported_media", "message": "the picture cannot be read"}}  と 415
```

そのあと AI-Router の管理画面で行を足し、`POST /v1/images/background-removal` に画像を送って通しを確かめます ([../api/reference.md](../api/reference.md#317-画像の背景を消す-post-v1imagesbackground-removal))。

## 管理画面で足す

[README.md](README.md#管理画面で行を足す) の手順で、種類 `birefnet` の行を足します。既定の表 (セットアップが入れたサービスの行) が使われるのは、AI-Router の表が空のとき (はじめてのセットアップ) だけです。表がもうある AI-Router に `INSTALL_AI_BIREFNET` で入れたときは、ユニットは動いていても行が無いので、管理画面で足します。

| 欄 | 内容 |
| --- | --- |
| 種類 (`service`) | `birefnet` |
| URL | エンジンの URL (この機械の ai-worker は `http://127.0.0.1:8607`)。`/api/ai/...` の手前まで |
| API キー | エンジンが鍵を確かめるなら同じ値。空なら何も送らない |
| GPU グループ | エンジンの機械の名前。既定は `gpu1` |

この種類に固有の欄はありません。トークンで使うには、方針の `services` に `background-removal` が要ります (セットアップが作る型 `app` のトークンにはある。それより前に作ったトークンは、管理画面で足す)。

## 出どころ

- `apps/backend-rs/core/src/ai_service_client/heavy.rs` (`background_removal`・`remove_background`・`BACKGROUND_REMOVAL_MAX_BYTES`)
- `apps/backend-rs/router/src/background_removal.rs` (呼び手の API)・`engine_info.rs` (`Known::BackgroundRemoval`)・`benchmark/measure.rs` (`background_removal`)
- `apps/backend-rs/router/src/testing.rs` (`Worker` の `remove_background`、約束どおりの見本)
- `apps/backend-rs/contract/src/ai_services.rs` (`Family::BackgroundRemoval`・`ServiceKind::BackgroundRemoval`)・`contract/src/engine.rs` (`BackgroundRemovalModel`・`CutOutput`)
- `apps/ai-worker/birefnet_worker.py`・`birefnet_engine.py`・`main.py` (`_birefnet_routes`)・`models.json` (組 `birefnet`)
- 重み: [ZhengPeng7/BiRefNet](https://github.com/ZhengPeng7/BiRefNet) の Release `v1` と、Hugging Face の [onnx-community/BiRefNet-ONNX](https://huggingface.co/onnx-community/BiRefNet-ONNX) (どちらも MIT)

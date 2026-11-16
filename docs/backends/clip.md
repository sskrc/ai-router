# clip: 画像と文のベクトル (CLIP)

種類 `clip` (サービス名 `clip`・系統 `ai-worker`)。用途の分類は「画像」(写真の意味ベクトル・文からの画像検索・知覚ハッシュ)。**AI-Router の独自の約束**で話す (標準 API は無い。呼び手に出す `POST /v1/clip/image`・`POST /v1/clip/text` も AI-Router の独自 API。文の埋め込みの `POST /v1/embeddings` は別の種類 [embedding.md](embedding.md))。行の URL の例は `http://127.0.0.1:8603`、ポートは 8603。この機械では `apps/ai-worker` の Python (FastAPI) の `clip` モード (ユニット `ai-clip`。モデルは設定 `PHOTO_IMAGE_EMBEDDING_MODEL` が決める CLIP 系) が動かす。同じ約束で話す別のエンジンに替える人は、この文書の約束のサーバーを用意し、行の URL を向ける。

## 実装依頼のプロンプト

次の文面をそのまま AI エージェントに渡せる。

```text
あなたは、AI-Router の「clip」行の向こうに置く画像・文のベクトル化サーバーを実装する。AI-Router は次の HTTP API を呼ぶ。この文面だけで実装できる。

[前提]
- HTTP/1.1 のサーバー。AI-Router は redirect (3xx) をたどらず、HTTP プロキシも使わない。接続の時間切れは 5 秒。
- 認証: AI-Router の行に「API キー」があれば、その行の URL への要求すべてに `Authorization: Bearer <鍵>` を付ける。鍵が空なら認証のヘッダは付けない。鍵を確かめるなら、合わない要求は 401 で断る。確かめなくてもよい (その場合はループバックか私的アドレスだけで待ち受け、ファイアウォールで AI-Router の機械だけを通す)。
- 呼び出し元のファイルシステムを前提にしない。要求の本文で受け取ったものだけを読む。
- 画像のベクトルと文のベクトルは、同じモデルの同じ空間に置く (文のベクトルで画像を検索するため)。

[エンドポイント]
1. GET /api/ai/status  -> 200 JSON。AI-Router は 15 秒ごとに 2 秒の時間切れで呼ぶ。
   {"status": "ok",
    "image_embedding": {"provider": "clip", "model": "openai/clip-vit-base-patch32", "device": "cuda", "loaded": false, "dimension": null, "text_encoder": false},
    "loaded": false, "vram_bytes": null}
   - "status" は "ok"。"loaded" (bool) は必須 (最上位): モデルがメモリにあるか。"busy" (bool)・"vram_bytes" (整数 または null) は省いてよい。"vram_bytes" は載っていて分かるときだけ数 (GPU のメモリの量、バイト)。
   - "image_embedding.model" (空でない文字列) は必須: ベクトルを作るモデルの名前。載っていなくても答える。AI-Router は GET /v1/engines の clip.model としてこれを呼び手に見せ、呼び手 (写真を索引するアプリ) は記録と突き合わせて、モデルが変わったら索引し直す。名前は、モデルが変わるときだけ変わる安定した文字列にする。"dimension" (ベクトルの次元。載っていないとき null)・"text_encoder" (文のベクトルを作れるか) は参考。
   - この要求でモデルを載せてはいけない (アイドルで下ろす仕組みが効かなくなる)。推論の最中でも 2 秒以内に答える。本文は 1 MiB まで。
2. POST /api/ai/unload -> 200 {"status": "ok"}。モデルを下ろして GPU のメモリを空ける。載っていなくても成功する。AI-Router は別のモデルに GPU を譲るとき、120 秒の時間切れで送る (失敗しても先へ進む)。推論の最中なら、終わるのを待ってから下ろすか、409 {"error": {"code": "busy", ...}} で断ってよい。
3. POST /api/ai/load -> 200 {"status": "ok"}。前もって載せる。(今の AI-Router は送らない。実装は任意。最初の要求で載せればよい。)
4. POST /api/ai/embed  (multipart/form-data) -> 200 JSON。画像のベクトル。
   - 欄 `images` (ファイル。同じ名前で何枚も。並びが入力の順)・欄 `options` (ファイル名の無い文字の欄。JSON の文字列)。
     options = {"include_perceptual_hash": true, "frame_ms": [0, null]}
     include_perceptual_hash (bool): false でなければ知覚ハッシュも返す (欄が無ければ true)。AI-Router は必ず true か false を書いて送る。frame_ms は画像と同じ数の配列 (clip では使わなくてよい)。
   - 1 回に最大 32 枚・合計 32 MiB (最初の 1 枚はどんな大きさでも入る)。AI-Router は、これを超える分を 32 枚ずつに分け、順に送って、答えを入力の順につなぐ。画像は PNG・JPEG・GIF・WebP・BMP・TIFF のどれか (AI-Router が中身を見て確かめてから、縮めずに渡す。1 枚 64 MiB まで)。向き (EXIF) を直して RGB で読む。
   - 応答 (200): 入力と同じ数・同じ順の配列。
     {"results": [
        {"image_embedding_model": "openai/clip-vit-base-patch32", "image_embedding": [0.012, ...], "perceptual_hash": "phash64:ffee0011aabb2233"},
        {"error": "failed to read image: ..."} ]}
     - image_embedding: 実数の配列 (L2 正規化したもの。次元はモデルで決まる。どの画像も同じ次元)。image_embedding_model: status の image_embedding.model と同じ文字列。
     - perceptual_hash: 画像の知覚ハッシュ ("phash64:" + 16 桁の小文字 16 進。DCT の 8x8 の低周波を中央値で 2 値にした 64 bit)。include_perceptual_hash が false なら null。
     - 1 枚が読めない・失敗したときは、その要素だけ {"error": "文字列"} にし、ほかの画像は答える。要素の数が画像の数と違うと、AI-Router は全体を失敗にする。
   - 欄 images が 1 つも無い、multipart が壊れているときは 400。
5. POST /api/ai/encode-text  (application/json) -> 200 JSON。文のベクトル (検索の問い合わせ)。
   - 要求: {"texts": ["夕焼けの海", "a cat on a sofa"]}。1〜64 件、各 512 字まで、全部が空白の要求は不可、本文は 1 MiB まで。範囲外は 400。
   - 応答: {"model": "openai/clip-vit-base-patch32", "dimension": 512, "vectors": [[0.01, ...], null]}
     - vectors は texts と同じ数・同じ順。各要素は L2 正規化した実数の配列で、画像のベクトルと同じ空間・同じ次元。文のベクトルを作れない (モデルに文の塔が無い) とき、要素は null でよい。AI-Router は "model" と "vectors" だけを読む ("dimension" は参考)。
   - 検索を待つ人が、画像の大きな推論の後ろに並ばないよう、画像の推論の鍵とは別に処理するとよい。

[エラー]
- 2xx でない応答は AI-Router にとって失敗で、呼び手には 502 upstream_error になる (サーバーの言葉は呼び手に出ない)。本体は {"error": {"code": "...", "message": "..."}} が望ましい (message は 1,000 字まで)。このリポジトリの実装は FastAPI の {"detail": "..."} を返し、AI-Router はどちらも読める。コード: 400・401 (鍵が違う)・409 busy・413・500。

[時間切れ・上限]
- /api/ai/embed を AI-Router は 1 回ごとに最長 600 秒待つ。/api/ai/encode-text は 120 秒。/api/ai/status は 2 秒。/api/ai/unload は 120 秒。
- AI-Router は 1 つの行に同時に 1 件しか送らない。サーバーは複数来ても 1 件ずつ順に処理すればよい。大きな要求の中は、サーバーの都合の大きさ (例 12 枚) に区切って推論してよい。
- 応答の JSON は 16 MiB まで。

[確かめ方]
  curl -s http://127.0.0.1:8603/api/ai/status
  curl -s -F images=@a.jpg -F 'options={"include_perceptual_hash":true}' http://127.0.0.1:8603/api/ai/embed
  curl -s -H 'Content-Type: application/json' -d '{"texts":["a dog"]}' http://127.0.0.1:8603/api/ai/encode-text
  curl -s -X POST http://127.0.0.1:8603/api/ai/unload
```

## 概要

呼び手が `POST /v1/clip/image` (multipart の `images` と `file_id`、`include_perceptual_hash`、`frame_ms`) を送ると、AI-Router は画像を検査し、行を選び、GPU の順番待ちを取ってから、行の URL へ `POST /api/ai/embed` を (32 枚・32 MiB ごとに分けて) 送る。`POST /v1/clip/text` (JSON の `texts`) は `POST /api/ai/encode-text` に当たる。どちらも 1 回の要求で結果を返す (ジョブではない)。

呼び手の索引は、`image_embedding_model` と `GET /v1/engines` の `clip.model` (status の `image_embedding.model`) を記録と突き合わせる。モデルを替えたエンジンは、名前も替えること。

## エンドポイント

| 要求 | 応答 | 意味 |
| --- | --- | --- |
| `GET /api/ai/status` | `200 {"status": "ok", "image_embedding": {"model": ...}, "loaded": bool, "busy": bool?, "vram_bytes": int?}` | 死活とモデルの状態。モデルを載せない |
| `POST /api/ai/unload` | `200 {"status": "ok"}` | モデルを下ろす |
| `POST /api/ai/load` | `200 {"status": "ok"}` | モデルを載せる (今の AI-Router は送らない) |
| `POST /api/ai/embed` | `200 {"results": [...]}` | 画像のベクトルと知覚ハッシュ |
| `POST /api/ai/encode-text` | `200 {"model": ..., "dimension": ..., "vectors": [...]}` | 文のベクトル |

`GET /api/ai/about` は、このモードの実装には無い (AI-Router もこの種類では呼ばない)。

## 認証

鍵は行の「API キー」で、あれば `Authorization: Bearer` で送られる ([README.md](README.md#認証))。`apps/ai-worker` は鍵を確かめず、127.0.0.1 でだけ待ち受ける。

## 状態と下ろす

共通の約束は [README.md](README.md#状態と読み込みと下ろす)。AI-Router が `status` から読むのは `loaded`・`busy`・`vram_bytes` と、`image_embedding.model` (`GET /v1/engines` の `clip.model` を作るため、死活の巡回のたびに読む) だけ。`status` の `image_embedding` の中は、`apps/ai-worker` では `provider` (`clip`・載っていなければ機器の名前)・`model`・`device`・`loaded`・`dimension` (載っていないときは `null`)・`text_encoder`。`unload` は推論の鍵を待つ (進行中の推論が終わってから下ろす。`409` では断らない)。

## 要求と応答

画像のベクトル (要求):

```text
POST /api/ai/embed HTTP/1.1
Content-Type: multipart/form-data; boundary=...
Authorization: Bearer <鍵>        (行に鍵があるときだけ)

--...
Content-Disposition: form-data; name="images"; filename="image-0"

<画像のバイト列>
--...
Content-Disposition: form-data; name="options"

{"include_perceptual_hash":true,"frame_ms":[null]}
--...--
```

応答 (200) の例:

```json
{
  "results": [
    {
      "image_embedding_model": "openai/clip-vit-base-patch32",
      "image_embedding": [0.0123, -0.0456, 0.0789],
      "perceptual_hash": "phash64:ffee0011aabb2233"
    },
    { "error": "failed to read image: cannot identify image file" }
  ]
}
```

(`image_embedding` は実際にはモデルの次元ぶんの数。上は省略。)

文のベクトル:

```text
POST /api/ai/encode-text
Content-Type: application/json

{"texts": ["夕焼けの海", "a cat on a sofa"]}
```

```json
{ "model": "openai/clip-vit-base-patch32", "dimension": 512, "vectors": [[0.011, -0.002, 0.031], [0.004, 0.019, -0.008]] }
```

- AI-Router は `results` を中身を読まずにそのまま呼び手へ返す。client が確かめるのは、`results` が配列で、要素の数が送った画像の数と同じことだけ。呼び手の索引は `image_embedding_model`・`image_embedding`・`perceptual_hash` の名前を読む (欄の名前は呼び手との約束なので変えない)。
- `perceptual_hash` は `phash64:` + 16 桁の 16 進。画像を 32x32 の灰色にして DCT をかけ、左上 8x8 の低周波 (64 個) を、直流を除いた中央値で 1/0 に分けた 64 bit。別の実装が別のハッシュを返すと、呼び手の重複検出がずれるので、同じ作り方にするか、`perceptual_hash` を `null` で答える。
- `encode-text` の `vectors` は、画像のベクトルと同じ空間にある。呼び手はこれをそのままベクトルデータベースの問い合わせに使う。
- 呼び手の API は [../ai-router.md](../ai-router.md#ai-サービスの-api) にある。

## ジョブの流れ

無い。1 回の要求で返す。

## エラー

AI-Router は HTTP の状態だけで扱う (本体の形は読まず、ログに先頭が残る)。共通の形は [README.md](README.md#エラーの形) にある。

| HTTP | 意味 |
| --- | --- |
| 400 | 欄 `images` が無い・multipart が壊れている・`options` が JSON でない・`texts` が空・64 件超・512 字超 |
| 401 | 鍵が違う (鍵を確かめるエンジンだけ) |
| 409 | `unload` が推論の最中に来た (断る実装だけ) |
| 500 | モデル全体の失敗 (1 枚だけの失敗は、その要素の `error` にする) |

`apps/ai-worker` は FastAPI の `{"detail": "..."}` を返す。

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| `embed` の 1 回の要求 | 32 枚・合計 32 MiB まで (最初の 1 枚は大きさを問わない)。超える分は AI-Router が分けて送る |
| `embed` を待つ時間 | 600 秒 (1 回の要求ごと) |
| `encode-text` を待つ時間 | 120 秒 |
| `encode-text` の件数・長さ | `apps/ai-worker` は 64 件・各 512 字・本文 1 MiB まで (下の「食い違い」の注意) |
| `status` の時間切れ | 2 秒 (死活の巡回は 15 秒ごと) |
| `unload` の時間切れ | 120 秒 |
| 接続の時間切れ | 5 秒 |
| 画像 1 枚 | 64 MiB まで (呼び手が AI-Router に送れる上限) |
| 応答の JSON | 16 MiB まで (`status` は 1 MiB) |
| 1 行に同時に送る数 | 1 |

注意: AI-Router の `POST /v1/clip/text` は 256 件・各 1,000 字まで受けるが、`apps/ai-worker` の `encode-text` は 64 件・各 512 字までしか受けず、超えると `400` になる (AI-Router は件数を分けて送らないので、呼び手には `502 upstream_error` になる)。別のエンジンは 256 件・各 1,000 字を受ければ、この差に当たらない。

## 最小の模擬サーバーと curl での確かめ

標準ライブラリだけの模擬 (ベクトルは 4 次元の固定の値)。

```python
# AI-Router の clip 行が話す約束の最小の模擬 (標準ライブラリだけ)。
# 実行: python3 clip_mock.py   (127.0.0.1:8603)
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
MODEL = "mock/clip"
DIMENSION = 4


def vector(seed):
    return [round(((seed + i) % 7 + 1) / 10, 3) for i in range(DIMENSION)]  # 本物は L2 正規化した 512 個ほど


class Handler(Base):
    def do_GET(self):
        if urlparse(self.path).path == "/api/ai/status":
            # image_embedding.model は GET /v1/engines の clip.model になる。
            self.send_json(200, {"status": "ok",
                                 "image_embedding": {"provider": "clip", "model": MODEL, "device": "cpu",
                                                     "loaded": LOADED["loaded"], "dimension": DIMENSION, "text_encoder": True},
                                 "loaded": LOADED["loaded"], "busy": False, "vram_bytes": None})
        else:
            self.send_json(404, {"detail": "not found"})

    def do_POST(self):
        path = urlparse(self.path).path
        body = self.body()
        if path == "/api/ai/unload":
            LOADED["loaded"] = False
            self.send_json(200, {"status": "ok"})
        elif path == "/api/ai/embed":
            fields = parts(self.headers, body)
            images = fields.get("images")
            if not images:
                self.send_json(400, {"detail": "images part is required"})
                return
            options = json.loads((fields.get("options") or [b"{}"])[0] or b"{}")
            with_hash = options.get("include_perceptual_hash", True) is not False
            LOADED["loaded"] = True
            self.send_json(200, {"results": [
                {"image_embedding_model": MODEL, "image_embedding": vector(i),
                 "perceptual_hash": "phash64:0123456789abcdef" if with_hash else None}
                for i, _ in enumerate(images)]})
        elif path == "/api/ai/encode-text":
            texts = json.loads(body or b"{}").get("texts") or []
            if not texts or len(texts) > 64 or any(len(t) > 512 for t in texts):
                self.send_json(400, {"detail": "texts must hold 1 to 64 entries of at most 512 characters"})
                return
            LOADED["loaded"] = True
            self.send_json(200, {"model": MODEL, "dimension": DIMENSION, "vectors": [vector(len(t)) for t in texts]})
        else:
            self.send_json(404, {"detail": "not found"})


ThreadingHTTPServer(("127.0.0.1", 8603), Handler).serve_forever()
```

別の端末で:

```bash
curl -s http://127.0.0.1:8603/api/ai/status
printf 'abc' > a.png
curl -s -F images=@a.png -F 'options={"include_perceptual_hash":false}' http://127.0.0.1:8603/api/ai/embed
curl -s -H 'Content-Type: application/json' -d '{"texts":["a dog","猫"]}' http://127.0.0.1:8603/api/ai/encode-text
curl -s -X POST http://127.0.0.1:8603/api/ai/unload
```

つながったら、AI-Router の管理画面で行を足し、`GET /v1/capabilities` の `services` の `clip` が `up` になり、`GET /v1/engines` の `clip.model` が模擬の名前になり、`POST /v1/clip/image` が通ることを確かめる。

## 管理画面で足す

行の欄は、サービス `clip`・URL (例 `http://127.0.0.1:8603`)・API キー (任意)・GPU グループ (既定 `gpu1`) だけで、この種類に固有の欄は無い。共通の手順は [README.md](README.md#管理画面で行を足す) にある。`unload` で下ろせる種類なので、同じ GPU グループに他のモデルと同居できる。

## 出どころ

- `apps/ai-worker/main.py` (`_clip_routes`・`PhotoEncodeTextRequest`・`MAX_ENCODE_TEXTS`)・`apps/ai-worker/clip_worker.py` (`embed_images_bytes`・`image_perceptual_hash`・`embedding_status`)
- `apps/backend-rs/core/src/ai_service_client/mod.rs` (`AiService::embed`・`encode_text`・`batch`)
- `apps/backend-rs/contract/src/engine.rs` (`EncodedTexts`)
- `apps/backend-rs/router/src/vision_api.rs` (呼び手の API・上限・600 秒・120 秒)
- `apps/backend-rs/router/src/engine_info.rs` (`image_embedding.model` を読む)
- `apps/backend-rs/router/src/liveness.rs`・`vram.rs` (`status` のどの欄を読むか)
- `docs/ai-service-protocols.md`・`docs/ai-service-lifecycle.json`

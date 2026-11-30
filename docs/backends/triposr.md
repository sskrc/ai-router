# triposr: TripoSR (画像から 3D のメッシュ)

- 種類 (kind): `mesh-gen` (画像から 3D のメッシュ)。分類: 動画と 3D。**独自 API** (TripoSR の `api_server.py` の API そのもの。AI-Router の `/api/ai/*` の共通の約束は使わない)。
- サービス名・系統 (family): `triposr`。行の URL の例: `http://<機械>:8000`。GPU: モデルの大きさを `/status` の `vram_reserved_mb` で言う。
- 動かす場所: **AI-Router とは別の機械**。このリポジトリは入れも起こしもしない。行の URL はループバックか私的アドレスだけ。

共通のつなぎ方・認証・タイムアウトは [README.md](README.md) にあります。この文書は、この種類に固有の部分と、エンジンを自作・改造する人のための仕様です。

## 実装依頼のプロンプト

次の文面を、そのまま AI エージェントに渡せます。この文面だけで実装を始められます。

```text
あなたは、AI-Router (GPU とモデルの基盤になるゲートウェイ) の背後に置く「画像から 3D のメッシュを作るエンジン」(TripoSR 互換の HTTP サーバー) を実装する。
AI-Router はこのサーバーに 1 枚の画像を送り、glb か obj のメッシュを受け取る。言語・フレームワークは自由 (FastAPI 推奨)。AI-Router が呼ぶ道は次の 3 つだけ。

## 認証
- 全ての道で、リクエストヘッダ X-API-Key: <鍵> を確かめる。無い・違うは 401。鍵は環境変数 (例 TRIPOSR_API_KEY) で設定し、未設定のまま起動しないのが望ましい。
- AI-Router は鍵があるときだけ X-API-Key を付ける (Authorization: Bearer は送らない)。リダイレクト (3xx) は辿らない。
- HTTPS でなくてよい。信頼できるネットワークの中で動かし、ファイアウォールで AI-Router の機械だけを通す。待ち受けは AI-Router の機械から届くアドレスにする (--host 0.0.0.0 など)。

## 道
GET  /status     死活と状態。モデルを載せない。200 の JSON。AI-Router が 15 秒ごとに 2 秒の待ちで呼ぶ。
    {"device": "cuda:0", "model_in_memory": true, "model_on_gpu": true, "vram_reserved_mb": 3050.0}
    - model_on_gpu (真偽値) は必須。無い・真偽値でないと、AI-Router は壊れた応答として「落ちている」と見る。
    - vram_reserved_mb (MiB の数。小数可) は model_on_gpu が true のときだけ付ける。AI-Router はこれをモデルの大きさとして GPU の順番待ちに渡す。0 以下・無限大・1 TiB を超える数は無視される。
    - 他の欄は読まない (付けてよい)。busy の欄はない。
    - 推論中も答えるのが望ましい。答えなくても、AI-Router は自分が /generate を開けている間は「動いていて忙しい」と見て、落ちたとは扱わない。
POST /generate   メッシュを作る。multipart/form-data。成功まで接続を開けたままにして、終わったら 200 でメッシュのバイト列を返す (同期)。
    フォームの欄 (AI-Router は 5 つを全部送る):
      image             ファイル。PNG か JPEG (AI-Router は PNG を送る。長辺 2048 以下)。ファイル名は "image"、part の Content-Type は image/png。
      format            "glb" か "obj"。
      mc_resolution     整数 32〜320 (Marching Cubes の解像度)。AI-Router の既定は 256。
      remove_background "true" か "false" (文字列)。true なら背景を除く (rembg)。true のとき画像は透明 (RGBA) のまま来る (どこも不透明な画像は RGB で来る)。false のとき透明は灰 (128) に合成した RGB で来る。
      foreground_ratio  小数 0.5〜1.0 (背景を除くときの前景の比率)。AI-Router の既定は 0.85。
    - 範囲外・形の違う欄・画像として読めないものは 400 (黙って値を変えない)。
    - CUDA のメモリが足りなければ、モデルを解放して 507 を返す。AI-Router は mc_resolution を自動では下げない (呼び手が下げて頼み直す)。
    - 応答の Content-Type: glb は "model/gltf-binary"、obj は "text/plain" (charset 付き可。"model/obj" も可)。Content-Length を付ける。
    - glb は: 先頭 "glTF"・版 2・ヘッダの全長 = 実際のバイト数、続くチャンクは (長さ 4 の倍数・16 個以下) で最後までたどってちょうど全長になり、最初が空でない "JSON" チャンク (64 MiB 以下・正しい JSON)。
    - obj は: UTF-8・NUL なし・1 行 64 KiB 以内・2400 万行以内。各行は v, vn, vt, f, l, p, o, g, s, usemtl, mtllib、コメント (#)、空行のどれかで、数と形が正しい (v は数 3〜7 個、vn は 3 個、vt は 1〜3 個、f は 3 個以上の添字)。
      usemtl と mtllib の語は英数字と . _ - だけ (/ や .. を含めない)。頂点と面が 1 つ以上。
    - メッシュは 256 MiB 以下。AI-Router は Content-Length と実際に受けた長さを照らし、違えば失敗にする。
    - 全体の時間切れは 330 秒 (推論と転送の合計)。エンジンにキューはなく、同時の要求は 1 つのロックで直列にしてよい (待っている間は接続を開けておく)。
POST /unload     GPU からモデルを降ろす (full は付けない: RAM に退かせて、次の /generate で素早く戻せるようにする)。
    - 推論中は終わるまで答えない (ロックを待つ)。AI-Router は最大 120 秒 (ある場面では 10 分) 待つ。
    - 200 で /status と同じ形の JSON を返す。model_on_gpu は false でなければならない (true だと AI-Router は「降りていない」と失敗にする)。
    - 本体が JSON でない・model_on_gpu が無い場合も失敗になる。

## エラーの形
- AI-Router は 507 だけを「メモリ不足」(利用者には out_of_memory) と区別する。他の 4xx / 5xx (401・400・422・500) は区別せず「エンジンの失敗」(利用者には engine_failed、本体はログにだけ残す) として扱う。
- 本体は {"detail": "..."} (FastAPI の形) でよい。サービスの場所 (URL・パス) を入れない。

## 守ること
- AI-Router は応答を信じず、上限まで読んで形を確かめる (状態の JSON は 1 MiB、メッシュは 256 MiB)。
- 接続が切れても推論は止まらないエンジンがある (TripoSR 自身がそう)。AI-Router は、応答が来る前に時間切れか切断になったときは、推論がまだ続いているかもしれないと見て、POST /unload (ロックが空くまで答えない) を最大 10 分待ってから次の仕事を始める。ロックを持ったまま答えない /unload を実装しない。
- 生成のあとに残るファイルは、応答を送ったあとに消す。

## 確かめ方 (AI-Router を向ける前に curl で)
  KEY=あなたの鍵; B=http://127.0.0.1:8000
  curl -s -H "X-API-Key: $KEY" $B/status                                   # model_on_gpu を含む JSON
  curl -s -H "X-API-Key: $KEY" -F image=@in.png -F format=glb -F mc_resolution=256 -F remove_background=true -F foreground_ratio=0.85 $B/generate -o out.glb -w '%{http_code} %{content_type}\n'
  head -c 4 out.glb                                                        # glTF
  curl -s -H "X-API-Key: $KEY" -F image=@in.png -F format=obj -F mc_resolution=128 -F remove_background=false -F foreground_ratio=0.85 $B/generate | head   # v / f の行
  curl -s -H "X-API-Key: $KEY" -F image=@in.png -F mc_resolution=9 $B/generate -w ' %{http_code}\n'   # 400
  curl -s -H "X-API-Key: $KEY" -X POST $B/unload                           # model_on_gpu: false
  curl -s -o /dev/null -w '%{http_code}\n' $B/status                       # 鍵なしは 401
全部通ったら、AI-Router の管理画面で service を triposr、URL を上の B、API キーを KEY にした行を足す。
```

## 概要

AI-Router の `triposr` の行は、次の 3 つの場面でエンジンを呼びます。

1. **死活の巡回** (15 秒ごと、2 秒の待ち): `GET /status`。
2. **メッシュを作る**: 呼び手の `POST /v1/jobs` (`kind: "mesh"`) を、AI-Router がジョブとして受け、エンジンの同期の `POST /generate` を 1 本の接続で呼んで包みます。エンジンにジョブの道はありません。
3. **下ろす**: GPU のグループを他のモデルに渡すとき (順番待ちが下ろすとき) と、`/generate` が答えないまま切れたあと、エンジンが空くのを待つとき、`POST /unload`。

画像は、AI-Router が呼び手のファイルをそのまま送らず、画像を読む子のプログラム (`ai_router_image`) が読んで向きを直し、長辺 2,048 以内の **PNG** に書き直したものを送ります (エンジンの PIL・rembg には呼び手のバイトが届きません)。

## エンドポイント

| メソッド・パス | 使い方 | いつ呼ばれるか | 時間切れ |
| --- | --- | --- | --- |
| `GET /status` | 死活・載っているか・モデルの大きさ。モデルを載せない | 15 秒ごとの巡回 | 2 秒 |
| `POST /generate` | メッシュを作る (multipart)。答えが来るまで接続を開けておく | メッシュのジョブごと | 330 秒 |
| `POST /unload` | GPU から降ろす (`full` は付けない) | 順番待ちが下ろすとき・時間切れのあとの待ち | 120 秒 (時間切れのあとの待ちは 10 分) |

`POST /load` はエンジンにありますが、AI-Router は呼びません (`/generate` が自動で載せる想定)。

## 認証

[README.md](README.md#認証) のとおり、行の API キーがあれば **`X-API-Key`** で、行の URL にだけ送ります (この種類は `Authorization: Bearer` ではありません)。鍵が空の行は何も付けません。リダイレクトは辿りません。行の URL は、ループバック・私的アドレス・私的な名前だけです (公開アドレスは設定の保存が `needs_private_address` で断ります)。

- エンジンの鍵 (`TRIPOSR_API_KEY`) と行の「API キー」を同じ値にします。TripoSR は `--no-auth` で認証なしにもできますが、勧めません。
- 認証は鍵 1 つだけで、HTTPS ではありません。向こうの機械では、`--host` を AI-Router の機械から届くアドレスにし (TripoSR の既定は `127.0.0.1`)、ファイアウォールで AI-Router の機械のアドレスだけを通します。
- `GET /status` が `401` のとき、AI-Router の巡回は「HTTP 401」で行を down にします (ラッパーのような「鍵を断られた」の専用の言葉はありません)。

## 状態と下ろす

**状態** (`GET /status`):

| 応答 | AI-Router の読み |
| --- | --- |
| 2xx でない・接続できない・時間切れ | down (理由は「HTTP 状態」か「did not answer」) |
| 2xx で JSON でない・1 MiB 超・`model_on_gpu` が無い・真偽値でない | down (「unexpected reply」) |
| 2xx で `model_on_gpu` がある | up。`loaded` = `model_on_gpu`。`busy` は読まない (不明) |

`vram_reserved_mb` は、`model_on_gpu` が `true` で、有限・0 より大きい・1 TiB (1,048,576 MiB) 以下のときだけ、`× 1024 × 1024` のバイトとして、モデルの大きさ (`vram_bytes`) に使われます。名前からの推測で、実機での確認はまだです (**未確認**)。大きさを言えば、順番待ちは同じ GPU のグループに予算の許す限り一緒に載せられます。言わなければ 1 つずつです。

**待っているあいだは down にしない**: `/status` が推論中に答えなくても (ロックを待つ実装でも)、AI-Router 自身がその行に `/generate` を開けているあいだは、行を「動いていて忙しい」と見ます。次のジョブは `503 model_down` でなく行の順番を待ちます。

**下ろす** (`POST /unload`): 本体なし・`full` なし。モデルは RAM へ退きます。応答は `/status` と同じ形の JSON で、`model_on_gpu` が **`false`** でなければ「降りていない」と失敗にします。推論中は終わるまで答えません (ロックを待つ)。時間切れは 120 秒。

## 要求と応答

### 状態 (`GET /status`)

```json
{
  "device": "cuda:0",
  "model_in_memory": true,
  "model_on_gpu": true,
  "idle_timeout_sec": 0,
  "idle_for_sec": 12.3,
  "vram_allocated_mb": 1608.5,
  "vram_reserved_mb": 3050.0,
  "vram_free_mb": 19677.8,
  "vram_total_mb": 22905.9
}
```

AI-Router が読むのは `model_on_gpu` と `vram_reserved_mb` だけです。

### メッシュを作る (`POST /generate`)

`multipart/form-data`:

| 欄 | 型・範囲 | AI-Router が送る値 |
| --- | --- | --- |
| `image` | ファイル。PNG か JPEG | PNG (`image/png`、ファイル名 `image`)。長辺 2,048 以内。`remove_background` が `true` のとき RGBA (透明を保つ。どこも不透明な alpha は付けず RGB)、`false` のとき灰 (128) に合成した 8 bit RGB |
| `format` | `glb` か `obj` | 呼び手の頼んだもの (既定 `glb`) |
| `mc_resolution` | 整数 32〜320 | 頼まれた値 (既定 256) |
| `remove_background` | `true` か `false` の文字列 | 頼まれた値 (既定 `true`) |
| `foreground_ratio` | 小数 0.5〜1.0 | 頼まれた値 (既定 0.85) |

5 つの欄を、いつも全部送ります。エンジンの範囲に合わない値は、AI-Router が送る前に断ります (呼び手には `400 invalid_params`)。

応答: `200` で、メッシュのバイト列。

| format | `Content-Type` (AI-Router が受けるもの) | AI-Router の保存名・型 |
| --- | --- | --- |
| `glb` | `model/gltf-binary` | `mesh.glb`・`model/gltf-binary` |
| `obj` | `text/plain` (`; charset=...` 可) か `model/obj` | `mesh.obj`・`model/obj` (保存の型は AI-Router が決める) |

形の確かめ (満たさないと失敗):

- `Content-Length` があれば、受け取った長さとちょうど同じ。256 MiB (`[files] max_file_mb` が小さければそちら) を超える応答は、それ以上読まずに失敗。
- glb: 先頭 `glTF`・版 2・ヘッダの全長が受け取った大きさ。チャンクは長さが 4 の倍数で、16 個まで、最後までたどってちょうど全長になる。最初のチャンクは種別 `JSON` で、空でなく、64 MiB まで、JSON の文法として正しい。
- obj: NUL なし・UTF-8・1 行 64 KiB 以内・2,400 万行以内。各行は次のどれか。
  - `v` (数 3〜7 個)・`vn` (数 3 個)・`vt` (数 1〜3 個)
  - `f` (添字 3 個以上。`7`・`7/1`・`7//2`・`7/1/2`・負の添字)・`l` (2 個以上)・`p` (1 個以上)
  - `o`・`g`・`s`・コメント (`#`)・空行
  - `usemtl`・`mtllib` (語は英数字と `._-` だけで、`/`・`..` を含まない)
  - 頂点と面が 1 つ以上。これ以外の行 (未知のキーワード) があると失敗。

## ジョブの流れ

エンジンの側にジョブの道はありません。1 本の同期の要求です。AI-Router の側では次のように流れます (呼び手のジョブの `stage` は `uploading`・`generating`・`receiving`。進み具合はありません)。

1. `POST /generate` を送る (本体の送信中が `uploading`、送り終えて答えを待つ間が `generating`、応答が始まったら `receiving`)。
2. 応答が来たら、本体を 1 つずつ受け取ってファイルに書き、形を確かめ、保存する。
3. **取り消し**: エンジンには取り消しの道がなく、接続を切っても推論は止まりません。AI-Router は呼び手が取り消しても `/generate` の要求を中断せず、**要求が返る (答え・切断・時間切れ) まで行の枠とモデルの使用を手放しません**。ジョブの記録と出力は即座に消えますが、同じ行の次のジョブや同じ GPU の別のモデルは、エンジンの要求が終わってから始まります。要求を送る前に取り消されたジョブは、何も送りません。
4. **答えが来ないまま時間切れ (330 秒)・切断**: エンジンはまだ推論中かもしれません。AI-Router は `POST /unload` (ロックが空くまで答えない) を最大 10 分待ってから順番を手放し、ジョブは `engine_failed` で終わります。待っても空かなければログに残して諦めます。**応答が始まったあと**の失敗 (本体が遅い・途中で切れる・HTTP の誤り・形の違う出力) は、推論が終わっているので待ちません。接続できなかったときも待ちません。
5. `507` は、メモリ不足としてジョブが `out_of_memory` で終わります。`mc_resolution` を自動で下げて送り直すことはしません。

## エラー

AI-Router の読み方:

| 応答 | AI-Router の読み |
| --- | --- |
| `GET /status`・`POST /unload` が 2xx でない | 失敗 (理由は `HTTP <状態>`) |
| `POST /generate` が `507` | `out_of_memory` (呼び手が解像度を下げて頼み直す) |
| `POST /generate` が 507 以外の 2xx でない (`401`・`400`・`422`・`500` など) | `engine_failed`。本体の先頭 200 字がログに残る (制御文字は空白にして 1 行) |
| 2xx だが `Content-Type`・長さ・形が約束と違う | `engine_failed` |

- `401`・`400`・`422` は、AI-Router は区別しません (どれも `engine_failed`)。エンジンの本体の文は呼び手に出さず、ログに行の id と一緒に残します。
- 本体は `{"detail": "..."}` でかまいません (`error.code` などは読みません)。

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| 接続の待ち | 5 秒 |
| `GET /status` (巡回) | 2 秒 |
| `POST /generate` (推論と転送の合計) | 330 秒 |
| `POST /unload` (順番待ちが下ろすとき) | 120 秒 |
| 時間切れのあとの `POST /unload` の待ち | 最大 10 分 |
| 送る画像 | PNG で最大 64 MiB・長辺 2,048 以内 |
| メッシュ 1 つ | 256 MiB (`[files] max_file_mb` が小さければそちら) |
| glb の JSON チャンク | 64 MiB・チャンク 16 個まで |
| obj | 1 行 64 KiB・2,400 万行まで |
| `/status` の JSON | 1 MiB |
| `mc_resolution` | 32〜320 |
| `foreground_ratio` | 0.5〜1.0 |

リトライ: 送り直しません。`/generate` が 507 でも自動では解像度を変えません。

## 最小の模擬サーバーと curl での確かめ

Python の標準ライブラリだけの骨です (推論の代わりに三角形のメッシュを返します)。`tri.py` として保存して動かします。

```python
import json, os, struct, threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from email.parser import BytesParser
from email.policy import HTTP

KEY = os.environ.get("TRIPOSR_API_KEY")       # 未設定なら認証なし (本物は設定を勧める)
lock = threading.Lock()                       # 本物と同じ: 推論とロード/アンロードは 1 つのロック
state = {"on_gpu": False}

def status():
    body = {"device": "cuda:0", "model_in_memory": True, "model_on_gpu": state["on_gpu"]}
    if state["on_gpu"]:
        body["vram_reserved_mb"] = 3050.0
    return body

def glb():
    js = b'{"asset":{"version":"2.0"}}'
    js += b" " * (-len(js) % 4)                # チャンクの長さは 4 の倍数
    total = 12 + 8 + len(js)
    return b"glTF" + struct.pack("<II", 2, total) + struct.pack("<I", len(js)) + b"JSON" + js

OBJ = b"o mesh\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n"

class H(BaseHTTPRequestHandler):
    def send(self, code, body, ctype="application/json"):
        data = body if isinstance(body, bytes) else json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def ok(self):
        if KEY and self.headers.get("X-API-Key") != KEY:
            self.send(401, {"detail": "invalid or missing API key"})
            return False
        return True

    def do_GET(self):
        if self.ok():
            self.send(200, status()) if self.path == "/status" else self.send(404, {"detail": "not found"})

    def do_POST(self):
        if not self.ok():
            return
        path = self.path.split("?")[0]
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if path == "/load":
            with lock:
                state["on_gpu"] = True
            return self.send(200, status())
        if path == "/unload":
            with lock:                          # 推論中は終わるまでここで待つ
                state["on_gpu"] = False
            return self.send(200, status())
        if path == "/generate":
            msg = BytesParser(policy=HTTP).parsebytes(
                b"Content-Type: " + self.headers["Content-Type"].encode() + b"\r\n\r\n" + body)
            fields = {p.get_param("name", header="content-disposition"): p.get_payload(decode=True)
                      for p in msg.iter_parts()}
            try:
                fmt = fields.get("format", b"glb").decode()
                res = int(fields.get("mc_resolution", b"256"))
                ratio = float(fields.get("foreground_ratio", b"0.85"))
                assert fmt in ("glb", "obj") and 32 <= res <= 320 and 0.5 <= ratio <= 1.0
                assert fields.get("image")
            except Exception:
                return self.send(400, {"detail": "format, mc_resolution or foreground_ratio is out of range, or the image is invalid"})
            with lock:
                state["on_gpu"] = True
                # ここで推論 (本物は数十秒) して、終わってから 200 を返す
            if fmt == "obj":
                return self.send(200, OBJ, "text/plain; charset=utf-8")
            return self.send(200, glb(), "model/gltf-binary")
        self.send(404, {"detail": "not found"})

ThreadingHTTPServer(("0.0.0.0", int(os.environ.get("PORT", "8000"))), H).serve_forever()
```

```sh
TRIPOSR_API_KEY=k2 python3 tri.py &
B=http://127.0.0.1:8000; H='X-API-Key: k2'

curl -s -H "$H" $B/status                      # {"device": "cuda:0", "model_in_memory": true, "model_on_gpu": false}
curl -s -H "$H" -F image=@in.png -F format=glb -F mc_resolution=256 -F remove_background=true -F foreground_ratio=0.85 \
  $B/generate -o out.glb -w '%{http_code} %{content_type}\n'     # 200 model/gltf-binary
head -c 4 out.glb                              # glTF
curl -s -H "$H" -F image=@in.png -F format=obj -F mc_resolution=128 $B/generate    # o mesh / v ... / f 1 2 3
curl -s -H "$H" -F image=@in.png -F mc_resolution=9 $B/generate -w ' %{http_code}\n'   # 400
curl -s -H "$H" -X POST $B/unload              # {"device": ..., "model_on_gpu": false}
curl -s -o /dev/null -w '%{http_code}\n' $B/status               # 401
```

これは上の骨で実際に確かめた手順です (`in.png` は任意の PNG)。模擬の `remove_background` は読んでいません。本物のエンジンは、推論を `lock` の中で行い、`mc_resolution` に応じて `507` を返し、`/status` に `vram_reserved_mb` を付けます。

## 管理画面で足す

[README.md](README.md#管理画面で行を足す) のとおり、管理画面で行を足します。この種類の欄:

| 欄 | 値 |
| --- | --- |
| service | `triposr` |
| URL | `http://<機械>:8000` (私的アドレス・ループバックだけ) |
| API キー | エンジンの `TRIPOSR_API_KEY` と同じ値 |
| GPU グループ | 既定は `gpu1`。別の機械なら、その機械の名前 (例 `remote1`) |
| `license_note` | 任意。エンジンの版とライセンス (TripoSR は MIT) など。200 字まで |

モデルの欄・同時に取る数の欄はありません。エンジンのロックのため、1 つずつ処理されます。呼び手が使う道は `POST /v1/jobs` の `kind: "mesh"` で、`params` は `format`・`mc_resolution`・`remove_background`・`foreground_ratio` です ([../ai-router.md](../ai-router.md#別の機械のエンジン-tts-wrappertriposrtrellis2hyperflow))。

## 出どころ

実装は、`apps/backend-rs/core/src/ai_service_client/triposr.rs` (道・読み方・メッシュの検査)・`own_api.rs` (状態・下ろす)・`mock_triposr.rs` (約束どおりの見本)・`apps/backend-rs/router/src/mesh_job.rs` (ジョブ・画像の整え・取り消し・時間切れのあとの待ち)・`liveness.rs` (巡回)・`apps/backend-rs/core/src/config.rs` と `ai_backends.rs` (行の欄・私的アドレスの検査)。仕様の文書は [../ai-service-protocols.md](../ai-service-protocols.md) の「`triposr`」、エンジンの API の写しは `docs/NewBackends/TrippoSR.md`。

# embedding: 文の埋め込み (OpenAI 互換の `/v1/embeddings`)

種類 `embedding` (サービス名 `embedding`・系統 `embedding`)。用途の分類は「文章」(文のベクトル。検索・RAG の索引)。**標準 API を求める**: OpenAI 互換の `POST /v1/embeddings`。ただし、この機械の GPU を使う行は、載せ下ろしのために **AI サービスの `/api/ai/{status,load,unload,about}` も話すこと**を求める (話さないサーバーは使えない)。行の URL の例は `http://127.0.0.1:6900`、ポートは 6900。この機械では Rust の `embedding_service` (ユニット `ai-embedding`、BGE-M3 を `llama-server --embedding` の子で動かす) が動かす。公開 API (OpenAI など) の行も置ける (下の「2 種類の行」)。

## 実装依頼のプロンプト

次の文面をそのまま AI エージェントに渡せる。

```text
あなたは、AI-Router の「embedding」行の向こうに置く文の埋め込みサーバーを実装する。AI-Router は次の HTTP API を呼ぶ。この文面だけで実装できる。

[前提]
- HTTP/1.1 のサーバー。JSON は UTF-8。AI-Router は redirect (3xx) をたどらず、HTTP プロキシも使わない。接続の時間切れは 5 秒。
- 行の URL は `http://host:port` でも `http://host:port/v1` でも書ける。AI-Router は、URL の末尾が `/v1` なら二重に付けず、`<URL>/v1/embeddings` を呼ぶ。`/api/ai/*` は URL の直下 (`<URL>/api/ai/status`) に置く (URL が `/v1` で終わると `/v1/api/ai/status` になるので、AI-Router の機械のサービスの行は `/v1` なしの URL を書く)。
- 認証: このサーバーが AI-Router と同じ機械か私的アドレスにあるときは、AI-Router は鍵を送らない (行に鍵があっても送らない)。ループバックか私的アドレスだけで待ち受け、ファイアウォールで AI-Router の機械だけを通す。公開アドレスの名前に鍵つきで置く行は「公開 API」として扱われ、`Authorization: Bearer <鍵>` が付き、`/api/ai/*` は呼ばれない (下の別の節)。

[エンドポイント]
1. POST /v1/embeddings  (application/json) -> 200 JSON
   要求: {"input": ["文 1", "文 2"], "encoding_format": "float", "embd_normalize": 2}
   - input は文字列の配列で、AI-Router は 1 回に最大 16 件を送る。1 件の文字列も受ける。空の配列・文字列でない要素 (トークンの配列 [[1,2]] など)・64 件を超える件数は 400 で断る。本文は 8 MiB まで。
   - encoding_format は "float" (AI-Router は必ずこれを送る)。embd_normalize: 2 は「L2 正規化したベクトルで返せ」の意味 (llama.cpp の欄)。守ること: ベクトルは L2 正規化して返す (呼び手が cosine のしきい値を決めるため)。
   - model・dimensions・user は送らない (AI-Router の呼び出しにこれらは無い)。
   - 応答 (200):
     {"object": "list", "model": "bge-m3", "data": [{"object": "embedding", "index": 0, "embedding": [0.01, ...]}, ...], "usage": {"prompt_tokens": 12, "total_tokens": 12}}
     - data は input と同じ件数。各要素は "embedding" (有限の実数の空でない配列) を持つ。"index" (0 から。重複・範囲外は不可) は省いてよく、省くと並びが順番になる。全要素の次元が同じで、時間がたっても同じ (モデルの次元は 1 つ。AI-Router は 1 回の答えの中の次元の一致を確かめ、`embedding_service` は前の答えと次元が違えば失敗にする)。
     - "model" (文字列、省いてよい) はモデルの名前。"usage.prompt_tokens" (整数、省いてよい) は読んだトークン数。
     - 応答は 16 MiB まで。NaN・無限大を含めてはいけない。
   - 400 (入力が不正)・413 (長すぎる)・422 は「その入力は受けられない」の意味で、AI-Router は呼び手に 400 input_rejected を返す。それ以外の失敗は 502 になる。
2. GET /api/ai/status  -> 200 JSON。AI-Router は 15 秒ごとに 2 秒の時間切れで呼ぶ。
   {"status": "ok", "mode": "embedding", "enabled": true, "loaded": false, "busy": false, "model": "bge-m3-q8_0.gguf", "vram_bytes": null}
   - "status" は "ok"。"loaded" (bool) は必須: モデル (子のプロセス) がメモリにあるか。"busy" (bool)・"vram_bytes" (整数 または null) は省いてよい。"vram_bytes" は載っていて分かるときだけ数 (GPU のメモリの量、バイト)。CPU で動かすときは null。
   - この要求でモデルを載せてはいけない。推論の最中でも 2 秒以内に答える (推論の鍵を待たない)。本文は 1 MiB まで。
   - このパスが 404 のサーバー (素の llama-server・Ollama・TEI など) は、AI-Router が「埋め込みのサービスではない」と見て下がり扱いにする。使えない。
3. POST /api/ai/unload -> 200 {"status": "ok"}。モデルを下ろして GPU のメモリを空ける。載っていなくても成功する。進行中の要求が終わるのを待ってから止め、返ったときプロセスは無い (409 で断らない)。AI-Router は別のモデルに GPU を譲るとき、120 秒の時間切れで送る。
4. POST /api/ai/load -> 200 {"status": "ok", "loaded": true, "busy": false}。前もって載せる。(今の AI-Router は送らない。最初の /v1/embeddings で載せればよい。載せるのに数秒かかる。)
5. GET /api/ai/about -> 200 {"engine": "llama.cpp", "version": "", "model": "BAAI/bge-m3 (GGUF, Q8_0)", "license": "MIT", "credits": [{"text": "...", "url": "https://..."}]}。(今の AI-Router は呼ばない。持っておくとよい。credits は 32 行まで・text は 500 字まで。)

[守ること]
- モデルは使うときに載せ (最初の /v1/embeddings か load)、使われなくなったら下ろす。アイドルで下ろす時間は自分で決める (このリポジトリの実装は最後の要求から 600 秒)。下ろしたあとの最初の要求は、載せるぶん数秒遅れてよい。
- AI-Router は 1 つの行に同時に 1 件しか送らない (行の `max_parallel` 既定 1)。サーバーは 1 件ずつ順に処理すればよい (llama-server の --parallel 1 と同じ)。
- 子のプロセス (llama-server など) を持つ場合、unload は子を殺してメモリが戻ったことを保証する。

[エラー]
- 2xx でない応答の本体は {"error": {"code": "...", "message": "..."}} が望ましい (code は invalid_request・too_large・failed・unauthorized など。message は 1,000 字までで、URL やパスを入れない)。AI-Router は HTTP の状態だけで扱う。

[時間切れ・上限]
- /v1/embeddings を AI-Router は 1 回 (16 件) ごとに最長 300 秒待つ。/api/ai/status は 2 秒。/api/ai/unload は 120 秒。

[確かめ方]
  curl -s http://127.0.0.1:6900/api/ai/status
  curl -s -H 'Content-Type: application/json' -d '{"input":["猫","dog"],"encoding_format":"float","embd_normalize":2}' http://127.0.0.1:6900/v1/embeddings
  curl -s -X POST http://127.0.0.1:6900/api/ai/unload
data が 2 件・同じ次元・L2 ノルムが 1 であること。unload のあと status の loaded が false になること。
```

## 概要

呼び手の `POST /v1/embeddings` (OpenAI の形) を AI-Router が受けると、`model` で行を選び (行の `id`、なければ行の `model`)、入力を 16 件ずつに切り、行ごとの待ち列で順に、GPU の順番待ちを取ってから、行の URL へ `POST /v1/embeddings` を送る。結果をつなぎ直して、OpenAI の応答の形で返す (`float` でも `base64` でも。`base64` への変換は AI-Router がする)。呼び手に出す `model` は行の `model` (行に書くこと。サーバーが言う名前は読み込んだファイルの名前になることがある)。

## 2 種類の行

行 (サービス `embedding`) は、URL と鍵で 2 つのどちらかになる。

| | AI-Router の機械のサービス・他のノードの `ai-embedding` | 公開 API の行 |
| --- | --- | --- |
| 見分け | URL がループバック・私的アドレス・ローカルの名前、または鍵が無い | URL が公開アドレス (または私的な接尾辞を持たない名前) **かつ** 鍵がある |
| 鍵 | 送らない | `Authorization: Bearer <鍵>` を行の URL にだけ送る |
| 死活 | `GET /api/ai/status` (404 は「埋め込みのサービスではない」で下がり) | `GET <URL>/v1/models` (URL が `/v1` で終わるなら `<URL>/models`。OpenAI の一覧。形は読まず、成功すれば上がり) |
| 呼び出し | `{"input": [...], "encoding_format": "float", "embd_normalize": 2}` | `{"input": [...], "encoding_format": "float"}` (`embd_normalize` は含まない素の呼び出し) |
| 載せ下ろし | `/api/ai/unload` で下ろす。GPU の順番待ちの表に載る | 何も送らない。GPU を使わず、表に載らない |

どちらの呼び出しにも、`model`・`dimensions` は付かない。公開 API の行 (たとえば `https://api.openai.com/v1`) では、本物の OpenAI は `model` を必須にするため、このままでは断られる可能性がある (未確認。実装は `model` を送らない。`ai-router.md` は「素の OpenAI の呼び出し」と書く)。`model` を要求しないサーバーを公開 API の行に置くのが、今の実装で確実な使い方。

## エンドポイント

| 要求 | 応答 | 意味 |
| --- | --- | --- |
| `POST /v1/embeddings` | `200 {"object": "list", "model": ..., "data": [...], "usage": {...}}` | 文のベクトル。標準 API (OpenAI) |
| `GET /api/ai/status` | `200 {"status": "ok", "mode": "embedding", "loaded": bool, "busy": bool?, "vram_bytes": int?, ...}` | 死活とモデルの状態。モデルを載せない |
| `POST /api/ai/unload` | `200 {"status": "ok"}` | モデルを下ろす (進行中の要求を待つ) |
| `POST /api/ai/load` | `200 {"status": "ok", "loaded": true, "busy": bool}` | モデルを載せる (今の AI-Router は送らない) |
| `GET /api/ai/about` | `200 {"engine", "version", "model", "license", "credits"}` | エンジンの名前・ライセンス (今の AI-Router は呼ばない) |

公開 API の行は、`POST /v1/embeddings` と `GET /v1/models` だけで足りる。

## 認証

AI-Router の機械のサービスは鍵を取らず、ループバックで待ち受け、鍵が行にあっても **送らない**。公開 API の行だけ、行の鍵を `Authorization: Bearer` で行の URL にだけ送る ([README.md](README.md#認証))。

## 状態と下ろす

共通の約束は [README.md](README.md#状態と読み込みと下ろす)。この種類の違い:

- `status` に `"mode": "embedding"` と、`"enabled"` (モデルが設定されているか)、`"model"` (モデルのファイル名) が出る。AI-Router が読むのは `loaded`・`busy`・`vram_bytes`。`up` は「サービスが答える」の意味で、モデルが載っているかは言わない。
- `vram_bytes` は子の `llama-server` が使っている量。CPU で動かす (`AI_EMBEDDING_NATIVE_GPU_LAYERS` を 0 にする) と `null` で、行を GPU とは別の自分だけのグループに置く。
- `load` と最初の `POST /v1/embeddings` が子を起こす (数秒かかる)。起動に失敗すると 500 `failed`。失敗が続くと、次の試しまで 5 秒から最大 60 秒の間隔をあける。
- `unload` は進行中の要求が終わるのを待ってから子を止める。返ったときプロセスは無い。起動の途中の `unload` は、起動を打ち切る。
- アイドル (既定 600 秒。環境の `AI_EMBEDDING_MODEL_IDLE_TIMEOUT`、0 以下で下ろさない) で、サービスが自分で子を止める。

## 要求と応答

要求 (AI-Router の機械のサービスの行):

```json
{ "input": ["文 1", "文 2"], "encoding_format": "float", "embd_normalize": 2 }
```

応答 (200):

```json
{
  "object": "list",
  "model": "bge-m3-q8_0.gguf",
  "data": [
    { "object": "embedding", "index": 0, "embedding": [0.0123, -0.0456, 0.0789] },
    { "object": "embedding", "index": 1, "embedding": [0.0045, 0.0191, -0.0083] }
  ],
  "usage": { "prompt_tokens": 12, "total_tokens": 12 }
}
```

AI-Router が読む欄と、確かめること:

| 欄 | 扱い |
| --- | --- |
| `data` | 配列で、件数が `input` と同じ。違うと失敗 |
| `data[].embedding` | 有限の実数 (f32 に収まる) の空でない配列。全要素で同じ長さ。そうでなければ失敗 |
| `data[].index` | 省いてよい (順番になる)。あれば、重複・範囲外は失敗。答えがばらばらの順でも、AI-Router は `index` で並べ直す |
| `model` | 省いてよい。呼び手に出す `model` は行の `model` が先で、これは行に `model` が無いときの代わり |
| `usage.prompt_tokens` | 省いてよい (無ければ 0)。呼び手の応答の `usage` に使う |

呼び手へ出す応答の `model`・`usage` と、呼び手の欄 (`encoding_format`・`dimensions` の扱い、2,048 件まで、16 MiB まで) は [../ai-router.md](../ai-router.md#post-v1embeddings) にある。`dimensions` は AI-Router が断る (サーバーには届かない)。

## ジョブの流れ

無い。1 回の要求で返す。

## エラー

共通の形は [README.md](README.md#エラーの形) にある。AI-Router は HTTP の状態で分ける (`embedding_service` の本体は `{"error": {"code", "message"}}`)。

| HTTP | AI-Router の扱い | `embedding_service` の `code` |
| --- | --- | --- |
| 400・413・422 | 入力を受けない (呼び手へ `400 input_rejected`。同じ呼び出しを繰り返さない) | `invalid_request` (400)・`too_large` (413) |
| 401 | 失敗 (呼び手へ `502 upstream_error`) | `unauthorized` (鍵を確かめるサーバーだけ) |
| 404 | 死活の巡回では「埋め込みのサービスではない」と見て下がり。呼び出しでは失敗 | |
| 500・502 ほか | 失敗 (呼び手へ `502 upstream_error`)。本体の先頭 300 字がログに残る | `failed` (モデルが載らない・子が答えない・答えがベクトルでない) |

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| AI-Router が 1 回に送る件数 | 16 (呼び手の 1 要求が最大 2,048 件でも、16 件ずつに分けて順に送る) |
| `embedding_service` が受ける件数・本文 | 64 件・8 MiB まで |
| `POST /v1/embeddings` を待つ時間 | 300 秒 (1 回ごと。`embedding_service` が子を待つのは 330 秒) |
| `status` の時間切れ | 2 秒 (死活の巡回は 15 秒ごと) |
| `unload` の時間切れ | 120 秒 |
| 接続の時間切れ | 5 秒 |
| 応答の JSON | 16 MiB まで (`status` は 1 MiB) |
| 1 行に同時に送る数 | 行の `max_parallel` (既定 1)。`embedding_service` の子は `--parallel 1` なので 1 のまま |
| 順番待ちの最長 | 600 秒 (AI-Router の中。過ぎると呼び手へ `503 model_busy`) |

## 最小の模擬サーバーと curl での確かめ

標準ライブラリだけの模擬 (ベクトルは入力の SHA-256 から作る 8 次元の L2 正規化した値)。

```python
# AI-Router の embedding 行が話す約束の最小の模擬 (標準ライブラリだけ)。
# 実行: python3 embedding_mock.py   (127.0.0.1:6900)
import hashlib
import json
import math
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

STATE = {"loaded": False}
MODEL = "mock-embed"
DIMENSION = 8


def vector(text):
    digest = hashlib.sha256(text.encode()).digest()
    raw = [digest[i] - 127.5 for i in range(DIMENSION)]
    norm = math.sqrt(sum(x * x for x in raw))
    return [x / norm for x in raw]  # embd_normalize: 2 (L2 正規化) を頼まれる


class Handler(BaseHTTPRequestHandler):
    def send_json(self, status, body):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path == "/api/ai/status":
            self.send_json(200, {"status": "ok", "mode": "embedding", "loaded": STATE["loaded"], "busy": False, "model": MODEL, "vram_bytes": None})
        elif self.path == "/api/ai/about":
            self.send_json(200, {"engine": "mock", "version": "1", "model": MODEL, "license": "MIT", "credits": []})
        else:
            self.send_json(404, {"error": {"code": "not_found", "message": self.path}})

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", "0")))
        if self.path == "/api/ai/unload":
            STATE["loaded"] = False
            self.send_json(200, {"status": "ok"})
        elif self.path == "/api/ai/load":
            STATE["loaded"] = True
            self.send_json(200, {"status": "ok", "loaded": True, "busy": False})
        elif self.path == "/v1/embeddings":
            try:
                texts = json.loads(body)["input"]
            except (ValueError, KeyError, TypeError):
                texts = None
            if isinstance(texts, str):
                texts = [texts]
            if not isinstance(texts, list) or not texts or len(texts) > 64 or not all(isinstance(t, str) for t in texts):
                self.send_json(400, {"error": {"code": "invalid_request", "message": "input is a text or a list of texts"}})
                return
            STATE["loaded"] = True  # 最初の要求でモデルを載せる
            tokens = sum(len(t.split()) for t in texts)
            self.send_json(200, {
                "object": "list",
                "model": MODEL,
                "data": [{"object": "embedding", "index": i, "embedding": vector(t)} for i, t in enumerate(texts)],
                "usage": {"prompt_tokens": tokens, "total_tokens": tokens},
            })
        else:
            self.send_json(404, {"error": {"code": "not_found", "message": self.path}})


ThreadingHTTPServer(("127.0.0.1", 6900), Handler).serve_forever()
```

別の端末で:

```bash
curl -s http://127.0.0.1:6900/api/ai/status
curl -s -H 'Content-Type: application/json' \
  -d '{"input":["猫","dog"],"encoding_format":"float","embd_normalize":2}' http://127.0.0.1:6900/v1/embeddings
curl -s -H 'Content-Type: application/json' -d '{"input":[]}' http://127.0.0.1:6900/v1/embeddings   # 400
curl -s -X POST http://127.0.0.1:6900/api/ai/unload
```

つながったら、AI-Router の管理画面で行を足し (サービス `embedding`・URL `http://127.0.0.1:6900`・`model` に模擬の名前)、`GET /v1/capabilities` の `services` の `embedding` が `up` になり、`POST /v1/embeddings` が通ることを確かめる。

## 管理画面で足す

行の欄は、サービス `embedding`・URL・API キー (公開 API の行だけ意味がある)・GPU グループ (既定 `gpu1`)・**`model`** (呼び手に出すモデルの名前。必ず書く)・**`max_parallel`** (同時に送る呼び出しの数。`embedding_service` の子は 1 のまま) (`ai_backends.rs` の `RowField::Model`・`MaxParallel`)。CPU で動かすサービスの行は、GPU のグループとは別の、自分だけのグループに置く。共通の手順は [README.md](README.md#管理画面で行を足す) にある。この種類は `unload` で下ろせるので、同じ GPU グループに他のモデルと同居できる (同居した行は、`vram_bytes` が分かれば予算の中で一緒に載せ、分からなければ 1 つずつ載せる)。

## 出どころ

- `apps/backend-rs/core/src/embedding_service/mod.rs`・`child.rs` (この機械のサービス。道・応答・エラーの形の見本)
- `apps/backend-rs/core/src/embedding_server.rs` (AI-Router が送る本体・読む欄・16 件・300 秒・2 種類の行)
- `apps/backend-rs/core/src/config.rs` (`is_hosted_api`・`row_reach`)
- `apps/backend-rs/core/src/gpu_group.rs` (`unload_service`)
- `apps/backend-rs/router/src/embeddings.rs` (呼び手の API・16 MiB・2,048 件・順番待ち)
- `apps/backend-rs/router/src/liveness.rs`・`vram.rs` (死活と大きさ)
- `docs/ai-service-protocols.md`・`docs/ai-service-lifecycle.json`・[../ai-router.md](../ai-router.md#post-v1embeddings)

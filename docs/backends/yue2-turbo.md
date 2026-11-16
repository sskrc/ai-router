# yue2-turbo: YuE2-Turbo (曲・楽譜・カバー)

YuE2-Turbo の API そのもので話す音楽のエンジンを、AI-Router の `yue2-turbo` の行につなぐための仕様です。
種類 (kind) は `music`、用途は「音」、**独自 API** (family は `yue2-turbo`)。AI サービスの共通の約束 (`/api/ai/*`) は**使いません**。行の URL の例は `http://10.0.0.7:9000`。別の機械で動かします (このリポジトリは動かしません)。

AI-Router が話す相手は [YuE2-Turbo](https://github.com/NoizAI/YuE2-Turbo) (コミット `7c88813b`) の API です。この文書は、AI-Router が実際に送る・読む部分だけを書きます。Turbo の API を真似た別の実装も、ここに書いた範囲を満たせばつながります。`/api/ai/*` で話す音楽のエンジンは [music-gen.md](music-gen.md) です。

共通の部分 (つなぎ方・認証・タイムアウト) は [README.md](README.md) にあります。

## 実装依頼のプロンプト

次の文面を、そのまま AI エージェントに渡せます。

```text
あなたは YuE2-Turbo 互換の「音楽生成サーバー」の HTTP API を実装する (Turbo 本体を使うなら、設定だけで足りる)。AI-Router (呼び出し側) は次の API を呼ぶ。この文面だけで実装を始められる。

## 全体
- 認証: AI-Router が設定の「API キー」を持つ場合だけ、すべての要求に `Authorization: Bearer <鍵>` を付ける (鍵は Turbo の環境変数 YUE2_API_KEY と同じ値、16 字以上)。合わなければ 401 を返す。
- エラーの本体は FastAPI の形 {"detail": "説明"} (検証の誤りなら {"detail": [{"msg": "説明", ...}]} でもよい)。AI-Router は detail の文字列か最初の msg を読む。
- リダイレクト (3xx) は返さない。応答の JSON は 1 MiB まで。
- このサーバーには「ジョブを消す」道と「モデルを下ろす道」は無くてよい (AI-Router は送らない)。作ったものは自分の保持期間で片づける。
- ジョブの状態は `status` の文字列: queued, running, succeeded, truncated, failed, cancelled, partial_failed (小文字・スネークケース。ほかの値を返すと AI-Router は応答を読めない)。

## エンドポイント
| メソッド・パス | 内容 |
| --- | --- |
| GET /internal/load | 死活。{"ready": true, "active_requests": 0, "queue_depth": 0}。ready が false (モデルを読み込み中) なら「落ちている」と見られる。鍵の誤りもここで 401 になる。15 秒ごとに 2 秒の待ちで呼ばれる |
| POST /v1/jobs | 曲を作る (JSON)。ヘッダ Idempotency-Key あり。202 (または同じ鍵・同じ本文の再送には 200) とジョブ |
| POST /v1/covers | 音からのカバー (multipart/form-data)。ヘッダ Idempotency-Key あり。応答は POST /v1/jobs と同じ |
| GET /v1/jobs/{id} | ジョブの様子。1 秒ごとに呼ばれる (各回 30 秒の待ち) |
| POST /v1/jobs/{id}/cancel | 取り消す。次のトークン・ステップで止める。200。無い id は 404 でもよい |
| GET /v1/jobs/{id}/audio | 曲の音 (FLAC)。succeeded か truncated の曲だけ |
| GET /v1/jobs/{id}/score | 曲の楽譜 (テキスト)。楽譜の無い曲 (cot が off) は 404 |

## POST /v1/jobs
リクエスト (JSON。AI-Router が送る欄はこれだけ。cfg_scale は送らない):
  {"n": 1, "style": "j-pop, female vocal, piano", "lyrics": "[Verse]\nla la", "cot": "full", "seed": 42}
  楽譜を渡すとき: {"n": 1, "style": "...", "lyrics": "...", "cot": "melody", "seed": 42, "abc": "X:1\n..."}
- n: 1 か 2 (2 は候補を 2 曲作る)。
- style: 空白だけでなく、2000 字まで (呼び手の tags)。lyrics: 空白だけでなく、16000 字まで。歌詞の無い曲は作れない。
- cot: "full" | "melody" | "off" (呼び手の plan。無ければ "full")。
- seed: 0 以上の整数 (n が 2 のとき候補は seed, seed+1 などエンジンが決めてよい)。
- abc: 楽譜 (呼び手の score、64000 字まで)。cot が "off" のときは付かない。
知らない欄は 422 にしてよい (AI-Router は上の欄しか送らない)。
ヘッダ `Idempotency-Key: <文字列>` (AI-Router の job の id)。同じ鍵で同じ本文を送り直されたら、新しいジョブを作らず元のジョブを返す。同じ鍵で違う本文なら 409。
キューが一杯、またはまだ読み込み中のときは 429 か 503 を返し、`Retry-After: <秒の整数>` を付ける。AI-Router はその秒数 (最大 60 秒。無ければ 5 秒) だけ待って送り直し、合わせて 30 分で諦める。

## POST /v1/covers
multipart/form-data。テキストの欄 style, lyrics, seed (10 進の文字列) と、ファイルの欄 audio (ファイル名 audio.flac、Content-Type audio/flac)。音は 24 kHz・モノラルの FLAC、1 バイト以上 40 MiB まで、最長 10 分。応答は POST /v1/jobs と同じ (内部の cot は melody)。

## ジョブの形 (GET /v1/jobs/{id} と、POST の応答)
1 曲のジョブ:
  {"id": "9f2c...", "status": "running", "stage": "semantic", "tokens": {"abc": 40, "semantic": 100},
   "result": null, "error": null}
終わったとき:
  {"id": "9f2c...", "status": "succeeded", "stage": "finished",
   "result": {"audio_url": "/v1/jobs/9f2c.../audio", "score_url": "/v1/jobs/9f2c.../score", "audio_seconds": 183.4,
              "truncated": {"abc": false, "semantic": false}}, "error": null}
- id: 半角英数と _ と - の 1 から 64 字。GET で返す id は要求した id と同じ。
- status: 上の 7 つのどれか。succeeded は成功、truncated は成功して「上限で切れた」(音は取れる)、failed は失敗、cancelled は取り消し。
- stage: 人が読む文字列 (80 字まで。画面の進み具合の言葉になる)。AI-Router は割合 (進み具合の数) を読まない。
- result.score_url: 楽譜がある曲は文字列、cot が off の曲は null (null なら AI-Router は楽譜を取りに行かない)。AI-Router は audio_url を読まず、/v1/jobs/{id}/audio を自分で組み立てて取る。
- result.truncated.abc / .semantic: true なら AI-Router は「切れた」と呼び手に伝える。
- error: failed のとき {"code": "inference_failed", "message": "..."}。code は timeout, invalid_generation, inference_failed, worker_interrupted など (知らない code も通る)。
n が 2 のとき、POST の応答と GET の応答は「グループ」:
  {"id": "grp...", "kind": "group", "status": "running", "candidates": [<1 曲のジョブ>, <1 曲のジョブ>], "result": null, "error": null}
  - 各候補は 1 曲のジョブの形に加えて "seed": 整数 を持つ。AI-Router は kind が group なら candidates の各 id (これも 1〜64 字の半角英数と _ -) の /v1/jobs/{候補の id}/audio と /score を取る。
  - グループの status: 候補が全部 succeeded なら succeeded、成功か truncated だけなら truncated、全部 cancelled なら cancelled、1 曲でも made (succeeded か truncated) で他が失敗なら partial_failed、全部失敗なら failed。終わっていない候補があれば queued か running。
  - partial_failed のときは、できた曲だけが渡され、失敗の候補の error が呼び手への注意になる。

## GET /v1/jobs/{id}/audio
200、Content-Type: audio/flac、本体は FLAC (先頭が "fLaC")。512 MiB まで。succeeded か truncated 以外の曲は 409 (またはほかの 4xx) でよい。
## GET /v1/jobs/{id}/score
200、Content-Type: text/plain か text/vnd.abc、UTF-8、NUL なし、256 KiB まで。

## 守ること
- 同じ GPU の機械で他のサービスと一緒に動かさない運用が前提 (AI-Router はこの行の GPU グループを独占させ、unload を送らない)。
- AI-Router は応答を信じない。Content-Type が audio/flac でなかったり先頭が fLaC でなかったりする音は捨てる。
- 取り消しは POST /v1/jobs/{id}/cancel で来る。受けたら次のトークン・ステップで止める。グループなら両方の候補を止める。

## 確かめ方 (BASE=http://127.0.0.1:9000, KEY=鍵)
  curl -s -H "Authorization: Bearer $KEY" $BASE/internal/load            -> {"ready": true, ...}
  curl -s -XPOST $BASE/v1/jobs -H "Authorization: Bearer $KEY" -H 'Content-Type: application/json' -H 'Idempotency-Key: t1' -d '{"n":1,"style":"piano","lyrics":"[Verse]\nla","cot":"full","seed":1}'   -> 202 とジョブ
  同じ Idempotency-Key と本文で送り直す -> 同じ id
  curl -s -H "Authorization: Bearer $KEY" $BASE/v1/jobs/<id>              -> running から succeeded へ
  curl -s -H "Authorization: Bearer $KEY" $BASE/v1/jobs/<id>/audio -o a.flac ; head -c 4 a.flac   -> fLaC
  curl -s -H "Authorization: Bearer $KEY" $BASE/v1/jobs/<id>/score
  curl -s -XPOST -H "Authorization: Bearer $KEY" $BASE/v1/jobs/<id>/cancel
  鍵なしで /internal/load -> 401 {"detail": ...}
```

## 概要

- 呼び手が `POST /v1/jobs` の `kind: "music"` (`engine: "yue2-turbo"` か、`engine` なしで `yue2-turbo` の行が選ばれたとき) で曲を、`kind: "cover"` で音からのカバーを頼みます。カバーは `yue2-turbo` の行だけが引き受けます。
- AI-Router が話す前に決めること: この種類の「できること」は AI-Router の中で固定です (`GET /api/ai/music` は聞きません)。歌詞で長さが決まり (`duration` は受けない)・最長 360 秒・楽譜は YuE2 の ABC・`plan` は `full`/`melody`/`off`・歌詞なしの曲は作れない・1 回に 2 曲 (`candidates: 2`) まで、です。
- 呼び手の欄との対応: `tags` -> `style`、`lyrics` -> `lyrics`、`plan` -> `cot` (無ければ `full`)、`seed` -> `seed`、`score` -> `abc`、`candidates` -> `n`。`only_score` と `duration` は受けません (呼び手が言うと、エンジンへ送る前に断ります)。
- Turbo には、**重みを下ろす道がありません**。AI-Router は `yue2-turbo` の行に `unload` を送らず、その GPU グループを下ろしません。また**ジョブを消す道もありません**。作ったものと受けた音は、Turbo の保持期間 (既定 24 時間・5 GiB) で片づきます。

## エンドポイント

| メソッド・パス | いつ呼ばれるか | 応答 |
| --- | --- | --- |
| `GET /internal/load` | 15 秒ごとの巡回 (待ち 2 秒) | 200 `{"ready": bool, "active_requests": n, "queue_depth": n}` |
| `POST /v1/jobs` | 曲の依頼ごと (1 回の送信の待ち 600 秒) | 2xx とジョブ。429・503 は待って送り直す |
| `POST /v1/covers` | カバーの依頼ごと (待ち 600 秒) | 同上 |
| `GET /v1/jobs/{id}` | 1 秒ごと (各回の待ち 30 秒) | 200 ジョブ |
| `POST /v1/jobs/{id}/cancel` | 取り消し・時間切れ・読めない応答が続いたとき (待ち 30 秒) | 2xx (404 も成功と見る) |
| `GET /v1/jobs/{曲の id}/audio` | 曲が終わったあと (待ち 600 秒) | 200 FLAC |
| `GET /v1/jobs/{曲の id}/score` | 同上で `result.score_url` があるとき (待ち 60 秒) | 200 テキスト |

## 認証

[README.md](README.md#認証) の `Authorization: Bearer <行の鍵>` です (鍵が空なら何も付けません)。この種類では、行の「API キー」を Turbo の `YUE2_API_KEY` (16 字以上) と同じ値にします。鍵が違うと `/internal/load` が `401` になり、行が落ちていると表示されます (理由は `HTTP 401: <detail>`)。`X-API-Key` は使いません。URL を私的アドレスに限る検査もありません。

## 状態と下ろす

- 状態は `GET /internal/load` です (`/api/ai/status` は使いません)。`ready` が `true` なら上がっていて、`active_requests + queue_depth > 0` なら「仕事中」と表示されます。`ready: false` は「読み込み中」として落ちている扱いです。`ready` が無い・JSON でない・2xx でない・2 秒で答えないときも落ちている扱いです。
- GPU の予算 (VRAM の大きさ) は読みません。`yue2-turbo` の行は `vram_bytes` を言わないので、モデルの大きさは不明のまま、共有で並べて送ります。
- **下ろす道はありません**。AI-Router は `unload` を送りません。そのため、`yue2-turbo` の行のある GPU グループに他のサービスを置くと、設定の検査が断ります (この行のグループは 1 行だけ、またはこの行だけのグループにします)。

## 要求と応答

欄の範囲・ジョブの形は上のプロンプトのとおりです。AI-Router が実際に送る曲の依頼:

```json
{ "n": 1, "style": "j-pop, female vocal, piano", "lyrics": "[Verse]\nla la", "cot": "full", "seed": 42 }
```

ヘッダ: `Authorization: Bearer <鍵>`・`Content-Type: application/json`・`Idempotency-Key: <AI-Router の job の id>`。

AI-Router が送る前に確かめること: `n` は 1 か 2、`abc` があるのに `cot` が `off` なら断る (`a score needs a plan`)。`style` は 1〜2,000 字、`lyrics` は 16,000 字まで、`abc` は 64,000 字まで (呼び手の依頼の段階で確かめます)。

カバー (multipart) のフィールド: `style`・`lyrics`・`seed` (10 進の文字列)・`audio` (ファイル名 `audio.flac`、`audio/flac`)。`audio` は AI-Router が ffmpeg で作った **24 kHz・モノラルの FLAC** (最長 10 分、1 バイト〜40 MiB) で、呼び手のファイルの容れ物は届きません。Turbo の中の SheetSage2 は、どの入力もこの形に直してから読みます。

読み方 (応答):

| 項目 | AI-Router の読み方 |
| --- | --- |
| `id` | `[A-Za-z0-9_-]` の 1〜64 字でなければ捨てる。`GET` の応答の `id` が頼んだものと違っても捨てる |
| `status` | `succeeded`・`truncated`・`failed`・`cancelled`・`partial_failed`・`queued`・`running` (小文字・スネークケース)。知らない値だと応答を読めず、5 回続くとジョブを諦めて取り消す |
| `stage` | 80 字までに切って、画面の段にする。進み具合の割合は読まない |
| `result.score_url` | あれば楽譜を取る。`null` なら取らない |
| `result.truncated.{abc,semantic}`・`status: truncated` | 呼び手の job に注意 `truncated` を付ける |
| `error.{code,message}` | `timeout`・`invalid_generation`・`inference_failed`・`worker_interrupted` は言葉に直して失敗にする。それ以外の code は「YuE2-Turbo failed the job」 |
| `kind: "group"`・`candidates` | 2 曲の組。候補は 2 つまで。多いと捨てる |
| `candidates[].seed` | 呼び手に曲の seed として渡す |

状態の読み分け:

| status | AI-Router の扱い |
| --- | --- |
| `queued`・`running` | 待つ (1 秒ごと) |
| `succeeded` | 成功 |
| `truncated` | 成功。「上限で切れた」と添える |
| `partial_failed` (`n: 2`) | できた曲を渡し、できなかった候補の失敗を添える (呼び手の job に `partial_failed`) |
| `failed` | `error.code` を言葉にして失敗 (グループなら、`error` を持つ候補のものを優先)。取り消しは送らない |
| `cancelled` | 失敗 (「YuE2-Turbo cancelled the job」) |

## ジョブの流れ

1. 開始: `POST /v1/jobs` (または `/v1/covers`) に `Idempotency-Key` を付けて送る。
   - `429`・`503` なら `Retry-After` (整数の秒、最大 60 秒。無い・読めないときは 5 秒) だけ待って送り直す。合わせて 30 分で諦める。待っているあいだに呼び手が取り消したら、送らずに終わる。
   - 送った要求が応答を待っているあいだに呼び手が取り消したときは、応答の id のジョブを `cancel` してから終わる (送った要求は捨てない)。
2. 様子: 1 秒ごとに `GET /v1/jobs/{id}`。各回 30 秒の待ち。5 回続けて答えが取れないと `cancel` を送って諦める。
3. 取り消し: 呼び手の取り消し・3 時間の時間切れで `POST /v1/jobs/{id}/cancel` (id はグループの id でよい)。2xx と 404 は成功と見る。
4. 結果: `succeeded`・`truncated`・`partial_failed` になったら、made (`succeeded` か `truncated`) の各曲について `GET /v1/jobs/{曲の id}/audio` を取る。`result.score_url` がある曲は `/score` も取る。曲の id は、1 曲のジョブなら `id`、グループなら候補の `id` です。
5. 消す: **送りません** (Turbo にはジョブを消す道がありません)。

## エラー

エラーの本体は FastAPI の形です (`{"detail": "文字列"}`、または検証の誤りの `{"detail": [{"msg": ...}]}`)。AI-Router は `detail` の文字列か最初の `msg` を 1 行にして記録します。共通の `{"error": {"code", "message"}}` ([README.md](README.md#エラーの形)) はこの種類では読みません。

| HTTP | AI-Router の扱い |
| --- | --- |
| 401 | 鍵の誤り。巡回では行が落ちている扱い、依頼では失敗 |
| 409 | `Idempotency-Key` を別の本文で使った (Turbo の応答)・まだ終わっていない曲の音を取った。失敗 |
| 422 | 欄の検証の誤り。失敗 (理由は `detail`) |
| 429・503 | 待って送り直す (開始のとき) |
| 413 | カバーの音が 40 MiB を超えた (Turbo の応答)。失敗 |
| 404 | `cancel` では「もう無い」で成功。ほかでは失敗 |

エンジンの失敗は、呼び手の job には `engine_failed` として見えます (エンジンの言葉は呼び手に出さず、ログに残します)。

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| JSON の応答 | 1 MiB まで |
| 音 1 曲 | 512 MiB まで。`Content-Type: audio/flac` で先頭が `fLaC` |
| 楽譜 1 つ | 256 KiB まで。UTF-8 のテキスト (`text/plain` か `text/vnd.abc`) |
| カバーの音 | 1 バイト〜40 MiB、最長 10 分の 24 kHz モノラル FLAC |
| 候補の数 `n` | 1 か 2 |
| 開始の送信 1 回 | 600 秒 |
| 開始の待ち直し (429・503) | `Retry-After` (最大 60 秒、無ければ 5 秒)、合わせて 30 分 |
| 様子の問い合わせ | 1 秒おき、各回 30 秒、5 回続けて失敗で諦める |
| `cancel` | 30 秒 |
| 音の取り出し | 600 秒 |
| 楽譜の取り出し | 60 秒 |
| ジョブ全体 | 3 時間 (超えると `cancel` して諦める) |
| `/internal/load` の巡回 | 15 秒おき、待ち 2 秒 |
| GPU の順番待ち (AI-Router の中) | 30 分 |

## 最小の模擬サーバーと curl での確かめ

標準ライブラリだけの骨です (`python3 server.py 9000`)。1 曲 (`n: 1`) だけを扱い、鍵は `KEY` です。FLAC は、AI-Router が確かめる先頭の `fLaC` だけを持つ**見かけのバイト列**です (実際のエンジンは本物の FLAC を返してください)。約束どおりの見本は実装の `mock_turbo.rs` です (`n: 2` の組・カバー・ `Retry-After` もそこにあります)。

```python
import json, sys, time, uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

KEY = "a-key-of-sixteen-chars"
JOBS = {}   # id -> {"t": 作った時刻, "req": 本文, "cancelled": bool}
IDEM = {}   # Idempotency-Key -> (本文, id)
FLAC = b"fLaC" + b"\x00" * 64
SCORE = "X:1\nT:\nM:4/4\nL:1/16\nK:C\n% verse\nV: Vocal\nC4E4G4E4|\n"


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send(self, status, body=b"", ctype="application/json", extra=None):
        if not isinstance(body, bytes):
            body = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        for k, v in (extra or {}).items():
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(body)

    def detail(self, status, text):
        self.send(status, {"detail": text})

    def ok(self):
        if self.headers.get("Authorization") == f"Bearer {KEY}":
            return True
        self.detail(401, "Invalid bearer token")
        return False

    def view(self, id):
        job = JOBS[id]
        age = time.time() - job["t"]
        if job["cancelled"]:
            return {"id": id, "status": "cancelled", "stage": "finished", "result": None, "error": None}
        if age < 2:
            return {"id": id, "status": "running", "stage": "semantic", "tokens": {"abc": 40, "semantic": int(age * 100)}, "result": None, "error": None}
        off = job["req"]["cot"] == "off"
        return {"id": id, "status": "succeeded", "stage": "finished", "error": None,
                "result": {"audio_url": f"/v1/jobs/{id}/audio", "score_url": None if off else f"/v1/jobs/{id}/score",
                           "audio_seconds": 3.0, "truncated": {"abc": False, "semantic": False}}}

    def do_GET(self):
        path = self.path.split("?")[0]
        if path == "/health/ready":
            return self.send(200, {"status": "ready"})
        if not self.ok():
            return
        p = path.strip("/").split("/")
        if p == ["internal", "load"]:
            active = sum(1 for j in JOBS.values() if time.time() - j["t"] < 2 and not j["cancelled"])
            return self.send(200, {"ready": True, "active_requests": active, "queue_depth": 0})
        if p[:2] == ["v1", "jobs"] and len(p) >= 3 and p[2] in JOBS:
            if len(p) == 3:
                return self.send(200, self.view(p[2]))
            done = self.view(p[2])
            if done["status"] != "succeeded":
                return self.detail(409, "Artifact is not available for this job state")
            if p[3] == "audio":
                return self.send(200, FLAC, "audio/flac")
            if p[3] == "score" and done["result"]["score_url"]:
                return self.send(200, SCORE.encode(), "text/plain; charset=utf-8")
            return self.detail(404, "Artifact not found")
        self.detail(404, "Job not found")

    def do_POST(self):
        if not self.ok():
            return
        p = self.path.split("?")[0].strip("/").split("/")
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if p == ["v1", "jobs"]:
            try:
                req = json.loads(body)
                assert set(req) <= {"n", "style", "lyrics", "cot", "seed", "abc"}
                assert req.get("n", 1) == 1 and req["style"].strip() and req["lyrics"].strip()
                assert req.get("cot", "full") in ("full", "melody", "off")
            except Exception:
                return self.detail(422, "invalid request")
            req.setdefault("cot", "full")
            key = self.headers.get("Idempotency-Key")
            if key in IDEM:
                old, id = IDEM[key]
                if old != req:
                    return self.detail(409, "Idempotency-Key was already used with different input")
                return self.send(200, self.view(id))
            id = uuid.uuid4().hex
            JOBS[id] = {"t": time.time(), "req": req, "cancelled": False}
            if key:
                IDEM[key] = (req, id)
            return self.send(202, {"id": id, "status": "queued", "stage": "queued", "result": None, "error": None})
        if len(p) == 4 and p[:2] == ["v1", "jobs"] and p[3] == "cancel":
            if p[2] not in JOBS:
                return self.detail(404, "Job not found")
            JOBS[p[2]]["cancelled"] = True
            return self.send(200, self.view(p[2]))
        self.detail(404, "no such route")


ThreadingHTTPServer(("0.0.0.0", int(sys.argv[1])), Handler).serve_forever()
```

確かめ (`BASE=http://127.0.0.1:9000`、`KEY=a-key-of-sixteen-chars`)。

```sh
H="Authorization: Bearer $KEY"
curl -s -H "$H" $BASE/internal/load
# {"ready": true, "active_requests": 0, "queue_depth": 0}
curl -s -o /dev/null -w '%{http_code}\n' $BASE/internal/load
# 401
curl -s -XPOST $BASE/v1/jobs -H "$H" -H 'Content-Type: application/json' -H 'Idempotency-Key: t1' \
  -d '{"n":1,"style":"piano","lyrics":"[Verse]\nla","cot":"full","seed":1}'
# {"id": "<id>", "status": "queued", ...}   (HTTP 202。同じ鍵・同じ本文で送り直すと同じ id が 200 で返る)
curl -s -H "$H" $BASE/v1/jobs/<id>
# 2 秒の間は "status": "running"。そのあと "succeeded" と result
curl -s -H "$H" $BASE/v1/jobs/<id>/audio -o a.flac && head -c 4 a.flac
# fLaC
curl -s -H "$H" $BASE/v1/jobs/<id>/score
# X:1 ... (楽譜)
curl -s -XPOST -H "$H" $BASE/v1/jobs/<id>/cancel
# {"id": "<id>", "status": "cancelled", ...}
```

カバーの確かめ (本物の Turbo に向けて): `curl -s -XPOST $BASE/v1/covers -H "$H" -H 'Idempotency-Key: c1' -F style=piano -F $'lyrics=[Verse]\nla' -F seed=1 -F audio=@in.flac;type=audio/flac` (`in.flac` は `ffmpeg -i in.wav -ac 1 -ar 24000 in.flac` で作ります)。

そのあと AI-Router の管理画面で行を足し、`POST /v1/jobs` に `{"kind":"music","engine":"yue2-turbo","params":{"tags":"piano","lyrics":"[Verse]\nla"}}` を送って通しを確かめます ([../ai-router.md](../ai-router.md#ジョブ))。

## 管理画面で足す

[README.md](README.md#管理画面で行を足す) の手順で、種類 `yue2-turbo` の行を足します。

| 欄 | 内容 |
| --- | --- |
| 種類 (`service`) | `yue2-turbo` |
| URL | Turbo の URL (例 `http://10.0.0.7:9000`)。`/v1/...` と `/internal/...` の手前まで |
| API キー | Turbo の `YUE2_API_KEY` と同じ値 (16 字以上) |
| GPU グループ | Turbo の機械の名前 (例 `remote2`)。**この行だけのグループにする** (下ろせないため、他のサービスと同じグループには置けません) |
| ライセンスの注記 (`license_note`) | 管理者の言葉で、エンジンの版・ライセンス (200 字まで) |

`max_duration` の欄はありません (長さは歌詞で決まり、AI-Router の中で最長 360 秒と見ます)。

## 出どころ

- `apps/backend-rs/core/src/ai_service_client/yue2_turbo.rs` (`submit`・`cover`・`admitted`・`await_job`・`fetch_audio`・`fetch_score`・`TurboJob::checked`)
- `apps/backend-rs/core/src/ai_service_client/music.rs` (`MusicEngine`)・`mock_turbo.rs` (約束どおりの見本)
- `apps/backend-rs/contract/src/music.rs` (`MusicCapabilities::yue2_turbo`)・`engine.rs` (上限)
- `apps/backend-rs/router/src/job_api.rs` (`music_ask`)・`job_runner.rs` (`compose`・`cover_flac`)・`liveness.rs` (`/internal/load` の巡回)
- `apps/backend-rs/core/src/ai_backends.rs` (行の欄・グループを独占する規則)・`gpu_group.rs` (`unload_service`)
- `docs/ai-service-protocols.md` の `yue2-turbo` の節・`yue2-turbo-cancel-race-2026-11-01.md`

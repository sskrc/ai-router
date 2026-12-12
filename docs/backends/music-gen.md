# music-gen: 音楽の生成 (AI サービスの約束)

タグ (と歌詞) から曲と楽譜を作るエンジンを、AI-Router の `music-gen` の行につなぐための仕様です。
種類 (kind) は `music`、用途は「音」、**独自 API** (AI サービスの共通の約束 `/api/ai/*` のジョブ + `GET /api/ai/music`)、family は `music-gen`。行の URL の例は `http://10.0.0.6:9000`。別の機械に自分で用意します。YuE2 単体の層や、秒数を指定して作るエンジンを想定した約束です。手元の実装の例は `sskrc/YuE2-V100` (ComfyUI 上の YuE2。別プロセスの API が `:18500`、鍵は行の API キー。ComfyUI は前に立つ API の後ろにあります) と、ACE-Step 1.5 の前に立つ層 (秒で作り、楽譜なし。[下の節](#ace-step-15-をつなぐ)) です。YuE2 の公式の `yue2-infer` の `pipe.plan()` を直に使う単体の層 (`yue2` 0.1.5) も、同じ約束で話します。

YuE2-Turbo の API そのもので話すエンジンは、別の種類 [yue2-turbo.md](yue2-turbo.md) です (道も状態の読み方も違います)。どちらも呼び手からは同じ `music` のジョブです。

共通の部分 (つなぎ方・認証・状態・ジョブの形・エラーの形) は [README.md](README.md) にあります。この文書は、`music-gen` だけが求めることを書きます。

## 実装依頼のプロンプト

次の文面を、そのまま AI エージェントに渡せます。

```text
あなたは「音楽生成エンジン」の HTTP サーバーを実装する。AI-Router (呼び出し側) は、次の API を呼ぶ。この文面だけで実装を始められる。

## 全体
- 曲の生成は「ジョブ」で行う。AI-Router が作る -> 1 秒ごとに様子を聞く -> 終わったら出力を取る -> 消す。
- 同時に走らせるジョブは 1 つでよい。走っている間に来た次のジョブは順に待たせるか 409 busy で断る。
- 認証: AI-Router が設定の「API キー」を持つ場合だけ、すべての要求に `Authorization: Bearer <鍵>` を付ける。合わなければ 401。
- リダイレクト (3xx) は返さない。応答の JSON は 1 MiB まで。

## エンドポイント
| メソッド・パス | 内容 |
| --- | --- |
| GET /api/ai/status | 死活と状態。モデルを載せてはいけない (15 秒ごとに 2 秒の待ちで呼ばれる) |
| GET /api/ai/music | このエンジンが何をできるか (下)。これに答えないエンジンは約束で話していないものとして使われない。モデルを載せてはいけない |
| POST /api/ai/load | 省いてよい。モデルを載せる。200 {"status": "ok"}。載っていれば何もしない。AI-Router は曲の生成の前に呼ばない (最初の generate が載せてよい)。無い (404・405) エンジンも使える |
| POST /api/ai/unload | モデルを下ろして GPU のメモリを空ける。200 {"status": "ok"}。ジョブの最中は 409 busy でよい。下ろしていても成功 |
| POST /api/ai/generate | ジョブを作る。202 {"job": <ジョブ>}。120 秒以内に返す |
| GET /api/ai/jobs/{id} | ジョブの様子。200 <ジョブ> (job の入れ物は付けない) |
| GET /api/ai/jobs/{id}/outputs/{index} | 終わったジョブの出力 index (0 から) の本体 |
| DELETE /api/ai/jobs/{id} | ジョブを消す。走っていれば GPU の仕事をその場で止めて捨てる。204。無ければ 404 |

## GET /api/ai/status
200 の JSON。loaded (bool、必須) と busy (bool) を入れる。vram_bytes (載っていて分かるときだけ整数、他は null) と model (文字列) は任意。
  {"status": "ok", "loaded": true, "busy": false, "vram_bytes": null, "model": "my-model"}
モデルを別プロセス (ComfyUI など) が持ち、その前に立つ層が API を話すときは、`vram_bytes` にその推論サーバーが申告する量 (推定でよい) を使ってよく、`loaded` は層の判断 (記録や目安) でよい。`busy` は、同じ GPU を使う他の呼び手の仕事を含めてよい (AI-Router からは見えない)。背後 (ComfyUI など) が落ちているときは、status・generate・unload を 500 failed で返す (AI-Router は HTTP の状態だけで「落ちている」と見る。`503` と `Retry-After` でもよい)。GET /api/ai/music は背後に触れず固定で答えてよい。

## GET /api/ai/music
  {"length": "lyrics", "max_seconds": 360, "score": "abc-yue2", "plans": ["full", "melody", "off"], "instrumental": false, "audio_input": false}
- length: "duration" = 要求の duration (秒) に従って長さを決める。"lyrics" = 歌詞と楽譜で長さが決まり、duration を受けない。"capped" = 歌詞と楽譜で長さが決まり、duration (秒) を受けたらそこで止める (null ならエンジンの最長。歌詞が短ければ早く終わる。止めたら truncated)。
- max_seconds: 作る最も長い曲の秒数 (5 から 3600)。
- min_seconds: 省いてよい。length が "duration" か "capped" のエンジンが作る最も短い曲の秒数 (5 から max_seconds)。省くと 5。AI-Router はこれより短い duration を送らない。
- score: 楽譜の形。null = 楽譜を扱わない。"abc-yue2" = YuE2 の ABC の方言。
- plans: 受ける plan ("full", "melody", "off")。score が null なら空配列。
- instrumental: lyrics が null の要求を受けて歌の無い曲を作れるか。false のエンジンには lyrics: null は送られない。
- audio_input: 録音を受けて、その音から作り直せるか (カバー)。true のエンジンには、カバーの依頼が multipart で届く (下の POST /api/ai/generate)。

## POST /api/ai/generate
リクエスト (JSON。AI-Router は下の欄を全部送る。無い値は null):
  {"tags": "j-pop, female vocal, piano", "lyrics": "[verse]\nla la", "duration": null, "seed": 42, "plan": "full", "score": null, "only_score": false}
- tags: 1 から 2000 字 (ジャンル・楽器・声・言語・テンポ)。
- lyrics: 16000 字まで。null は instrumental が true のエンジンにだけ送る。
- duration: length が "duration" のエンジンには秒 (min_seconds から max_seconds。AI-Router は管理者が決めた行の上限も守る)。length が "lyrics" のエンジンには null。length が "capped" のエンジンには止める秒 (範囲は同じ) か null。
- seed: 0 から 4294967295 の整数。AI-Router がいつも決めて送る (null にならない)。
- plan: plans のどれか、または null (エンジンの既定)。楽譜を扱わないエンジンには null。
- score: 楽譜の文字列 (64000 字まで) か null。渡されたらエンジンは楽譜を自分で書かずにこれに従う。plan が "full" か "melody" のときだけ。
- only_score: true なら楽譜だけを作り、音を作らない。score ありや plan "off" とは組めない。
録音つきの依頼 (カバー。audio_input が true のエンジンにだけ届く) は multipart で送る: 欄 `options` に上の JSON を文字列で、欄 `audio` に録音のファイル (AI-Router は 24kHz モノラル FLAC にして送る)。録音はエンジンが採譜し、曲はその楽譜に従う。録音つきの依頼に score は入らない (入っていたら 400 invalid_request で断る)。応答とジョブの形は同じで、outputs の score は採譜した楽譜。
受けない組み合わせは 400 invalid_request で断る (`lyrics` の空文字・空白だけ・知らない欄もこれ)。楽譜が方言に合わない・その楽譜からは作れないときは 400 invalid_score (エンジンは入口の検査 (`K:` の行・`V: Vocal` が無い・NUL) だけでよい。ノードの中で落ちたものは failed のジョブにしてよい)。黙って別の値に変えてはいけない。
応答: 202 {"job": {"id": "...", "state": "queued", "progress": null, "outputs": []}}

## ジョブの形
  {"id": "4f0c2a9e", "state": "running", "progress": 0.42, "stage": "composing", "error": null, "outputs": [], "warnings": []}
- id: 半角英数と _ と - の 1 から 64 字。要求した id と同じ id を返す。
- state: queued, running, done, failed, cancelled (小文字)。
- progress: 0 から 1 または null。stage: 80 字までまたは null。
- error: failed のとき {"code": "failed", "message": "..."} (message は 1000 字まで。サービスの場所は入れない)。
- outputs: done のときだけ (それ以外で入っていると捨てられる)。1 から 16 個。
  音: {"name": "music", "content_type": "audio/wav", "bytes": 52428800}  (audio/wav, audio/flac, audio/mpeg, audio/ogg のどれか。only_score のときは無い)
  楽譜: {"name": "score", "content_type": "text/vnd.abc; charset=utf-8", "bytes": 1234}  (楽譜を扱うエンジンで plan が "off" でないときは必ず付ける)
  name は必ず "music" と "score" (AI-Router はこの 2 つの名前で探す)。
- warnings: 省いてよい。done のジョブで利用者に伝えること [{"code": "truncated", "message": "..."}] (8 個まで)。曲や楽譜が上限で切れたら code "truncated" を入れる。
- 終わったジョブは 15 分以上残してよい。

## GET /api/ai/jobs/{id}/outputs/{index}
200。音の Content-Type は JSON の content_type と同じ文字列 (音にはパラメータを付けない。付けても AI-Router は両方の `;` 以降を落として比べる)、先頭のバイト列がその形 (WAV は RIFF....WAVE、FLAC は fLaC、MP3 は ID3 かフレーム同期、Ogg は OggS)。Content-Length は bytes と同じ。音は 512 MiB まで。楽譜は UTF-8 のテキストで NUL を含まず 256 KiB まで、Content-Type は text/vnd.abc か text/plain。範囲外の index は 404 not_found。

## エラーの形
2xx 以外の本体は {"error": {"code": "<code>", "message": "<説明>"}}。400 invalid_request / 400 invalid_score / 401 unauthorized / 404 not_found / 409 busy / 422 unsupported / 500 failed。

## 守ること
- 呼び出し元のファイルシステムを前提にしない。取り消しは DELETE で来る。受けたらすぐ止める。
- ジョブは最長 3 時間。超えると AI-Router が DELETE を送って諦める。
- AI-Router は応答を信じない。長さ・Content-Type・先頭のバイト列が合わなければ捨てる。

## 確かめ方 (BASE=http://127.0.0.1:9000)
  curl -s $BASE/api/ai/status
  curl -s $BASE/api/ai/music                      -> 上の capabilities
  curl -s -XPOST $BASE/api/ai/generate -H 'Content-Type: application/json' -d '{"tags":"piano","lyrics":null,"duration":5,"seed":1,"plan":null,"score":null,"only_score":false}'   -> 202 とジョブ
  curl -s $BASE/api/ai/jobs/<id>                  -> running から done へ。outputs に music
  curl -s $BASE/api/ai/jobs/<id>/outputs/0 -o m.wav ; file m.wav
  curl -s -XDELETE -o /dev/null -w '%{http_code}' $BASE/api/ai/jobs/<id>   -> 204
  (length が lyrics のエンジンに duration を付けると 400 invalid_request)
```

## 概要

- 呼び手が `POST /v1/jobs` の `kind: "music"` で頼むと、AI-Router は行を選び、GPU の順番を取ってから (最大 30 分待つ)、まず `GET /api/ai/music` で何を受けるかを読み、その範囲の要求だけをエンジンに送ります (範囲外の組み合わせは呼び手に 400 を返し、エンジンには届きません)。
- 曲の音と楽譜は、AI-Router がファイルとして預かります。
- 呼び手が `engine` を言わなければ、`music-gen` と `yue2-turbo` のどちらの行でも使われます。`engine: "music-gen"` と言えばこの種類の行だけです。
- `music-gen` の行はいくつでも置けます (YuE2 と ACE-Step を並べるなど)。行を名指さない依頼は、巡回で読んだ `GET /api/ai/music` から、その依頼ができる行へ回ります (`duration` の有無と範囲・歌詞なし・`plan`・楽譜・`only_score`・カバー)。`GET /v1/engines` の `music-gen` は、行の能力を合わせた「どれかの行ができること」です (`length` が行で違えば `capped`)。合わせた能力は、どの行にもできない組み合わせも含みます (YuE2 (歌詞が要る) と ACE-Step (秒が要る) が並ぶときの、歌詞も `duration` も無い依頼など)。そういう依頼は、行の 1 つが上の表の 400 で断ります。
- 1 回の依頼で作る曲は 1 つです (`candidates` が 2 以上の依頼は、`music-gen` では呼び手に 400 `candidates_not_supported`)。カバー (録音から作り直す) は YuE2-Turbo と、`audio_input: true` を名乗る music-gen の行が作ります (エンジンを名指さないカバーは、従来どおり YuE2-Turbo の行です)。歌詞なしのカバーは、instrumental な music-gen の行だけです。

## エンドポイント

| メソッド・パス | いつ呼ばれるか | 応答 |
| --- | --- | --- |
| `GET /api/ai/status` | 15 秒ごとの巡回 (待ち 2 秒)。GPU の予算の読み (待ち 3 秒、10 秒ごと) | 200 の JSON |
| `GET /api/ai/music` | 巡回のたび (待ち 5 秒)。曲の依頼のたび (待ち 30 秒) | 200 の JSON |
| `POST /api/ai/generate` | 曲の依頼ごと (待ち 120 秒) | 202 `{"job": ...}` |
| `GET /api/ai/jobs/{id}` | 1 秒ごと (各回の待ち 30 秒) | 200 ジョブ |
| `GET /api/ai/jobs/{id}/outputs/{index}` | `done` のあと。音は待ち 600 秒、楽譜は 60 秒 | 200 |
| `DELETE /api/ai/jobs/{id}` | 取り出したあと・取り消し・失敗・時間切れ (待ち 30 秒) | 204 (404 も成功と見る) |
| `POST /api/ai/unload` | 同じ GPU グループを別のモデルに渡すとき (待ち 120 秒) | 200。失敗は無視される |
| `POST /api/ai/load` | 曲の生成では呼びません (ベンチマークだけが、時間を測る前に呼びます。`404`・`405` は気にしません)。省いてよい | 200 |
| `GET /api/ai/about` | `music-gen` では呼びません。任意 | 200 |

## 認証

[README.md](README.md#認証) のとおり、行の API キーがあれば `Authorization: Bearer <鍵>` を付けます (空なら付けない)。この種類で違う点はありません。URL を私的アドレスに限る検査もありません。

## 状態と下ろす

- `GET /api/ai/status` の読み方は [image-gen.md](image-gen.md#状態と下ろす) と同じです (2xx で上がっている・`busy`・`loaded`・`vram_bytes`・`model`)。巡回はモデルを載せてはいけません。
- **`GET /api/ai/music`** は、状態に続けて聞かれます。答えない (404 など) と、AI-Router はそのエンジンを「約束で話していない」として曲の依頼に使いません。`max_seconds` が 5〜3600 の外なら、その答えは捨てられます。`score` が `null` なら `plans` は空として読まれます。
- 下ろすのは `POST /api/ai/unload` です。この種類は「下ろせる」ので、同じ GPU グループに他のサービスを置けます。ジョブの最中は `409 busy` でかまいません。

## 要求と応答

`POST /api/ai/generate` の欄の範囲は上のプロンプトのとおりです。AI-Router が送る例 (楽譜を扱う、歌詞で長さが決まるエンジン):

```json
{ "tags": "j-pop, female vocal, piano", "lyrics": "[verse]\nla la", "duration": null, "seed": 42,
  "plan": "full", "score": null, "only_score": false }
```

楽譜を扱わず秒数で作るエンジン (`{"length": "duration", "max_seconds": 600, "score": null, "plans": [], "instrumental": true}`) への例:

```json
{ "tags": "piano, calm", "lyrics": null, "duration": 30, "seed": 7, "plan": null, "score": null, "only_score": false }
```

AI-Router が送る前に確かめること (呼び手には 400 で返り、エンジンへは届きません):

| 確かめ | 呼び手の 400 の code |
| --- | --- |
| `tags` が空白だけ・2,000 字超 | `invalid_tags` |
| `lyrics` が 16,000 字超 | `invalid_lyrics` |
| `lyrics` が無いのに `instrumental: false` | `lyrics_required` |
| `length: "duration"` なのに `duration` が無い | `duration_required` |
| `duration` が `min_seconds` (省けば 5) 未満、または `min(max_seconds, 行の最長の秒)` 超 (`duration`・`capped`) | `invalid_duration` |
| `length: "lyrics"` なのに `duration` がある | `duration_not_accepted` |
| `plan` が `plans` に無い | `plan_not_supported` |
| `score` があるのに `score` が `null` のエンジン / 空・64,000 字超 | `score_not_supported` / `invalid_score` |
| `only_score` なのに楽譜を扱わない | `only_score_not_supported` |

そのうえで、エンジンは次の組み合わせを `400 invalid_request` で断ります (`mock.rs` の見本の振る舞い。`length` と `duration` の不一致、`instrumental: false` の `lyrics: null`、楽譜を扱わないエンジンへの `plan`/`score`/`only_score`、`score` または `only_score` と `plan: "off"`、`only_score` と `score` の同時)。楽譜が方言に合わないときは `400 invalid_score` (AI-Router は楽譜が方言として読めるかを確かめません。長さだけ確かめます)。

楽譜の方言 `abc-yue2` は YuE2 が書き、読む ABC の方言です (声は `Vocal` と `Ins` の 2 つで、どちらも単旋律。`% verse` などの注釈が区切り。歌詞は楽譜に入れず `lyrics` で渡す)。AI-Router は楽譜を直さず、そのままエンジンへ送り、エンジンの楽譜もそのまま呼び手へ返します。例外は 1 つだけです: 歌詞なし (instrumental) の依頼で呼び手が楽譜を渡したときは、約束のとおり、楽譜の `Vocal` の旋律を `Ins` へ移してから送ります (`Vocal` には休符とコード記号が残ります。移せない形の楽譜はそのまま送ります)。正本は YuE2 のスキルの `abc-editing.md` と `abc_tools.py` です ([../ai-service-protocols.md](../ai-service-protocols.md))。

## ジョブの流れ

[README.md](README.md#ジョブの流れ) の流れ (作る・聞く・取る・消す) と同じです。この種類で違う点:

1. `done` の `outputs` から、`name` が `music` のものを音、`score` のものを楽譜として探します。他の名前は読まれません。`only_score` の依頼では `music` を入れません。
2. 音は `Content-Type` (パラメータを除く) が JSON の `content_type` と同じ文字列で、WAV・FLAC・MP3・Ogg のどれかです (ファイルの拡張子は `content_type` から決めます)。楽譜は `text/vnd.abc` か `text/plain` で、UTF-8 です。
3. `warnings` に `code` が `truncated` のものがあると、呼び手の job の注意に `truncated` が付きます (曲が上限で切れた)。
4. 取り終えたら `DELETE` を送ります。
5. 呼び手が取り消したとき、AI-Router は `DELETE` を送ります。エンジンはその場で止めます。

## エラー

[README.md](README.md#エラーの形) の表のとおりです。この種類で追加される code は `invalid_score` (400) です。エンジンの失敗は、呼び手の job には `engine_failed` として見えます (エンジンの言葉は呼び手に出さず、ログに残します)。

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| JSON の応答 | 1 MiB まで |
| 音 1 曲 | 512 MiB まで |
| 楽譜 1 つ | 256 KiB まで (64,000 字を 4 バイトとして) |
| `tags` | 2,000 字 |
| `lyrics` | 16,000 字 |
| `score` | 64,000 字 |
| `max_seconds` (`GET /api/ai/music`) | 5〜3,600 |
| `min_seconds` (`GET /api/ai/music`) | 5〜`max_seconds`、省くと 5 |
| 行の最長の秒 (`max_duration`、AI-Router 側) | 既定 120、5〜600。`duration` はこれと `max_seconds` の小さい方まで |
| `generate` の待ち | 120 秒 |
| 様子の問い合わせ | 1 秒おき、各回 30 秒、5 回続けて失敗で諦める |
| 音の取り出し | 600 秒 |
| 楽譜の取り出し | 60 秒 |
| `DELETE` | 30 秒 |
| ジョブ全体 | 3 時間 |
| GPU の順番待ち (AI-Router の中) | 30 分 |

## 最小の模擬サーバーと curl での確かめ

標準ライブラリだけの骨です (`python3 server.py 9000`)。「秒数で作る・楽譜なし・歌なしも可」のエンジンです。約束どおりの見本は実装の `mock.rs` の `music_job` です。骨は音を 8 kHz の無音の WAV で返します。

```python
import io, json, sys, threading, time, uuid, wave
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

KEY = None
CAPS = {"length": "duration", "max_seconds": 120, "score": None, "plans": [], "instrumental": True}
JOBS = {}


def wav(seconds):
    buf = io.BytesIO()
    with wave.open(buf, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(8000)
        w.writeframes(b"\x00\x00" * 8000 * seconds)
    return buf.getvalue()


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
            return {"id": id, "state": "running", "progress": (time.time() - job["t"]) / 2, "stage": "composing", "error": None, "outputs": []}
        outputs = [{"name": n, "content_type": c, "bytes": len(b)} for n, c, b in job["outputs"]]
        return {"id": id, "state": "done", "progress": 1.0, "stage": None, "error": None, "outputs": outputs, "warnings": []}

    def do_GET(self):
        if not self.ok():
            return
        p = self.path.split("?")[0].strip("/").split("/")
        if p == ["api", "ai", "status"]:
            return self.send(200, {"status": "ok", "loaded": True, "busy": any(running(j) for j in JOBS.values()), "vram_bytes": None})
        if p == ["api", "ai", "music"]:
            return self.send(200, CAPS)
        if p[:3] == ["api", "ai", "jobs"] and len(p) == 4 and p[3] in JOBS:
            return self.send(200, self.view(p[3]))
        if p[:3] == ["api", "ai", "jobs"] and len(p) == 6 and p[3] in JOBS and p[5].isdigit():
            outs = JOBS[p[3]]["outputs"]
            if int(p[5]) < len(outs) and not running(JOBS[p[3]]):
                return self.send(200, outs[int(p[5])][2], outs[int(p[5])][1])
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
        if path == "/api/ai/generate":
            try:
                r = json.loads(body)
                assert isinstance(r["tags"], str) and 1 <= len(r["tags"]) <= 2000
                if CAPS["length"] == "lyrics":
                    assert r["duration"] is None
                if CAPS["length"] == "duration":
                    assert r["duration"] is not None
                assert r["lyrics"] is not None or CAPS["instrumental"]
                assert CAPS["score"] is not None or (r["plan"] is None and r["score"] is None and not r["only_score"])
                assert r["duration"] is None or 5 <= r["duration"] <= CAPS["max_seconds"]
            except Exception:
                return self.fail(400, "invalid_request", "bad fields for this engine")
            id = uuid.uuid4().hex
            JOBS[id] = {"t": time.time(), "outputs": [("music", "audio/wav", wav(r["duration"] or 3))]}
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
curl -s $BASE/api/ai/music
# {"length": "duration", "max_seconds": 120, "score": null, "plans": [], "instrumental": true}
curl -s -XPOST $BASE/api/ai/generate -H 'Content-Type: application/json' \
  -d '{"tags":"piano","lyrics":null,"duration":5,"seed":1,"plan":null,"score":null,"only_score":false}'
# {"job": {"id": "<id>", "state": "queued", ...}}   (HTTP 202)
curl -s $BASE/api/ai/jobs/<id>      # 2 秒後に "state": "done"、outputs に {"name": "music", "content_type": "audio/wav", ...}
curl -s $BASE/api/ai/jobs/<id>/outputs/0 -o m.wav && file m.wav
# m.wav: RIFF (little-endian) data, WAVE audio, Microsoft PCM, 16 bit, mono 8000 Hz
curl -s -o /dev/null -w '%{http_code}\n' -XDELETE $BASE/api/ai/jobs/<id>      # 204
curl -s -w '\n%{http_code}\n' -XPOST $BASE/api/ai/generate \
  -d '{"tags":"piano","lyrics":null,"duration":null,"seed":1,"plan":null,"score":null,"only_score":false}'
# {"error": {"code": "invalid_request", ...}}  と 400 (length が duration なのに duration が無い)
```

そのあと AI-Router の管理画面で行を足し、`POST /v1/jobs` に `{"kind":"music","engine":"music-gen","params":{"tags":"piano","duration":5}}` を送って通しを確かめます ([../ai-router.md](../ai-router.md#ジョブ))。

## ACE-Step 1.5 をつなぐ

[ACE-Step 1.5](https://github.com/ace-step/ACE-Step-1.5) (MIT) は、ACE-Step 自身の REST (`/release_task`・`/query_result`・`/v1/audio`) では話しません。その前に立つ薄い層 (運用者の機械の `ACE-Step-local/webui/ai_api.py`。別プロセス・`:18500`・Bearer 認証。`sskrc/YuE2-V100` の `webui/ai_api.py` と同じ作り) が、この約束で話します。AI-Router からは **種類 `music-gen` の行**の 1 つです。種類 (サービス名) は分けません: 呼び手 (RAG-System のチャット) は `music-gen` の行があるかで曲のツールを出すので、別の名前にすると ACE-Step だけの構成で曲が作れなくなります (ace-step-music-gen-2026-12-12.md)。

層の `GET /api/ai/music` は次を答えます。`min_seconds: 10` は ACE-Step の `audio_duration` の下限で、**層はこれを答えてください** (答えないと AI-Router は 5〜9 秒の依頼もエンジンへ送り、エンジンの `400 invalid_request` で、呼び手のジョブは `engine_failed` で終わります)。

```json
{ "length": "duration", "max_seconds": 240, "min_seconds": 10, "score": null, "plans": [], "instrumental": true, "audio_input": false }
```

YuE2 のエンジンとの違いと、AI-Router の扱い:

1. **楽譜が無い** (`score: null`・`plans: []`)。出力は `music` だけです。`plan`・`score`・`only_score` の依頼は、AI-Router が `plan_not_supported`・`score_not_supported`・`only_score_not_supported` で断ります (エンジンには届きません)。歌の旋律を楽器へ移す処理は、楽譜を渡されたときだけなので動きません。YuE2 の行が並んでいれば、楽譜の依頼はそちらへ回ります。
2. **秒で作る** (`length: "duration"`)。`duration` は必須で、`min_seconds`〜`min(max_seconds, 行の max_duration)`。行の `max_duration` の既定は 120 なので、240 秒まで作らせるなら行で 240 にします。`duration` の無い依頼は `duration_required` (YuE2 の行があればそちらへ)。
3. **歌なしも作る** (`instrumental: true`)。`lyrics: null` を送り、層は `[Instrumental]` として ACE-Step に渡します。
4. **カバーは無い** (`audio_input: false`)。`engine: "music-gen"` のカバーは、`audio_input: true` の行へ回ります。無ければ `audio_input_not_supported`。
5. **進み具合は出ない** (`progress: null`、`done` で 1.0)。AI-Router は進みの数を作らず、呼び手には `state` と `stage` だけが流れます。
6. **取り消しと下ろす**: ACE-Step には取り消しも下ろす口も無いので、層は `DELETE` (走っているジョブ) と `POST /api/ai/unload` で ACE-Step のサーバーをプロセスグループごと止めます。次の `generate` で起こし直すので、そのジョブは最初の読み込みの分だけ遅くなります。

層に求めること (AI-Router の巡回と GPU の順番がこれを前提にします):

- 下ろして ACE-Step が止まっている間も、`GET /api/ai/status` は `200` で `{"loaded": false, "busy": false, "vram_bytes": null}` を返す。約束の「背後が落ちていれば 500」は、止めたのではなく落ちたときだけです。止めたあとに 500 を返すと、行は落ちていると見られ、依頼が回らなくなります。
- `vram_bytes` は、載っているとき ACE-Step のサーバーの PID と子孫を NVML で読んだ量。AI-Router はこれで GPU の予算を数え、同じグループの別のモデルの要求とアイドルで `unload` を送ります。
- 止まっている状態からの `POST /api/ai/generate` も 120 秒以内に `202` を返す。ACE-Step を起こして読み込むのは、`queued`・`running` のジョブの中で行います (起こすのを待ってから 202 を返すと、AI-Router はジョブを失敗とみなします)。

行の例:

| 欄 | 値 |
| --- | --- |
| 種類 | `music-gen` |
| URL | `http://<ACE-Step の機械>:18500` |
| API キー | 層の Bearer の鍵 |
| GPU グループ | ACE-Step の機械の名前 (YuE2 と同じ GPU なら同じグループ) |
| 最長の曲の秒 | 240 まで (層の `max_seconds`) |
| ライセンスの注記 | `ACE-Step 1.5 (MIT)` |

## 管理画面で足す

[README.md](README.md#管理画面で行を足す) の手順で、種類 `music-gen` の行を足します。

| 欄 | 内容 |
| --- | --- |
| 種類 (`service`) | `music-gen` |
| URL | エンジンの URL (例 `http://10.0.0.6:9000`) |
| API キー | エンジンが鍵を確かめるなら同じ値。空なら何も送らない |
| GPU グループ | エンジンの機械の名前 (例 `remote2`)。既定は `gpu1` |
| 最長の曲の秒 (`max_duration`) | 5〜600、既定 120。`length: "duration"`・`"capped"` のエンジンの `duration` の上限になる (`length: "lyrics"` のエンジンは長さを歌詞が決めるので切らない) |
| ライセンスの注記 (`license_note`) | 管理者の言葉で、エンジンの版・ライセンス (200 字まで) |

## 出どころ

- `apps/backend-rs/core/src/ai_service_client/heavy.rs` (`generate_music`・`music_capabilities`・`await_job`・`fetch_job_output`・`fetch_job_text`)
- `apps/backend-rs/core/src/ai_service_client/music.rs` (`MusicEngine`)・`mock.rs` (`music_job`・`timed_music`)
- `apps/backend-rs/contract/src/music.rs` (`MusicCapabilities`)・`engine.rs` (上限)
- `apps/backend-rs/router/src/job_api.rs` (`music_ask`)・`job_runner.rs` (`compose`・`songs_of`)・`engine_info.rs`
- `apps/backend-rs/core/src/ai_backends.rs`・`config.rs` (行の欄)
- `docs/ai-service-protocols.md`

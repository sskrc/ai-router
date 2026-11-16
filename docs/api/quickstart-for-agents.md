# AI-Router を呼ぶ: エージェント向けクイックスタート

AI-Router の API を、この 1 ファイルだけ読んで呼べるようにした手順です。認証、モデル一覧、チャット、埋め込み、音声、画像、ジョブ、検索、エラーの扱いを、コピーして貼れる形で並べます。

読む人: AI エージェント (人が読んでもよい)。全ルートの表・欄・上限は [reference.md](reference.md)、語は [glossary.md](glossary.md)。

## 0. 先に知っておくこと

- AI-Router は、LLM と AI サービス (埋め込み・文字起こし・読み上げ・OCR・画像や音楽や動画や 3D の生成・音源の分離・高解像度化・Web 検索) を、**URL とトークン**だけで呼べる形で出すサーバーです。チャットのエージェント (ツールを動かすハーネス) は持ちません。
- 互換 API です。OpenAI の SDK (`/v1/chat/completions`・`/v1/embeddings`・`/v1/audio/*`・`/v1/images/generations`) と Anthropic の SDK (`/v1/messages`) の向き先を、AI-Router の URL に替えれば動きます。
- **`model` に書く名前は、必ず `GET /v1/models` の `id` を使います。** 推測した名前 (`gpt-4o` など) は `404 model_not_found` です。
- **トークンの権限の外のことは `403` か `404` です。** 何が使えるかは `GET /v1/capabilities` が答えます。
- 次の 2 つを用意します。無ければ、運用者 (人) に頼みます。

| 値 | 例 | どこから |
| --- | --- | --- |
| URL | `http://192.0.2.10:28090` | 運用者。セットアップの `AI_ROUTER_PUBLIC_URL` |
| トークン | `air_…` | 運用者。AI-Router を入れたホストで `./ai-router-setup.sh tokens <名前>` |

```bash
export AI_ROUTER_URL="http://192.0.2.10:28090"     # 末尾に / も /v1 も付けない
export AI_ROUTER_TOKEN="air_…"                      # 秘密。ログ・履歴・git に残さない
AUTH="Authorization: Bearer $AI_ROUTER_TOKEN"
```

以下の `curl` は、この 2 つの変数と `AUTH` を前提にします。`jq` が無ければ、出力をそのまま読んでください。

## 1. つながるか・何が使えるか

```bash
curl -fsS $AI_ROUTER_URL/healthz                                   # 認証なし。{"status":"ok","version":"…"}
curl -fsS -H "$AUTH" $AI_ROUTER_URL/v1/capabilities | jq .          # このトークンで使えるもの
```

見るところ (`/v1/capabilities`):

- `services[]`: `{"kind": "llm", "state": "up", "rows": 2, "up": 2}`。**`kind` が無い系統は、そのトークンでは使えません。** `state` が `unavailable` は使える行が無い、`down` は落ちている、`up`・`unknown` は呼べます。
- `token`: 自分のクラス・同時実行数・1 分の回数・ファイルの容量。
- `rows[]` と `bundles[]`: 使える行と束。

`401 invalid_token` ならトークンが違う・取り消されています。運用者に頼んでください (推測や再試行では直りません)。

## 2. モデルの一覧

```bash
curl -fsS -H "$AUTH" $AI_ROUTER_URL/v1/models | jq -r '.data[] | [.id, .kind, .state, .images, .tools, .context_length] | @tsv'
```

- `id` を `model` に書きます。`kind` は `row` (1 つのサーバーの 1 モデル) か `bundle` (同じモデルをまとめた名前。AI-Router が空いている行を選びます)。
- `state` が `up` か `unknown` のものを選びます。`down` は `503 model_down` になります。
- 画像を送るなら `images` が `true` (`false` は `400 images_not_supported`)。ツールを渡すなら `tools` が `false` でないもの。
- `external: true` のものは、送った内容がネットワークの外 (公開 API) へ出ます。機密を送る前に確かめてください。
- 一覧に LLM が無ければ、トークンの方針が `llm` を許していないか、`models` が空です。

## 3. チャット

### OpenAI の形

```bash
curl -sS $AI_ROUTER_URL/v1/chat/completions -H "$AUTH" -H "Content-Type: application/json" \
  -d '{"model": "<id>", "messages": [{"role": "user", "content": "こんにちは。一言で自己紹介して。"}], "max_tokens": 256}' \
  | jq -r '.choices[0].message.content'
```

ストリーム (SSE。`data: {…}` が続き、最後が `data: [DONE]`):

```bash
curl -sSN $AI_ROUTER_URL/v1/chat/completions -H "$AUTH" -H "Content-Type: application/json" \
  -d '{"model": "<id>", "stream": true, "stream_options": {"include_usage": true}, "messages": [{"role": "user", "content": "1 から 5 まで数えて"}]}'
```

```python
from openai import OpenAI
client = OpenAI(base_url=f"{URL}/v1", api_key=TOKEN)          # base_url の末尾は /v1
reply = client.chat.completions.create(model="<id>", messages=[{"role": "user", "content": "こんにちは"}])
print(reply.choices[0].message.content)
```

### Anthropic の形

```bash
curl -sS $AI_ROUTER_URL/v1/messages -H "$AUTH" -H "Content-Type: application/json" -H "anthropic-version: 2023-06-01" \
  -d '{"model": "<id>", "max_tokens": 256, "messages": [{"role": "user", "content": "こんにちは"}]}' \
  | jq -r '.content[] | select(.type=="text") | .text'
```

```python
from anthropic import Anthropic
client = Anthropic(base_url=URL, api_key=TOKEN)                # base_url に /v1 を付けない (x-api-key で通る)
reply = client.messages.create(model="<id>", max_tokens=256, messages=[{"role": "user", "content": "こんにちは"}])
```

### ツール (関数呼び出し)

- `tools` を渡すと、モデルの呼び出し (`tool_calls` / `tool_use`) がそのまま返ります。**AI-Router はツールを動かしません。** 呼び手が動かして、結果を次の要求のメッセージで返します (OpenAI は `role: "tool"`、Anthropic は `tool_result`)。
- 例外は Anthropic の形の `web_search` です。`"tools": [{"type": "web_search_20250305", "name": "web_search", "max_uses": 5}]` を宣言すると AI-Router が検索を動かします (トークンに `search` が要る)。

### 覚えておくこと

- 応答のヘッダ `X-AI-Row` が答えた行です。束を呼んだときの会話は、これを次の要求の `X-AI-Prefer-Row` に書くと同じ行に続きます (思考の署名のため)。
- `n` は 1 だけ。画像は `data:` の URL (OpenAI) か base64 (Anthropic) だけで、別の URL は取りに行きません。
- 行の枠が埋まっていると、要求は待ちます (最長 600 秒)。**HTTP の時間切れは 600 秒より長く**取ってください。`stream: true` の要求に `X-AI-Wait-Events: 1` を付けると、待つ間「前に何件」が流れます (標準の SDK は読み飛ばします)。

## 4. 埋め込み

```bash
curl -sS $AI_ROUTER_URL/v1/embeddings -H "$AUTH" -H "Content-Type: application/json" \
  -d '{"model": "<埋め込みの行の id>", "input": ["文 1", "文 2"]}' | jq '.data | length, (.[0].embedding | length)'
```

- `model` は、`GET /v1/capabilities` の `rows[]` のうち `kind` が `embedding` の行の `id` です (`/v1/models` には出ません)。
- 1 回に 2048 件まで。ベクトルは正規化済み。`dimensions` は使えません。
- アイドルのあとの最初の 1 件は数秒遅れます。時間切れを長めに。

## 5. 音声

読み上げ (WAV が返る。声は `GET /v1/engines`):

```bash
curl -fsS -H "$AUTH" $AI_ROUTER_URL/v1/engines | jq '.tts.voices'
curl -sS $AI_ROUTER_URL/v1/audio/speech -H "$AUTH" -H "Content-Type: application/json" \
  -d '{"input": "こんにちは", "voice": "<voices[].id>"}' -o speech.wav
```

文字起こし (録音は音声か動画。multipart):

```bash
curl -sS $AI_ROUTER_URL/v1/audio/transcriptions -H "$AUTH" -F "file=@talk.wav" -F "response_format=text"
```

`response_format` は `json` (既定)・`text`・`verbose_json`・`srt`・`vtt`。読み上げの `input` は 4,096 字まで。

## 6. 画像の生成

```bash
curl -sS $AI_ROUTER_URL/v1/images/generations -H "$AUTH" -H "Content-Type: application/json" \
  -d '{"prompt": "a red bicycle on a beach", "n": 1, "size": "1024x1024"}' \
  | jq -r '.data[0].b64_json' | base64 -d > out.png
```

- `size` の各辺は 64〜4096 の 16 の倍数で、行の上限 (`GET /v1/engines` の `image-gen.max_side`・`max_count`) まで。超えると `400 size_over_limit`・`n_over_limit`。
- 大きいときは `"response_format": "url"` で、仮置きのファイルに置かせて `file_id` で取ります (トークンの `files_bytes` が 0 だと使えません)。

## 7. ファイル → ジョブ → 取り出し (分離・曲・高解像度化・動画・メッシュ)

長い仕事は、ファイルを預け、ジョブを作り、終わるまで聞き、出力を取ります。次は音源の分離の例です (`kind` と `params` は [reference.md の「ジョブ」](reference.md#315-ジョブ-v1jobs))。

```bash
# 1. 預ける (音声・動画・画像だけ。中身で種類を決める)
FILE=$(curl -sS -H "$AUTH" -F "file=@song.mp3" $AI_ROUTER_URL/v1/files | jq -r .id)

# 2. ジョブを作る (202 とジョブの記録が返る)
JOB=$(curl -sS $AI_ROUTER_URL/v1/jobs -H "$AUTH" -H "Content-Type: application/json" \
  -d "{\"kind\": \"separation\", \"input\": {\"file_id\": \"$FILE\"}}" | jq -r .id)

# 3. 終わるまで聞く (state: queued → running → done か failed)
while :; do
  R=$(curl -sS -H "$AUTH" $AI_ROUTER_URL/v1/jobs/$JOB)
  case $(echo "$R" | jq -r .state) in done|failed) break;; esac
  echo "$R" | jq -c '{state, stage, progress}'; sleep 3
done

# 4. 出力を取る (done のとき。failed なら .error.code を読む)
for ID in $(echo "$R" | jq -r '.outputs[].file_id'); do
  curl -sS -H "$AUTH" $AI_ROUTER_URL/v1/files/$ID/content -o "out-$ID"
done

# 5. 片づける (入力・ジョブ・出力)
curl -sS -X DELETE -H "$AUTH" $AI_ROUTER_URL/v1/jobs/$JOB >/dev/null
curl -sS -X DELETE -H "$AUTH" $AI_ROUTER_URL/v1/files/$FILE >/dev/null
```

- `files_bytes` が 0 のトークンは、ファイルを預けられず、ジョブも頼めません (`403 files_not_allowed`)。
- **ファイルとジョブには期限があります** (トークンの `files_ttl_seconds`。既定 1 時間)。残したい出力は必ず自分で保存してください。AI-Router を再起動すると、走っていたジョブは `failed` (`error.code: "restarted"`) になります。
- ジョブは行の枠とモデルの載せ待ちのあいだ `queued` のままです (最長 30 分)。
- ジョブを止めるのは `DELETE /v1/jobs/{id}` です。

## 8. Web 検索

```bash
curl -sS $AI_ROUTER_URL/v1/search -H "$AUTH" -H "Content-Type: application/json" \
  -d '{"query": "rust async runtime", "count": 5, "language": "ja"}' | jq '.results[] | {title, url, snippet}'
```

- トークンに `search` が要ります (無ければ `403 service_not_allowed`)。SearXNG が無い機械は `503 not_configured`。
- 結果の URL は AI-Router は取りに行きません。**検索の語は外の検索エンジンへ出る**ので、機密を語に入れないでください。

## 9. 優先度と窓 (裏の処理をするときだけ)

要求のクラスは `interactive` (人が待つ。既定)・`user_job`・`batch` (裏の処理) です。ヘッダ `X-AI-Priority: user_job` で言います。トークンが許す一番急なクラスより急なものは、断られず下げて受けます (応答の `X-AI-Class` で分かります)。

**`batch` は窓の下でだけ通ります。** 窓の外の `batch` は `429 window_required` です。人が待つ呼び出しなら `batch` にしなくて構いません。裏の処理 (大量のインデックスなど) だけ、次の流れです。

```bash
# 1. 窓を頼む (順番が来るまで最長 wait_seconds。204 ならすぐ頼み直す)
curl -sS $AI_ROUTER_URL/v1/windows -H "$AUTH" -H "Content-Type: application/json" \
  -d '{"work": {"model": "<id>"}, "pending": 500, "oldest_age_seconds": 3600, "wait_seconds": 20}'
# → {"window_id": "win_…", "row": "…", "class": "batch", "max_in_flight": 3, "lease_seconds": 60}

# 2. 窓の下で送る (X-AI-Window と X-AI-Priority: batch。同時に max_in_flight まで)
curl -sS $AI_ROUTER_URL/v1/chat/completions -H "$AUTH" -H "X-AI-Window: win_…" -H "X-AI-Priority: batch" \
  -H "Content-Type: application/json" -d '{"model": "<id>", "messages": [{"role": "user", "content": "…"}]}'

# 3. 20 秒ごとに更新する (state が yield なら、走っている要求を終えて返す)
curl -sS -X POST $AI_ROUTER_URL/v1/windows/win_…/renew -H "$AUTH" -H "Content-Type: application/json" -d '{"pending": 400}'

# 4. 返す
curl -sS -X DELETE -H "$AUTH" $AI_ROUTER_URL/v1/windows/win_…
```

- 更新は 20 秒ごと。60 秒更新が無いと窓は消えます。更新が `404 window_not_found` なら、窓は無い (期限切れ・AI-Router の再起動) ので、`yield` と同じに止めて取り直します。
- `work` は LLM なら `{"model": "<id>"}`、ほかのサービスなら `{"row": "<行の id>"}` (行の id は `/v1/capabilities` の `rows[].id`)。
- `yield` を受けたら、新しい要求は出さず (`429 window_closing`)、走っているものを終えて窓を返します。急ぎの呼び出しが同じ GPU を待っている合図です。

## 10. エラーの扱い

応答の本文は `{"type": "error", "error": {"type": "…", "code": "…", "message": "…"}}` です。**判断には `error.code` を使います** (`message` は `code` と同じで、文ではありません)。

| 状態 | `code` | すること |
| --- | --- | --- |
| 401 | `invalid_token` | 止める。トークンが違う・取り消し済み。運用者に頼む |
| 403 | `service_not_allowed`・`class_not_allowed`・`files_not_allowed`・`origin_not_allowed` | 止める。権限が無い (`/v1/capabilities` で確かめる)。`Origin` を付けて呼んでいないか見る |
| 404 | `model_not_found` | `GET /v1/models` の `id` を使い直す。権限が無い名前も同じ答えになる |
| 404 | `file_not_found`・`job_not_found` | 期限切れか、ほかのトークンのもの。預け直す・頼み直す |
| 400 | `invalid_*`・`unsupported_*`・`*_not_supported`・`*_over_limit` ほか | 要求を直す。同じ要求を再送しても通らない。`code` の意味は [reference.md の「エラー code 一覧」](reference.md#4-エラー-code-一覧) |
| 400 | `images_not_supported` | 画像を読めるモデル (`images: true`) に替える |
| 429 | `too_many_running`・`rate_limited`・`queue_full`・`uploads_busy` | `Retry-After` の秒数 (無ければ数秒) 待って再送。並列を減らす |
| 429 | `window_required` | `batch` を窓の外で送っている。窓を取るか、`batch` をやめる |
| 429 | `window_closing`・`window_full` | 窓を返して取り直す・同時数を減らす |
| 429 | `auth_throttled` | トークンを直す。直るまで送らない |
| 503 | `model_down`・`rows_busy`・`model_busy`・`unavailable` | `Retry-After` (5 秒) 後に再送。何度も続くなら別のモデルを選ぶ |
| 503 | `not_configured` | 止める。この機械にその機能 (SearXNG) が無い |
| 422 | `engine_rejected` | 再送しない。エンジンが値を断った。`error.detail` に理由 (`<code>: <message>`)。値 (`steps`・`negative_prompt`・大きさなど) を直す。受ける値は `GET /v1/engines` の `image-gen` |
| 502 | `upstream_error` | 数回まで再送。続くなら別のモデルへ。詳細はログにだけある |
| 408 | `upload_idle` | ファイルを送る途中で止まった。送り直す |
| 413・415・507 | `file_too_large`・`unsupported_media`・`files_full` | ファイルを小さく・音声動画画像にする・不要なファイルを消す |

再送は、最大 5 回・指数的に間を空ける (`Retry-After` があればそれ) のが目安です。400 と 401・403 を再送しないでください。

```python
import time, requests
RETRY = {"too_many_running", "rate_limited", "queue_full", "uploads_busy", "window_closing", "window_full",
         "model_down", "rows_busy", "model_busy", "unavailable", "upstream_error", "upload_idle", "internal"}

def call(method, path, tries=5, **kwargs):
    for attempt in range(tries):
        r = requests.request(method, URL + path, headers={"Authorization": f"Bearer {TOKEN}"}, timeout=700, **kwargs)
        if r.ok:
            return r
        code = (r.json().get("error") or {}).get("code") if r.headers.get("content-type", "").startswith("application/json") else None
        if code not in RETRY or attempt == tries - 1:
            raise RuntimeError(f"{r.status_code} {code}")
        time.sleep(float(r.headers.get("Retry-After", 2 ** attempt)))
```

## 11. 守ること

- トークン・URL をログ・出力・コミットに残さない。トークンは `Authorization` か `x-api-key` だけで送る。
- ブラウザから直接呼ばない (`Origin` 付きの要求は `403 origin_not_allowed`)。サーバー・CLI・エージェントから呼ぶ。
- `model` は `GET /v1/models` の `id` (埋め込み・窓の行は `GET /v1/capabilities` の `rows[].id`)。
- 時間切れは長く (最長 600 秒の待ちがある。文字起こしは 1 時間かかりうる)。
- ファイルは期限で消える。出力は自分で保存する。
- `external: true` の行には、機密を送らない。
- 窓は、裏の処理 (`batch`) のためのもの。人が待つ呼び出しに使わない。
- 管理 API (`/admin/*`) は呼び手の道具ではありません ([admin-api.md](admin-api.md))。

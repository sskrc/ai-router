# AI-Router 管理 API (`/admin/*`)

運用者と管理画面が使う API です。トークンの作成と取り消し、エンドポイントの表 (行)、束 (画面ではバンドル)、GPU の使われ方の読み取りを扱います。呼び手のアプリ・エージェントは使いません。

読む人: 運用者・管理画面を作る人・管理を自動化するエージェント。呼び手向けの API は [reference.md](reference.md)、語は [glossary.md](glossary.md)。

## 0. 状態の見方

この文書の API は、全部実装済みです。

| 印 | 意味 |
| --- | --- |
| **実装済み** | `apps/backend-rs/router/src/admin.rs`・`window_api.rs` にある。今のサーバーが答える |

§6 の管理 API (R1・R2・R3) は、2026-11-16 に計画として形を先に固定し、全部実装済みです。経緯は方針の文書 `admin-redesign-benchmark-multimodel-2026-11-16.md` と、R1 の記録 `admin-models-discover-unload-2026-11-16.md` にあります。

## 1. 共通

- 認証: 管理トークンだけ。トークンの方針に `"admin": true` があるもの。ほかのトークンは `403 admin_required`、トークンなしは `401 invalid_token`。管理トークンは `ai_router token create --policy <方針に "admin": true>` で作り、アプリには付けません。
- 本文は JSON。エラーは [reference.md の「エラーの形」](reference.md#16-エラーの形) と同じ形で、方針・表・束が使えないとき、理由を英語の文で `error.detail` に足します。`code` は `invalid_policy`・`invalid_token_request`・`invalid_endpoints`・`invalid_bundles` (400)。
- 管理の API と管理の CLI (`ai_router token …`・`endpoints import`・`bundles set`) は同じ関数で動き、どちらで変えても、もう一方の次の要求から見えます。
- 検査に落ちたときは何も変えません。
- セットアップの既定では、`/ui/` と `/admin/` は外に出しません (`AI_ROUTER_ADMIN_PUBLIC = false`。コンテナの中の 127.0.0.1 からだけ)。外から使うなら `true` ([setup.md](../setup.md))。
- 管理画面 (`/ui/`) は、このトークンを聞いて、そのタブの `sessionStorage` にだけ置き、`/admin/...` を呼びます。

## 2. トークン (実装済み)

| 道 | 中身 |
| --- | --- |
| `GET /admin/tokens` | 取り消したものも含む全部: `{"tokens": [{"id", "name", "created_at", "revoked_at", "disabled_at", "policy", "last_used_at"}]}`。時刻はミリ秒。`last_used_at` は最後に呼んだ時刻で、**メモリだけ** (再起動で `null` に戻る。要求ごとに DB へは書かない)。秘密もハッシュも出さない |
| `POST /admin/tokens` | `{"name": "<名前>", "policy": {…}}` で作る。`201 {"token": {…}, "secret": "air_…"}`。**`secret` が出るのはこの答えだけ**で、ルーターはハッシュしか持たない |
| `PUT /admin/tokens/{id}/policy` | `{"policy": {…}}` で、取り消していないトークンの方針を取り替える。トークンと秘密はそのまま。次の要求から新しい方針。`200 {"token": {…}}` |
| `DELETE /admin/tokens/{id}` | 取り消す。次の要求から断る。`200 {"token": {…}}` (`revoked_at` が入る) |
| `PUT /admin/tokens/{id}/disabled` | `{"disabled": true}` で、取り消していないトークンを**一時的に無効**にする。次の要求から、取り消したものと同じに `401 invalid_token` で断る。`{"disabled": false}` で戻すと、**同じ秘密**がまた使える。名前・方針はそのまま (無効の間も方針を変えられ、取り消せる)。`200 {"token": {…}}` (`disabled_at` は無効にした時刻、戻すと `null`。2 回無効にしても最初の時刻のまま) |

- 名前は 1〜64 字・制御文字なしで、取り消していないトークンの中で 1 つだけ。
- `policy` の読み方は CLI の `--policy` のファイルと同じです。欄は [reference.md の「トークンの方針」](reference.md#13-トークンの方針-policy)。`max_class` だけを書けば `default_class` も同じになります。知らない欄・使えない値は `400 invalid_policy`。
- 呼んでいるトークン自身は、この API では取り消せず、無効にもできず、`admin` も外せません (`409 own_token`)。閉め出されたときの道は CLI だけです。
- 名指したトークンが無ければ `404 not_found`。

```bash
curl -sS -X POST $AI_ROUTER_URL/admin/tokens -H "Authorization: Bearer $AI_ROUTER_ADMIN_TOKEN" -H "Content-Type: application/json" \
  -d '{"name": "my-app", "policy": {"models": ["*"], "services": ["llm", "embedding"], "max_class": "user_job"}}'
```

## 3. エンドポイントの表 (行) (実装済み)

| 道 | 中身 |
| --- | --- |
| `GET /admin/endpoints` | `{"rows": […], "status": […], "checked_at": <ミリ秒>}`。`rows` は表そのままで、**鍵は出さない** (鍵のある行は `api_key: ""`)。`status` は行ごとに `id`・`service`・`reach`・`liveness`・`latency_ms`・`error`・`busy`・`loaded`・`problem` (落ちている行だけ。`{"code", "detail"}`。`code` は `refused`・`timeout`・`dns`・`tls`・`unauthorized`・`http_status`・`bad_response`・`model_missing`。`detail` は `error` と同じ文。それ以外は `null`)・`server` (LLM の行の、サーバーがモデルについて言ったこと `{"context_length", "images", "thinking", "tools"}`。行の窓・画像・思考を空にしたときに読まれる値で、表に書いた値は入らない。言わない欄は `null`。巡回がまだ聞いていない行は `server: null`) |
| `PUT /admin/endpoints` | `{"rows": […]}` で表を**丸ごと**取り替える (`ai_router endpoints import` と同じ検査)。答えは `{"rows", "status", "imported": {"rows", "per_service"}, "bundles_losing_rows": [{"bundle", "missing"}]}` (`checked_at` は付かない)。`bundles_losing_rows` は、表から消えた行をまだ名指ししている束 |
| `POST /admin/endpoints/rename` | `{"from": "<今の id>", "to": "<新しい id>"}` で、行の id (API でのモデルの名前) を替える。束の `members`・トークンの方針の `models` (取り消したトークンも)・ベンチマークの結果の id も、1 回の書き込みで一緒に替わり、鍵は行に残る。答えは `GET` と同じ形。誤りは `400 invalid_id` (`[A-Za-z0-9._:-]` の 1〜64 字でない)・`404 not_found`・`409 id_taken` (ほかの行か束がその名前)。同じ名前なら何もしない。古い名前で呼んでいる呼び手は、新しい名前に直す ([readable-row-ids-2026-11-24.md](../AI/prs/readable-row-ids-2026-11-24.md)) |

- 行の欄: `service` (種類)・`url`・`group`・`id`・`api_key`・`model`・`label`・`temperature`・`context_length`・`images`・`thinking`・`thinking_level`・`thinking_levels`・`thinking_wire`・`max_parallel`・`router_mode`・`allowed_models`・`max_images`・`max_image_side`・`max_duration`・`license_note`。どの欄をどの種類が持てるかは [ai-features.md の「エンドポイントとグループ」](../ai-features.md#エンドポイントとグループ)。持てない欄は読むときに捨てます。
- `service` は `ollama`・`openai`・`anthropic`・`strata`・`whisper`・`yomitoku`・`face`・`clip`・`kokoro`・`separator`・`image-gen`・`music-gen`・`yue2-turbo`・`tts-wrapper`・`triposr`・`trellis2`・`hyperflow`・`embedding` の 17 種です (`deploy/ai-services.json`)。
- **LLM の行 (`ollama`・`openai`・`anthropic`・`strata`) は 1 行 = 1 モデル**です。同じ URL にモデルごとの行を並べます。
- 取り込みは厳密です: 形の違う行・知らない種類・URL のない行・同じ id の行が 1 つでもあれば、行の番号を挙げて断り (`400 invalid_endpoints`)、表は変わりません。空の表も断ります。id の無い行には、`service`・`url`・`model` から決まる id を付けます。
- **行の id は、API でのモデルの名前**です (`GET /v1/models` の `id`、要求の `model`)。管理画面は、新しい行の id をモデルの名前から作ります (`/` などは `-` に。ほかの行か束と重なれば `-<GPU グループ>`、`-2`…)。id を替えるのは `PUT` でなく `rename` で: `PUT` で id を書き換えると、別の行として扱われ、鍵が残らず、束からも抜けます。
- **鍵の扱い**: 鍵はサーバー (種類と URL の組) のものです。`PUT` で行の `api_key` が `""` なら、同じ id・同じ URL (末尾の `/` は見ない) の今の行の鍵を残します。そういう行が無い (サーバーに足したモデルの行) なら、同じ種類・同じ URL の保存済みの行の鍵を使います ([key-follows-server-2026-11-25.md](../AI/prs/key-follows-server-2026-11-25.md))。どちらでも鍵が決まらない行 (URL を変えた行。鍵はもらった URL にだけ送るため。または、同じ URL の行どうしで鍵が違う) は、行の番号と id を `error.detail` に挙げて表ごと断ります (`400 invalid_endpoints`。鍵を黙って落とさない)。欄が無ければ鍵を消します。文字があれば、それが新しい鍵です。`GET` の表示のまま送れば、鍵は変わりません。
- `reach` は URL から決まります: `this_machine` (ループバック)・`other_node` (私的なアドレス・ローカルの名前)・`hosted_api` (公開アドレス)。`liveness` は `up`・`down`・`unknown`。`error` は、鍵のある行では `": "` より前だけ (`HTTP 401 Unauthorized`)。
- `tts-wrapper`・`triposr`・`trellis2`・`hyperflow` の行は、URL が私的なアドレスでなければ設定の検査が `needs_private_address` で断ります。鍵は `X-API-Key` で、その行の URL にだけ送ります ([ai-router.md の「別の機械のエンジン」](../ai-router.md#別の機械のエンジン-tts-wrappertriposrtrellis2hyperflow))。

## 4. 束 (バンドル) (実装済み)

| 道 | 中身 |
| --- | --- |
| `GET /admin/bundles` | `{"bundles": [{"id", "label", "members"}]}` |
| `PUT /admin/bundles` | `{"bundles": […]}` で取り替える (`ai_router bundles set` と同じ検査)。答えは同じ形 |

```json
{"bundles": [{"id": "gemma4", "label": "Gemma 4", "members": ["local-gemma", "cloud-gemma"]}]}
```

- `members` は表にある、`model` を持つ LLM の行の id。`id` は行の id や別の束の id と重ならないこと (方針の `models` は行と束を同じ名前の空間で数える)。`label` は省ける (省くと `id`)。同じ行を 2 回書くと 1 回にします。`[]` で束をなくします。使えない束は `400 invalid_bundles`。
- 束を持つのは AI-Router だけです。呼び手は編集せず、`model` に名前で書くだけです。

## 4.1 一時的に無効にする: GPU グループ・行・束 (実装済み)

| 道 | 中身 |
| --- | --- |
| `GET /admin/disabled` | 無効にしているもの: `{"groups": [<GPU グループ>], "rows": [<行の id>], "bundles": [<束の id>]}` (名前の順) |
| `PUT /admin/disabled` | `{"kind": "group" \| "row" \| "bundle", "name": "<名前>", "disabled": true \| false}` で 1 つを無効にする・戻す。答えは `GET` と同じ形 (変えた後) |

- **行が無効** = その行の id が無効、またはその行の `group` が無効。LLM の行だけでなく、どの種類の行にも効きます。
- 効くのは**次の要求から**です。動いている呼び出しは止めません。
- 呼び手への効き方: 束は無効な行を除いて選びます (前のターンの行が無効なら、ほかの行へ)。束自体が無効、束の行が全部無効、束に入っていない行を名指し、は `503 model_disabled` (`Retry-After` なし)。種類で頼むサービス (OCR・文字起こしなど。行を選ぶのはルーター) は、無効な行を候補から外し、無効な行しか無ければ `503 model_disabled`。高解像度化は、この機械の GPU グループが無効なら `503 model_disabled`。方針で使えない名前は、無効でも `404 model_not_found` のままです。`GET /v1/models`・`GET /v1/capabilities` は、無効なものを消さずに `state: "down"` と言います。`GET /v1/engines` は無効な行を出しません ([ai-router.md の「一時的に無効にする」](../ai-router.md#一時的に無効にする-トークンgpu-グループ行束))。
- 無効にするとき、表に無い行・グループ、無い束は `404 not_found`。戻すのは、無い名前でも断りません (残りの片付け)。`kind` が違う・欄が足りないと `400 invalid_json`、名前が空だと `400 invalid_disabled`。
- 名前が替わる・消えるとき: 行の `rename` は無効も一緒に付け替えます。表 (`PUT /admin/endpoints`)・束 (`PUT /admin/bundles`) の置き換えで無くなった行・グループ・束は、無効の一覧からも消えます (同じ名前で作り直したものが、はじめから無効にならないように)。グループの名前の変更は表の置き換えなので、無効は引き継ぎません (管理画面は、無効のグループの名前を変えさせません)。
- 管理の操作 (ベンチマーク・アンロード・モデル一覧の取得・名前の付け替え) と死活の巡回は、無効な行にも今までどおり働きます。

## 5. GPU の使われ方 (実装済み)

`GET /admin/arbiter` (管理トークン)。

```json
{"gpu": [{"group": "gpu1", "models": [{"service": "ollama", "model": "gemma4", "users": 1, "size": 5000000000, "idle_seconds": null, "yield_requested": false}],
          "model_waiting": 0, "budget": 11000000000}],
 "windows": [{"id": "win_…", "token": "…", "row": "…", "model": {"group": "…", "service": "…", "model": "…"}, "age_seconds": 12, "pending": 100,
              "in_flight": 1, "max_in_flight": 3, "yielding": null, "expires_in_seconds": 48}],
 "demands": [{"token": "…", "row": "…", "model": {…}, "pending": 100, "oldest_age_seconds": 600, "score": 9.3, "seen_seconds_ago": 4}]}
```

- `gpu`: グループごとの、載っているモデルとその使用の数 (`users`)・大きさ (バイト。不明は `null`)・予算 (量 − 余白。不明は `null`)・待っている数。
- `windows`: 開いている窓。`yielding` は `yield` を言われた理由 (`urgent`・`drained`・`other_model`)。
- `demands`: 窓を待っている需要とその得点。
- 管理画面は 3 秒ごとにこれを読みます。呼び手のアプリは使いません。

## 5.1 最近の要求と GPU を読む: `GET /admin/activity`・`GET /admin/gpus`

どちらも管理トークンで読みます (管理画面の「ログ」と「状態」が使います)。

```
GET /admin/activity?limit=<n≤500>&failed=<bool>&row_id=<行の id>&token=<トークンの名前>
→ 200 {"entries": [{"at": <ミリ秒>, "token_name": "app" | null, "route": "/v1/chat/completions", "row_id": "gemma4" | null,
                    "model": "gemma4:e4b" | null, "status": 200, "took_ms": 812, "waited_ms": 40 | null,
                    "error": {"code": "model_busy", "message": "…"} | null}]}
```

- 直近の呼び出し (`/v1/*` の POST) を新しい順に。**メモリの輪 (1,000 件)** で、再起動で消えます。呼び手の本文・ファイル・文は記録しません。
- `row_id`・`model` は、行を選んだ呼び出しだけ (行に着く前に断られたものは `null`)。行で失敗した呼び出し (`upstream_refused` など) にも付きます。チャット (`/v1/chat/completions`・`/v1/messages`) は、行に着く前に断られたものも、呼び手が名指したモデル (行か束の名) を `model` に入れます (`row_id` は `null`)。`took_ms` は要求が着いてから応答の頭が返るまで (ストリームやジョブは頭が先に返ります)。`waited_ms` は行の番を待った時間で、測る道だけ。`error` はルーター自身の失敗の `code` と文、状態が 400 以上の応答では `http_<状態>`。
- `limit` の既定は 100 (`invalid_limit`)、`failed` は `true`/`false` (`invalid_failed`)。

```
GET /admin/gpus
→ 200 {"gpus": [{"id": "gpu1", "name": "Tesla P40", "vram_total": 25769803776 | null, "vram_used": 6442450944 | null,
                 "loaded": [{"row_id": "local", "model": "gemma4", "since": <ミリ秒> | null, "in_use": true, "vram": 6442450944 | null,
                             "unloadable": true}]}]}
```

- GPU グループごと。`name` は設定 `[groups.<id>] label` (無ければ `id`)。`vram_total` は量が分かっているときだけ、`vram_used` は載っているモデルの全部が大きさを言っているときの合計です (分からない値は `null` で、`0` にしません)。`loaded` はアービターの表のモデルで、`since` は表に載った時刻です。
- `row_id` は、そのモデルの行の id です。LLM の行はモデルで、それ以外の行はグループとサービスで引きます (TRELLIS.2 の表のモデルはパイプラインごとで、行の名はありません)。行の無いモデル (拡大の `upscaler`) は、サービスの名前が入ります。`unloadable` は、§6.2 の `POST /admin/endpoints/unload` に下ろし方があるかです。行の無いモデル・YuE2-Turbo (`yue2-turbo`)・Anthropic・`router_mode` でない `openai` の行は `false` です。

## 6. モデル一覧の取得・アンロード・ベンチマーク・文書 (R1・R2・R3。実装済み)

この節の API は全部実装済みです。すべて管理トークン (`/admin/*`) で使います。エラーは §1 と同じ形です。方針の文書は `admin-redesign-benchmark-multimodel-2026-11-16.md` (判断 J1〜J9・取り決め・段) です。

| 段 | 入るもの |
| --- | --- |
| R1 | `POST /admin/models/discover`・`POST /admin/endpoints/unload`、`openai` 行の思考の欄・router mode のモデルごとの `/props`。**実装済み** (§6.1・§6.2) |
| R2 | `POST`・`GET`・`DELETE /admin/benchmarks` (ベンチマークの実行・結果・取り消し)。**実装済み** (§6.3) |
| R3 | `GET /admin/docs` (この文書たちを画面へ渡す)。**実装済み** (§6.4) |

### 6.1 `POST /admin/models/discover` (R1。実装済み)

サーバー (種類 + URL + 鍵) に、持っているモデルの一覧を尋ねます。管理画面が「サーバーを 1 つ登録し、モデルにチェックを入れて行を作る」ために使います (「1 行 = 1 モデル」の内部表現は変えません)。

```
POST /admin/models/discover
{"service"?: "openai" | "anthropic" | "strata" | "ollama", "url": "<サーバーの URL>", "api_key"?: "<鍵>", "row_id"?: "<保存済みの行の id>"}
→ 200 {"service"?: "<種類>", "models": [{"id": "<モデルの名前>", "loaded"?: true | false | null, "context_length"?: <トークン>, "images"?: true | false}], "router_mode"?: true | false | null, "note"?: "<補足>"}
```

- `row_id` があれば、その行の保存済みの鍵を使います (鍵を画面に戻さないため)。
- `service` を省くと、`openai`・`ollama`・`anthropic`・`strata` の順に試し、最初に答えた種類を答えの `service` に入れます。全部だめなら、答えがあった失敗 (鍵の拒否など) を、つながらなかった失敗より先に返します。
- 尋ねる先は、OpenAI 互換の `GET /models`・Anthropic と Strata の `GET /v1/models` (ページ送り)・Ollama の `GET /api/tags`。
- `router_mode` は、llama-server の router mode かの判定 (`/props` の `role: "router"`)。分からなければ `null`。
- `context_length`・`images` は、一覧がそのモデルについて言う窓と画像 (`meta.n_ctx`・vLLM の `max_model_len`・Anthropic の `max_input_tokens`・router mode の起動引数、`architecture.input_modalities`・Anthropic の `capabilities.image_input`)。言わなければ欄ごと出ません。管理画面はモデルを選ぶときにこれを並べ、表には書きません (空の欄はサーバーの値になる)。一覧のほかには何も尋ねません (Ollama の `/api/show`・モデルごとの `/props` は、保存のあとの巡回が読む)。
- 誤り: `400 invalid_service` (種類が `openai`・`anthropic`・`strata`・`ollama` でない)・`400 invalid_url` (`error.detail` に理由。`http`・`https` 以外・ユーザー名とパスワード・`?` と `#`・リンクローカルのアドレスは断る)・`404 not_found` (`row_id` の行が無い)・`502 discover_unreachable`・`discover_refused`・`discover_unreadable` (サーバーに届かない・断られた・答えが読めない。`detail` つき)・`504 discover_timeout` (全体で 30 秒)。鍵は答えにもログにも出ません。`api_key` が無く `row_id` があるとき、保存済みの鍵を使うのは、種類と URL がその行と同じときだけです。

### 6.1.1 `POST /admin/models/check` (実装済み)

保存した行のモデルを**実際に呼んで**、Thinking・Effort・画像入力・コンテキスト長を確かめ、結果を `router.db` (`model_checks`) に保存します。管理画面のモデルのペインの「自動取得」が、部分ごとに順に呼び、見つかった値を欄に設定します。記録は [model-checks-2026-11-25.md](../AI/prs/model-checks-2026-11-25.md)。

```
POST /admin/models/check   {"row_id": "<保存済みの行の id>", "part": "thinking" | "effort" | "images" | "context"}
→ 200 {"found": {"part": "<part>", …今回わかったこと}, "checked": Checked}
```

- `thinking`: 種類の送り方ごと (OpenAI 互換は `reasoning_effort`・`chat_template_kwargs`・`chat_template_effort`・`reasoning_budget`、Anthropic は `disabled`・`between_tools`・`budget_tokens`、Strata は `disabled`・`budget_tokens`、Ollama は `think` の 1 つ) に、「考えて」「考えないで」の 2 回呼びます。返りの最初の部分が考え (`reasoning_content`・thinking ブロック・Ollama の `thinking`) か、本文の先頭の `<think>` か、答えかを見て、そこで止めます。`found`: `{"support": "toggle" | "always" | "none", "wire": <送り方> | null, "in_content": bool, "tries": [{"wire", "on", "off", "detail"?}]}`。`on`・`off` は `thought` (考えた)・`in_content` (本文に `<think>` で考えた)・`plain` (考えなかった)・`refused` (その送り方を断られた)。オンで考えてオフで考えない最初の送り方があれば `toggle` とその送り方、どれでも考えるなら `always` (送り方は保存しない)、どれでも考えないなら `none`。問いは段を踏む計算問題です (必要なときだけ考えるモデルにも考えさせるため)。`in_content` が真なら、AI-Router は本文の考えを分けないので、サーバーが考えを分けて返すように設定します (llama-server なら `--reasoning-format`)。
- `effort`: サーバーが一覧 (`/v1/models`) でモデルの深さを申告していれば (パッチを当てた llama-server の `reasoning_efforts`・`reasoning_effort_aliases`、sskrc/ai-router#20)、**呼ばずに**それを使います。モデルを読み込まず、順番も取りません。選べる深さは、申告のうち `none` と読み替えのキーを除いたもの (テンプレートが区別する段階)。`tries` の各段に `declared: true` と、読み替えなら `read_as` が付きます。申告が無いときは次のとおり測ります。Thinking を試して考えるモデルと分かっていること (行が書いていてもよい) が要ります (無ければ `400 effort_needs_thinking`)。見つかった送り方 (なければ行の・種類の先頭) が運べる深さ (OpenAI 互換の `reasoning_effort` なら `minimal`〜`xhigh`、Anthropic は `low`〜`max`、Strata は `low`〜`high`。`chat_template_kwargs` は深さを運ばない) を 1 つずつ付けて、段の多い問いを聞き、考えの断片 (ほぼ 1 トークン) を 1,500 まで数えて止めます。サーバーが受け付けた深さのうち、いちばん浅いものの量がいちばん深いものの 6 割未満なら (いちばん深いものが 1,500 まで考えたときは、いちばん浅いものが 1,125 以下で止まっていても)「深さで考える量が変わる」として、受け付けた深さを選べるものにします。変わらない (サーバーが深さを無視する) なら選べる深さは無し。受け付けた深さがどれも 1,500 まで考えたときは差が分からないので `capped: true` で、やはり選べる深さは無し (Strata の深さは予算の帯で、どれも 1,500 を超えうる)。`found`: `{"wire", "levels": [<選べる深さ>], "capped": bool, "tries": [{"level", "taken", "thinking", "detail"?}]}`。行の `thinking_levels` が空なら、`/v1/models`・`/v1/capabilities` の `thinking_levels` と呼び出しはこの `levels` を使います。
- `images`: 64×64 の赤一色と青一色の PNG を 1 枚ずつ付けて「何色か 1 語で」と聞きます。両方を正しく答えたら読めた、どちらかを違えた・断られた (4xx) なら読めない。`found`: `{"supported": bool, "answer": "<赤への答え> / <青への答え>"}` (断られたときは理由)。
- `context`: 短く呼んでモデルを読み込んだあと、読み込まれたモデル自身の `/props` の `n_ctx` を読みます (ルーターモードは `/props?model=`。一覧が言う窓より先)。`/props` の無いサーバーは、呼び出しと同じ読み方の値 (Ollama は AI-Router が送る `num_ctx`、公開の API はモデルの窓)。`found`: `{"tokens": <トークン>}`。
- 試さなくても、サーバーが深さを申告していれば、巡回がそれを読みます。`none` があれば思考を切れる (`toggle`)、送り方は `reasoning_effort` (深さを運ぶ。llama-server はトップレベルの `reasoning_effort` を読み、`"reasoning": {"effort": …}` の形は読まない)、行が選べる深さを持たなければ申告の段階を選べる深さにします (`/v1/models`・`/v1/capabilities` の `thinking_levels`)。`GET /admin/endpoints` の `status[].server` には `thinking_levels` (申告の段階) と `thinking_aliases` (`{"high": "xhigh"}` のような読み替え) が出ます。
- `Checked` は、そのモデルについて保存してある全部: `{"thinking": {"support", "wire", "in_content", "tries", "checked_at"} | null, "effort": {"wire", "levels", "capped", "tries", "checked_at"} | null, "images": {"supported", "answer", "checked_at"} | null, "context": {"tokens", "checked_at"} | null}` (`checked_at` はミリ秒)。`GET /admin/endpoints` の `status[].checked` も同じ形です。
- 保存は種類・URL (末尾の `/` を除く)・モデル名ごとで、鍵は含みません。試した部分だけ上書きします。
- **読み方**: 行がその欄を空にしていると、`/v1/models`・`/v1/capabilities`・呼び出しは「行 → 試した結果 → サーバーの申告」の順に読みます。ただし選べる深さ (`thinking_levels`) は、サーバーが今それを申告していれば (`reasoning_efforts`) **申告を試した結果より先に**読みます (試した結果は前の申告のこともあるため)。自動取得も、申告のあるサーバーでは選べる深さを欄に書かず、空にしてサーバーの今の申告に任せます。呼び出しは、試した送り方で Thinking のオン・オフを送り、試した窓で使用量を数えます。ルーターモードで読み込まれていないモデルでも、保存した値を使います。ただし Ollama の窓は AI-Router が決めて送る `num_ctx` なので、試した窓は保存して見せるだけで、呼び出しには使いません。
- 試すときはモデルを GPU に読み込みます。外からの呼び出しと同じ順番待ち (行のスロット・GPU グループ。優先度は `user_job`) を通り、試すために読み込んだモデルは終わったら下ろします (ベンチマークと同じ)。全体で 10 分まで。
- 誤り: `400 not_llm` (モデルの行でない)・`invalid_json`、`404 not_found` (行が保存されていない)、`502 check_failed` (呼び出しが失敗。`detail` つき、鍵は伏せる)・`check_empty` (答えが空)・`check_unsaid` (読み込んでも窓を言わない)、`503 model_busy`・`rows_busy` (順番が来ない)、`504 check_timeout`。

### 6.2 `POST /admin/endpoints/unload` (R1。実装済み)

行のモデルを GPU から下ろします。下ろし方を持つ行はすべて対象です: `router_mode` が真の `openai` 行・Ollama・`strata` 行・AI サービス (`/api/ai/unload`)・独自 API のエンジン (haru-server・TripoSR・TRELLIS.2・HyperFlow・`tts-wrapper`)。YuE2-Turbo だけは下ろす道を持ちません。

```
POST /admin/endpoints/unload   {"row_id": "<行の id>"}
→ 200 {"released": true | false, "detail"?: "<補足>"}
```

- `released: false` は失敗の HTTP 状態ではなく、理由を `detail` に日本語で言います: 行がモデルを持つ LLM の行でない・Anthropic の行 (下ろす仕組みが無い)・`router_mode` が真でない `openai` 行・モデルを今使っている処理がある・サーバーが断った・まだ載っている、など。行の id が無ければ `404 not_found`。下ろし方は、Ollama は `keep_alive: 0`、`router_mode` が真の llama-server は `POST /models/unload`、`strata` 行は `POST /v1/unload` (処理中は `409` で、`released: false` と理由。行の URL が llama-swap なら、`/health` が JSON でないのでそうと分かり、`POST /api/models/unload/<行の model>` でその行のモデルだけを下ろし、`GET /running` で消えたのを確かめる。sskrc/ai-router#21) で、GPU の順番待ちが別のモデルのために下ろすときと同じです。
- LLM でない行 (2026-11-30、[unload-every-model-2026-11-30.md](../AI/prs/unload-every-model-2026-11-30.md)): AI サービスは `POST /api/ai/unload`、独自 API のエンジンはそれぞれの道 (haru-server は `POST /unload`、`X-API-Key`) で、GPU の順番待ちが下ろすときと同じです。同じグループ・同じサービスの行は表の上で 1 つのモデルなので、その行のすべての URL に 1 回ずつ頼みます。そのモデル (TRELLIS.2 ならどれかのパイプライン) を処理が使っていれば下ろしません。頼んだあとにエンジンの状態 (`/api/ai/status` の `loaded`、haru-server の `/health` の `ready` など) を読み直し、まだ載っていると言えば `released: false` です。断った・応えなかったときも `released: false` で、理由の文は短く、エンジンの言葉はログにだけ残します。YuE2-Turbo は「仕組みが無い」と言います。

### 6.3 `POST /admin/benchmarks`・`GET /admin/benchmarks`・`DELETE /admin/benchmarks` (R2。実装済み)

行 (= モデル) ごとに、どれだけ速いかを測ります。実装は `apps/backend-rs/router/src/benchmark.rs` と `benchmark/`、記録は [benchmarks-2026-11-16.md](../AI/prs/benchmarks-2026-11-16.md)。

```
POST /admin/benchmarks   {"row_ids"?: ["<行の id>", …]}     (本文なし・{} は「既定の行」)
→ 202 {"run_id": "bench_…"}

GET /admin/benchmarks
→ 200 {"running": true | false,
       "progress"?: {"run_id", "total", "done", "current_row_id"?},     (走行中だけ)
       "results": [BenchResult, …]}                                       (行の表の順。結果のある行だけ)

DELETE /admin/benchmarks
→ 200 {"cancelled": true | false}     (走行中の測定があったか)
```

**走り方。**

- 測定は**自動では始まりません** (起動時にも、行を足したときにも)。POST した 1 本の走りが、行を**表の順に 1 行ずつ**測ります (同時に 2 つ走らせると互いを測ってしまうため)。走りは 1 つだけで、走行中の POST は `409 benchmark_running` です。
- 各行は、外向けの入口と同じ順番待ちを通ります。行のスロットと、行のモデルのアービターでの使用 (`use_model`) を、優先度 `batch` (最も低い) で待ちます。ほかの呼び出しが待っている・使っているモデルは奪いません。待ちは `Serving::model_wait` (既定 10 分) までで、過ぎた行は `failed` (`model_busy`) で、走りは次へ進みます。窓 (`X-AI-Window`) は要りません。
- 1 行の失敗で走りは止まりません。失敗した行は `status: "failed"` と `error` を残して次へ進みます。
- 測った後、そのモデルを**ベンチマークが読み込んだ**とき (測る前にアービターの表に無かった) で、ほかに使っている呼び出しが無ければ、モデルを降ろします (Ollama の `keep_alive: 0`・ルーターモードの llama-server・AI サービスの unload)。測る前から載っていたモデルは、そのままにします。降ろせない行 (単体の llama-server・公開の API・YuE2-Turbo) は何もしません。
- `DELETE` は走りを止めます。測っていた行は途中で止め、**何も残しません** (前の結果があれば、それが残ります)。まだ着いていない行は未実行で、前の結果のままです。それまでに測り終えた行の結果は残ります。HTTP の接続を開いたままにするエンジンの測定 (`triposr`) だけは、エンジンの答え (最長 330 秒) が返ってから止まります。止まるまでの間に `POST` すると `409` です。

**測る行。**

| `row_ids` | 対象 |
| --- | --- |
| 省略 (または本文なし) | **公開の API でない行**のうち、**重い生成系を除く全部**。公開の API とは、URL が公開のアドレスの行 (`row_reach` が `hosted_api`。OpenAI・Anthropic の本家など。呼ぶたびに課金され、時間が回線の遅れを含む)。重い生成系は `image-gen`・`music-gen`・`yue2-turbo`・`hyperflow`・`triposr`・`trellis2` |
| 名指し | 名指した行**だけ**。公開の API の行も、重い生成系の行も、名指したときだけ測ります (課金は呼び手の判断)。同じ id は 1 回、順番は書いた順 |

誤り: `400 invalid_json` (本文が JSON でない・知らない欄)・`400 unknown_row` (表に無い id。`error.detail` に id を並べる。何も始めません)・`400 no_rows` (測る行が 0 件: `row_ids: []`、または既定の対象が無い)・`403 admin_required`・`409 benchmark_running`。

**`BenchResult`。**

```
{"row_id": "…", "service": "…", "model"?: "…", "kind": "…",
 "status": "ok" | "failed" | "skipped",
 "summary": "<要約。日本語>", "metrics": [{"key": "…", "value": <数>, "unit": "…"}],
 "grade"?: "A" | "B" | "C" | "D", "took_ms": <数>, "measured_at": <unix 秒>,
 "error"?: {"code": "…", "message": "…"}}
```

- `kind` は呼び出しの種類の名前 (トークンの方針の `services` と同じ): `llm`・`embedding`・`whisper`・`ocr`・`faces`・`clip`・`tts`・`separation`・`background-removal`・`image-gen`・`music`・`video-gen`・`mesh-gen`・`dialogue`。
- `took_ms` は、その行にかかった全体 (順番待ち・モデルの読み込み・先打ち・測定) で、測った値そのものではありません。測った値は `metrics` です。`measured_at` は測り終えた時刻 (unix 秒)。
- `status: "ok"` は測れた。`"failed"` は測れず、`error` に理由 (`code` と、エンジンの言葉・こちらの説明の `message`。200 字まで、行の鍵は書かない)。`"skipped"` は測らなかった (`summary` に理由。モデルが空の LLM の行など)。
- `metrics` の**最初**が段を付けた数です。キーと単位は種類ごとに決まっています:

| 種類 | `metrics` (キー: 単位) | 測り方 |
| --- | --- | --- |
| LLM | `tokens_per_second`: tokens/s、`first_token_ms`: ms、`output_tokens`: tokens | まず 1 トークンだけ頼んで捨て (モデルを時計の外で読み込む)、次に短い質問 1 つ (`Explain in detail why the sky is blue.`) を最大 128 トークン、ストリーミングで、思考は切って。初回トークン = 最初の断片が来るまで。速さ = 最初の断片より後のトークン数 ÷ 最初の断片から終わりまで。トークン数はサーバーが数えたもの (usage)、無ければ受けた断片の数 (見積り。`summary` に書く)。出力が 2 トークン未満・時間が 1 ms 未満なら速さは出さず (`ok` で `tokens_per_second` なし・段なし)。打ち切り 120 秒 |
| embedding | `latency_ms`: ms | 1 文を 2 回、1 回目は捨てる |
| whisper | `real_time_ratio`: x real time | モデルを読み込み、30 秒の音 (16 kHz モノラルの WAV) を 1 回。音の秒 ÷ かかった秒 |
| OCR (`yomitoku`)・顔 (`face`) | `latency_ms`: ms、`images_per_second`: images/s | モデルを読み込み、1 枚を 2 回、1 回目は捨てる |
| CLIP (`clip`) | `latency_ms`: ms、`queries_per_second`: queries/s | モデルを読み込み、8 つの検索語を 1 つの要求で 2 回、1 回目は捨てる (旧と同じく、テキスト側だけ) |
| 読み上げ (`kokoro`・`tts-wrapper`) | `real_time_ratio`: x real time | 日本語の声があればそれ (無ければ先頭) で 1 文。合成した音の秒 ÷ かかった秒。kokoro はモデルを先に読み込み、tts-wrapper は 1 回目 (エンジンの起動を含む) を捨てる |
| 音源の分離 (`separator`) | `real_time_ratio`: x real time、`duration_ms`: ms | モデルを読み込み、30 秒のステレオ 44.1 kHz の音。モデルは行に許されたうちエンジンが先に挙げるもの |
| image-gen | `duration_ms`: ms | 512x512 (行の `max_image_side` がそれ未満ならそれ) を 1 枚 |
| music-gen・yue2-turbo | `duration_ms`: ms | `piano, calm`、10 秒 (行の `max_duration` か、エンジンの上限がそれ未満ならそれ。歌詞で長さが決まるエンジンは長さを指定しない)。歌詞は、無くて済むエンジンなら無し。譜面は付けない |
| hyperflow (video-gen) | `duration_ms`: ms | 行の `max_duration` 以下で最も短い (56 フレーム) 動画を、最小の大きさ (640x352) で 1 本。モデルが載っていなければ読み込みを含み、`summary` に書く |
| triposr (mesh-gen) | `duration_ms`: ms | 512x512 の絵 1 枚から GLB を 1 つ。同上 |
| trellis2 (mesh-gen) | `duration_ms`: ms | 512x512 の絵 1 枚から、パイプライン `512` で GLB を 1 つ (エンジンのジョブを追う) |

  生成系は動画・メッシュ・曲・画像のファイルを**取りに行きません** (測るのはエンジンの仕事で、回線ではない)。重い生成系の打ち切りは全体で 15 分 (超えたら `timeout`)。測る入力 (画像・音) はルーターが測るたびに同じものを自分で作ります (サンプルのファイルは持ちません)。実物の写真・顔・声ではないので、顔のない絵・声でない音による差が出ることがあります (記録の「見られなかったこと」)。

- **`error.code`**: `model_down` (巡回が行のサーバーに届かないと見ている。呼ばない)・`model_busy` / `rows_busy` (順番が来なかった)・`timeout` (打ち切り)・`upstream_error` (エンジン・サーバーの失敗。`message` にその言葉)・`load_failed` (モデルの読み込みに失敗)・`empty_reply` (LLM が何も答えなかった)・`no_voice` / `no_model` / `no_output` (エンジンが声・モデルを挙げない、ジョブが何も作らない)・`unreadable_audio`・`unsupported`・`out_of_memory` (triposr の 507)・`invalid_row`・`internal`。
- 結果は `router.db` の `benchmarks` に**行ごとの最新**だけを残します (署名 = 種類・URL・`model`)。行を編集して署名が変わった・行を消した結果は、次の `GET` で消えます (戻りません)。測り直した行は結果が入れ替わります (失敗も入れ替わるので、画面は「今は失敗する」を出せます)。

**段 (`grade`)。** 画面の目安で、合否のしきい値ではありません (ルーターは段を行の選び方に使いません)。しきい値は旧の画面の 4 段をそのまま持ち (`apps/backend-rs/router/src/benchmark/grades.rs` の 1 か所)、限界の値ちょうどは良い方の段です。

| 種類 | 何で段を付けるか | A | B | C | D |
| --- | --- | --- | --- | --- | --- |
| LLM | `tokens_per_second` (高いほど良い) | 100 以上 | 50 以上 | 30 以上 | 30 未満 |
| embedding | `latency_ms` (1 文) | 30 以下 | 70 以下 | 160 以下 | 160 超 |
| OCR | `latency_ms` (1 枚) | 4000 以下 | 7000 以下 | 10000 以下 | 10000 超 |
| 顔 | `latency_ms` (1 枚) | 300 以下 | 600 以下 | 900 以下 | 900 超 |
| CLIP | `latency_ms` (8 つの検索語) | 150 以下 | 400 以下 | 1000 以下 | 1000 超 |
| whisper | `real_time_ratio` (高いほど良い) | 2.19 以上 | 1.10 以上 | 0.365 以上 | 0.365 未満 |

whisper の値は、旧の画面の 15・30・90 秒 (サンプルは 32.879 秒) を比に直したもの (32.879 ÷ 15・30・90) です。読み上げ・音源の分離・画像の背景を消す・生成系 (画像・音楽・動画・3D) は、段を付けません (`grade` なし)。

### 6.4 `GET /admin/docs` (R3、実装済み)

管理画面の「文書」の画面に、AI-Router の API 文書と、各バックエンド種類が背後の API に求める仕様の文書を渡します (各節にコピーボタン)。文書は AI-Router のバイナリに埋め込んであるので (`include_str!`)、動いている版の文書がそのまま返り、配備先に `docs/` は要りません。管理トークンだけ (ほかは `403 admin_required`、トークンなしは `401`)。`Cache-Control: no-store` なので、画面は開いている間、答えを自分で持ちます。

```
GET /admin/docs
→ 200 {"pages": [{"id": "…", "title": "…", "group": "guide" | "router-api" | "backend-spec", "service"?: "<種類>", "markdown": "<Markdown 全文>", "links": {"<相対リンクの書かれた形>": "<page の id>"}}]}
```

| group | 中身 | 並び |
| --- | --- | --- |
| `guide` | [../connect-apps.md](../connect-apps.md)・[../setup.md](../setup.md)・[../backends/README.md](../backends/README.md) | この順。group の並びも guide が最初 |
| `router-api` | この `docs/api/` の 5 つ | README・quickstart-for-agents・reference・admin-api・glossary |
| `backend-spec` | `docs/backends/<種類>.md` (README 以外)。`service` にその種類 | [deploy/ai-services.json](../../deploy/ai-services.json) の `services` の順、そのあとに表の行でない `search` |

- `id` はファイル名の stem。同じ stem が 2 つある `README` だけは group を前置します (`router-api-README`・`guide-README`)。
- `title` は本文の最初の `# ` 見出し (コードのブロックの中の `# ` は読まない。見出しのバッククォートは外す)。
- `markdown` はファイルのままで、書き換えません。
- `links` は、画面が相対リンク (`../backends/openai.md#...`) を辿るための表です。ページ内の相対リンクのうち、**答えの中の別のページ**に着くものだけが、**そのページに書かれたとおりの形** (`#断片` なし) をキー、その `id` を値として入ります。画面は、リンクの先を `#` で切り、表を引き、あればそのページを開いて `#断片` の節 (GitHub の見出しの綴り) へ行きます。表に無い相対リンク (`../ai-router.md`・`../../deploy/ai-services.json`・`docs/AI/` の文書) は答えに無いファイルなので、文字として見せます。キーはそのページの中だけで意味を持ちます (相対リンクはそのページの場所から読むため)。`#` だけで始まるリンクはそのページの中です。
- 大きさ: 25 ページ・Markdown 合計 587,653 バイト・答えの JSON 610,131 バイト (約 596 KiB)。文書が増えれば増えます。

## 7. 管理の CLI

同じことをコンテナの中の CLI でもできます (サーバーを動かしたまま)。

```
ai_router [--config <file>] token create --name <名前> --policy <JSON のファイル>
ai_router [--config <file>] token set-policy <id|名前> --policy <JSON のファイル>
ai_router [--config <file>] token list
ai_router [--config <file>] token revoke <id|名前>
ai_router [--config <file>] token disable <id|名前>
ai_router [--config <file>] token enable <id|名前>
ai_router [--config <file>] endpoints import [--if-empty] <JSON のファイル>
ai_router [--config <file>] bundles set <JSON のファイル>
ai_router [--config <file>] disable group|row|bundle <名前>
ai_router [--config <file>] enable group|row|bundle <名前>
ai_router [--config <file>] disabled list
```

`token create` は、トークンを標準出力にだけ 1 回出します。詳細は [ai-router.md の「管理の CLI」](../ai-router.md#管理の-cli)。

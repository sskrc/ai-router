# haru-server: 全二重の音声対話 (Haru-4B)

- 種類 (kind): `dialogue` (音声対話)。分類: 音。**独自 API** (HTTP の `GET /health`・`POST /unload` と、**WebSocket の `GET /v1/dialogue`**。AI-Router の `/api/ai/*` の共通の約束は使わない)。
- サービス名・系統 (family): `haru-server`。行の URL の例: `http://<機械>:8999`。GPU: モデル (Haru-4B) は約 12 GB。`GET /health` の `vram_bytes` を AI-Router が大きさとして順番待ちに渡す。
- 動かす場所: **AI-Router とは別の機械** (GPU のある機械)。このリポジトリは入れも起こしもしない。バックエンドの実装は別の非公開リポジトリ `sskrc/haru-server` (上流 `higurashi-ai/Haru` の固定したコミット `7fe6b7665f8bf035998f401f8cb779fbe53f2751` の `Conversation`/`LocalBackend` の継ぎ目の上に建てる)。行の URL はループバックか私的アドレスだけで、`http://` だけ (WebSocket は `ws://` で張る。TLS は話さない)。
- 呼び手が使う道は AI-Router の **`GET /v1/dialogue`** (WebSocket)。RAG-System の側の文書は `voice-call-dialogue-2026-11-21.md` (向こうのリポジトリ)。

共通のつなぎ方・認証・タイムアウトは [README.md](README.md) にあります。この文書は、この種類に固有の部分と、バックエンドを自作・改造する人のための仕様です。

Haru-4B は**全二重**の speech-to-speech の基盤モデルです。利用者の声を 24 kHz の 3,200 サンプル (約 133 ミリ秒) の枠で受け、枠ごとにモデルの声の枠を 1 つ返します (入力駆動: サーバーの時計はありません。モデルは 1 枠先を話す)。**利用者の声は文字になりません** (文字になるのはモデルの発話だけ)。指示に従うアシスタントではなく、道具・RAG もありません。

## 実装依頼のプロンプト

次の文面を、そのまま AI エージェントに渡せます。この文面だけで実装を始められます。

```text
あなたは、AI-Router (GPU とモデルの基盤になるゲートウェイ) の背後に置く「全二重の音声対話サーバー」を実装する。
モデルは higurashi-ai/Haru-4B (Apache-2.0)、上流は https://github.com/higurashi-ai/Haru のコミット 7fe6b7665f8bf035998f401f8cb779fbe53f2751 に固定する。
上流の `haru` パッケージの `Conversation`/`LocalBackend` の継ぎ目の上に建てる (`DuplexSession(model, system_prompt, reference, config)`・`start() -> Frame`・
`step(user_audio: float32[3200] @24 kHz) -> Frame`・`Frame.audio` float32[3200]・`Frame.text`・`done`)。上流の `haru.server` (aiohttp・Opus・認証なし) は包まない。
モデルは 1 枠先: start() が枠 0、利用者の枠 k を step すると枠 k+1。言語は Python (aiohttp か FastAPI + websockets)。`--mock` で、モデルなしに無音か 220 Hz と枠の番号の文字を返す。
AI-Router が呼ぶのは次の道だけ。

## 認証
- 鍵は `--api-key-file` (1 行) か環境変数 HARU_SERVER_API_KEY で設定できる。設定したときは、POST /load・POST /unload・WebSocket で、リクエストヘッダ X-API-Key: <鍵> を定数時間で比較する。無い・違うは 401 {"error": {"code": "unauthorized", "message": "..."}}。WebSocket は upgrade の後に `{"type":"error","code":"unauthorized"}` を送って閉じる (AI-Router はそのまま呼び手へ中継する)。GET /health は認証しない (状態だけで、モデルを読まない)。
- 鍵が未設定なら認証なし。AI-Router は鍵があるときだけ X-API-Key を付ける。Authorization: Bearer は送ってこない。
- AI-Router はリダイレクト (3xx) を辿らない。既定の待ち受けは 127.0.0.1 (別の機械から使うときだけ、運用者が私的なアドレスを指定し、ファイアウォールで AI-Router の機械だけを通す)。

## 道
GET  /health    モデルを読まない。安い。AI-Router が 15 秒ごとに 2 秒の待ちで呼ぶ。200:
    {"ready": <モデルが載っている>, "busy": <会話中>, "sessions": n, "max_sessions": n, "vram_bytes": <整数|null>, "model": "higurashi-ai/Haru-4B",
     "voices": [名前...], "default_voice": <名前|null>}
    - AI-Router が読むのは ready・busy・vram_bytes (ready が true のときだけ。正の整数・1 PiB 以下)・voices・default_voice だけ。
    - voices は声の名前 (設定のディレクトリの参照音声のファイル名から。文字・数字・`_-. `・空白だけ。64 字まで。64 個まで)。default_voice は voices の 1 つか null。
POST /load      モデルを読み込む (任意。無くても /v1/dialogue が読む)。
POST /unload    会話中は 409 {"error": {"code": "busy", ...}} (AI-Router は諦めて、そのモデルを載せたままにする)。会話が無ければモデルを下ろして VRAM を返し、200。
GET  /v1/dialogue   WebSocket。次の「メッセージ」のとおり。AI-Router は X-API-Key をこの upgrade にも付ける。

## メッセージ (3 つの区間 ブラウザ ⇄ RAG-System ⇄ AI-Router ⇄ haru-server で同じ。AI-Router は作り替えず、そのまま中継する)
- 音声 = binary のメッセージ。1 メッセージ = ちょうど 1 枠: PCM16 little-endian・mono・24,000 Hz・3,200 サンプル = **6,400 バイト**。両方向とも。6,400 バイト以外が来たら error (invalid) を送って閉じる (作り直し・つなぎ直しをしない)。
  呼び手 → あなた: 利用者のマイクの枠 (実時間)。あなた → 呼び手: ready の直後に枠 0、その後は利用者の枠 1 つにつきモデルの枠 1 つ。
- 制御 = text のメッセージ (JSON、"type" 付き):
  start (呼び手 → あなた、最初のメッセージ):
    {"type":"start","card":{...},"voice":null,"guidance_scale":1.5,"speak_first":false}
    card は上流の render_card の欄: language (ja/en/zh/ko/es/fr/de/pt/ru)・persona・name・gender (female/male)・backchannel (low/mid/high)・other_name・relationship・situation (どれも任意、文字列、各 1,000 文字まで)。
    voice は設定にある声の名前 (null は既定の声)。guidance_scale は 1〜2 に丸める。10 秒以内に start が来なければ error (invalid) で閉じる。
  wait (あなた → 呼び手): {"type":"wait","stage":"loading","ahead":0}。モデルを読み込んでいる間 (0 回以上)。AI-Router は slot / queue の wait を自分で足す。
  ready (あなた → 呼び手): {"type":"ready","sample_rate":24000,"frame_samples":3200,"max_seconds":N}。この後に音声が流れる。N はあなたの上限 (--time-limit)。
  text (あなた → 呼び手): {"type":"text","text":"..."}。モデルの文字の差分 (その枠の音声の後に送る)。
  error (あなた → 呼び手): {"type":"error","code":"...","message":"..."} の後に閉じる。code: invalid・unauthorized・busy・model_down・no_voice (声が要るのに無い)・engine_failed・timeout。
  end (両方): {"type":"end","reason":"client"|"time_limit"|"idle"|"done"} の後に閉じる。呼び手が切るときは end (client) を送るか、ただ閉じる。
- 生存確認は WebSocket の ping/pong。
- 無音の上限: 利用者の枠が 15 秒来なければ end (idle) (AI-Router も自分で持つ)。長さの上限: --time-limit (AI-Router の行の max_session_seconds が先に来てよい)。
- 同時の会話は --max-sessions (既定 1)。超えたら error (busy) で閉じる。
- 受けた枠の待ち行列は上限つき (例 8 枠 ≒ 1 秒)。溢れたら古いものを捨てる (GPU が遅いときに遅れが積もらない)。
- 声: 設定のディレクトリの参照音声 (名前 → ファイル、3〜180 秒・1 人)。リポジトリに声を入れない。要るのに無ければ error (no_voice)。
- 片方が落ちたら、もう片方も閉じ、モデルの利用を必ず返す。

## 守ること
- AI-Router は応答を信じず、/health は 1 MiB まで読んで形を確かめる。メッセージは 64 KiB まで。
- 本体にサービスの場所 (URL・ファイルのパス) を入れない。重み・声・秘密をコミットしない。
- モデルを読むのは /load か最初の会話のとき。/health は読まない。アイドルの自動解放を用意する。
```

## 概要

AI-Router の `haru-server` の行は、次の 3 つの場面でバックエンドを使います。

1. **死活の巡回** (15 秒ごと、2 秒の待ち): `GET /health`。2xx で上がっている。`ready` が載っているか、`busy` が会話中か、`vram_bytes` がモデルの大きさ。
2. **声の一覧** (巡回のあと、15 秒ごと): `GET /health` の `voices`・`default_voice` を `GET /v1/engines` の `dialogue` に出す。
3. **対話** (`GET /v1/dialogue` の要求ごと): upgrade のあと、AI-Router が行の枠 (`max_parallel`) と GPU のグループのモデルの利用を取り、バックエンドの `GET /v1/dialogue` に WebSocket を張り (`X-API-Key`)、呼び手の `start` をそのまま送って、両方向のメッセージを中継します。

## エンドポイント

| メソッド・パス | 使い方 | いつ呼ばれるか | 鍵 |
| --- | --- | --- | --- |
| `GET /health` | 死活・状態・声の一覧。モデルを読まない | 15 秒ごとの巡回 | 設定したときだけ |
| `POST /unload` | モデルを下ろす。会話中は `409` | GPU のグループを他のモデルに渡すとき | 設定したときだけ |
| `GET /v1/dialogue` | WebSocket。1 会話 = 1 接続 | 呼び手の `GET /v1/dialogue` ごと | 設定したときだけ (upgrade の `X-API-Key`) |

`POST /load` は AI-Router は呼びません (最初の会話が読み込む)。

## 認証

[README.md](README.md#認証) のとおり、行の API キーがあれば **`X-API-Key`** で、行の URL にだけ送ります (WebSocket の upgrade にも)。鍵が空の行は認証のヘッダを何も付けません。リダイレクトは辿りません。行の URL は、ループバック・私的アドレス・私的な名前だけです (公開アドレスは設定の保存が `needs_private_address` で断ります)。`401` は、巡回では行が `down` になり、対話の upgrade では呼び手が `engine_failed` を受けます。

## 状態と下ろす

| 結果 | AI-Router の読み |
| --- | --- |
| `GET /health` が 2xx でない・接続できない・時間切れ | down |
| 2xx で JSON が読めない | down (「unexpected reply from haru-server」) |
| 2xx | up。`loaded` = `ready`、`busy` = `busy`、VRAM = `vram_bytes` (`ready` が `true` のときだけ) |

**GPU の順番待ち**: 対話の間、AI-Router は行のモデルの利用を持ち続けるので、会話中のモデルは他のモデルのために下ろされません。会話が無いときは、同じグループの他のモデルのために `POST /unload` で下ろされます (`409` なら下ろせず、そのまま)。

AI-Router は 10 秒ごとの VRAM の巡回でも `GET /health` を読み、`ready` が `true` なら Haru-4B を GPU の表に (使われていないモデルとして) 入れ、`false` なら表から外します。AI-Router が始まる前から載っていたモデルや、断られた `POST /unload` のあとも載ったままのモデルも、こうして次に同じグループの他のモデルが使われるときに下ろされます (2026-11-30、`unload-every-model-2026-11-30.md`)。管理画面の「状態」の GPU の「アンロード」(`POST /admin/endpoints/unload`) でも、手で下ろせます。

約 12 GB と大きいので、同じグループの他のモデルが使われるたびに下ろされ、次の対話で読み直されます。読み直しの待ちを避けたいときは、**この行のグループを haru-server だけ**にします (そのグループの GPU を他のモデルが使わないとき)。

## 呼び手の側 (`GET /v1/dialogue`)

AI-Router が呼び手に出す道は [../api/reference.md](../api/reference.md) の「`GET /v1/dialogue`」にあります。要点:

- **upgrade が先**。`Authorization: Bearer <token>` で WebSocket を開く (token を知らなければ upgrade の前に `401`)。任意の `?model=<行の id>`。
- 最初に呼び手が `start` を送る (10 秒以内)。その後 AI-Router が、トークンの方針 (`services` に `dialogue` が要る: 無ければ `error` `not_allowed`)・トークンの同時の数・行を調べ、行の枠と GPU のグループを待つ間 `{"type":"wait","stage":"slot"|"queue"|"loading","ahead":n}` を送る。待ちの上限 (`model_wait`) を過ぎると `error` `busy`。
- バックエンドの `ready` の後、両方向に枠を中継する。AI-Router は `ready` から **行の `max_session_seconds`** (既定 1,800 秒。`end` `time_limit`) と **呼び手の枠が 15 秒来ない** こと (`end` `idle`) を自分で見張る。`ready` が 5 分来なければ `error` `timeout`。
- バイナリは 6,400 バイトちょうど、テキストは `type` の分かる JSON。そうでなければ `error` `invalid` で閉じる。`ready` の前に呼び手が送った枠は捨てる。
- どちらかが閉じる・落ちると、もう片方も閉じ、行の枠とモデルの利用を返す。バックエンドが勝手に落ちたら `error` `engine_failed`、繋げなければ `model_down`。

## エラー

| 場面 | 呼び手が受けるもの |
| --- | --- |
| token を知らない | upgrade の前の `401` (`invalid_token`) |
| 方針に `dialogue` が無い | `error` `not_allowed` |
| 行が無い・止まっている・繋げない | `error` `model_down` |
| 枠か GPU の順番が来ない・トークンの同時の数 | `error` `busy` |
| `start` が来ない・形が違う・枠が 6,400 バイトでない・知らない `type` | `error` `invalid` |
| バックエンドが落ちた・断った | `error` `engine_failed` |
| バックエンドが `ready` を言わない | `error` `timeout` |
| バックエンドが自分で言う `error` | そのまま (`no_voice` など) |

## 上限とタイムアウト

| 何 | 値 |
| --- | --- |
| `start` を待つ | 10 秒 |
| バックエンドへ繋ぐ (接続と upgrade) | 10 秒 |
| `ready` を待つ | 5 分 |
| 呼び手の枠が来ない | 15 秒 (`ready` から) |
| 会話の長さ | 行の `max_session_seconds` (1〜14,400 秒。既定 1,800) |
| 1 メッセージ | 64 KiB まで (枠は 6,400 バイト) |
| `/health` の本体 | 1 MiB |
| 声 | 64 個まで・1 つ 64 字まで |

## 最小の模擬サーバーと curl での確かめ

最小の模擬サーバー (Python の `aiohttp`。モデルなし。枠をそのまま返し、文字に枠の番号を付ける):

```python
import json
from aiohttp import web, WSMsgType

async def health(request):
    return web.json_response({"ready": True, "busy": False, "sessions": 0, "max_sessions": 1, "vram_bytes": None,
                              "model": "mock", "voices": ["haru"], "default_voice": "haru"})

async def unload(request):
    return web.json_response({"ok": True})

async def dialogue(request):
    ws = web.WebSocketResponse(max_msg_size=64 * 1024)
    await ws.prepare(request)
    first = await ws.receive()
    if first.type != WSMsgType.TEXT or json.loads(first.data).get("type") != "start":
        await ws.send_json({"type": "error", "code": "invalid", "message": "start first"})
        return ws
    await ws.send_json({"type": "ready", "sample_rate": 24000, "frame_samples": 3200, "max_seconds": 600})
    await ws.send_bytes(bytes(6400))
    n = 0
    async for msg in ws:
        if msg.type == WSMsgType.BINARY:
            if len(msg.data) != 6400:
                await ws.send_json({"type": "error", "code": "invalid", "message": "6400 bytes"})
                break
            n += 1
            await ws.send_bytes(msg.data)
            await ws.send_json({"type": "text", "text": str(n)})
        elif msg.type == WSMsgType.TEXT and json.loads(msg.data).get("type") == "end":
            await ws.send_json({"type": "end", "reason": "done"})
            break
    return ws

app = web.Application()
app.add_routes([web.get("/health", health), web.post("/unload", unload), web.get("/v1/dialogue", dialogue)])
web.run_app(app, host="127.0.0.1", port=8999)
```

確かめ (AI-Router を向ける前に。`websocat` があれば WebSocket も):

```bash
B=http://127.0.0.1:8999
curl -s $B/health                          # {"ready": true, ... "voices": ["haru"]}
curl -s -X POST $B/unload                  # 200
# websocat ws://127.0.0.1:8999/v1/dialogue  → {"type":"start"} を送ると ready と枠 0 (バイナリ) が返る
```

本物を作るときは、`start` の `card` から上流の `render_card` でシステムプロンプトを作り、`voice` の参照音声で `DuplexSession` を作って、受けた枠ごとに `step` を呼びます。

## 管理画面で足す

[README.md](README.md#管理画面で行を足す) のとおり、管理画面で行を足します。この種類の欄:

| 欄 | 値 |
| --- | --- |
| service | `haru-server` |
| URL | `http://<機械>:8999` (私的アドレス・ループバックだけ。`http://` のみ) |
| API キー | バックエンドの `--api-key-file` (または `HARU_SERVER_API_KEY`) と同じ値 (無ければ空) |
| GPU グループ | 既定は `gpu1`。約 12 GB なので、**この行のグループは haru-server だけ**にすることを勧めます |
| `max_parallel` | 同時の会話の数 (既定 1。バックエンドの `--max-sessions` と合わせる) |
| `max_session_seconds` | 1 会話の最長 (秒)。1〜14,400、既定 1,800 |
| `license_note` | 任意。モデルのライセンスの要約など (200 字まで) |

呼び手の側のトークンは、方針の `services` に `dialogue` が要ります (`app` の型のトークンには、セットアップが入れます)。

## 出どころ

実装は、`apps/backend-rs/core/src/ai_service_client/haru_server.rs` (道・`/health` の読み方・WebSocket の張り方)・`own_api.rs` (状態・下ろす)・`mock_haru_server.rs` (約束どおりの見本)・`apps/backend-rs/router/src/dialogue.rs` (呼び手の WebSocket・中継・時計)・`calls.rs` (`engage_row_staged`: 枠と GPU の順番待ち)・`engine_info.rs` (`dialogue` の答え)・`apps/backend-rs/router/client/src/dialogue.rs` (メッセージの型と呼び手の側のクライアント)・`apps/backend-rs/core/src/config.rs` と `ai_backends.rs` (行の欄・`max_session_seconds`・私的アドレスの検査)。方針と記録は `dialogue-haru-2026-11-21.md` (このリポジトリの `docs/AI`)、RAG-System の側は `voice-call-dialogue-2026-11-21.md`。バックエンドの実装は別のリポジトリ `sskrc/haru-server`。本物のモデル・GPU では見ていません (**未確認**)。

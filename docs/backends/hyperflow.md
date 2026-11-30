# hyperflow: HyperFlow H3 Flash (プロンプトと先頭の画像から動画)

- 種類 (kind): `video-gen` (映像と音声の動画)。分類: 動画と 3D。**独自 API** (HyperFlow H3 Flash の WebUI サーバーの API そのもの。AI-Router の `/api/ai/*` の共通の約束は使わない)。
- サービス名・系統 (family): `hyperflow`。行の URL の例: `http://<機械>:7861`。GPU: 大きさは言わない (ジョブの間だけ GPU を使う 1 つのモデルとして扱う)。
- 動かす場所: **AI-Router とは別の機械**。このリポジトリは入れも起こしもしない。行の URL はループバックか私的アドレスだけ。

共通のつなぎ方・認証・タイムアウトは [README.md](README.md) にあります。この文書は、この種類に固有の部分と、エンジンを自作・改造する人のための仕様です。

## 実装依頼のプロンプト

次の文面を、そのまま AI エージェントに渡せます。この文面だけで実装を始められます。

```text
あなたは、AI-Router (GPU とモデルの基盤になるゲートウェイ) の背後に置く「動画生成エンジン」(HyperFlow H3 Flash の WebUI サーバー互換の HTTP API) を実装する。
AI-Router はプロンプト (と任意の先頭の画像) を送ってジョブを作り、進み具合を聞き、できた WebM を取る。言語・フレームワークは自由。待ち受けは :7861 を既定にする。
AI-Router が呼ぶ道は次の 7 つと、任意の 1 つ (DELETE /api/jobs/<id>) です。

## 認証
- 全ての道で、リクエストヘッダ X-API-Key: <鍵> を確かめる (環境変数 H3UI_API_KEY など)。無い・違うは 401。Authorization: Bearer も受けてよいが、AI-Router は X-API-Key だけを送る。
- AI-Router は鍵があるときだけ付ける。リダイレクト (3xx) は辿らない。HTTPS でなくてよい。信頼できるネットワークの中で動かし、ファイアウォールで AI-Router の機械だけを通す。

## 道
GET  /api/status            死活。200 の JSON オブジェクト。モデルを載せない。AI-Router が 15 秒ごとに 2 秒の待ちで呼ぶ。
    {"status": "ok", "running": true, "queue": 2}
    - running は真偽値 (動いているジョブがあるとき true)、queue は待っているジョブの数 (整数)。軽くすること (nvidia-smi などは付けない。重い欄は ?detail=1 の後ろに置く)。
    - 本体は JSON のオブジェクトでなければならない (配列・文字列は壊れた応答として「落ちている」)。
    - running と queue のどちらかが「動いている」なら AI-Router は「仕事中」と見る。真偽値 true、0 より大きい数、空でない配列・オブジェクトが「動いている」。両方とも無ければ不明。
    - 他の欄 (gpu, ram など) は読まないので付けてよい。
POST /api/jobs             ジョブを作る。JSON。202 {"id": "<ジョブの id>"} を返す。
    {"prompt": "A red fox in snow", "mode": "t2v", "steps": 4, "frames": 56, "res": "864x480", "seed": 12345}
    画像から作るときは mode が "i2v" で、"first" に先頭の画像の base64 (通常は JPEG。画像を整える子が無い機械では PNG もそのまま来る。符号化の前で 8 MiB 以下) を付ける:
    {"prompt": "gentle motion", "mode": "i2v", "steps": 4, "frames": 56, "res": "864x480", "seed": 7, "first": "<base64>"}
    - AI-Router は prompt, mode, steps, frames, res, seed を必ず全部送る。first は画像があるときだけ。flf2v, ref, last は送らない。
    - prompt は 1〜2000 文字。mode は "t2v" か "i2v" (AI-Router が使うのはこの 2 つだけ)。steps は 4 か 6。frames は 56, 73, 90, 107, 124 (24 fps)。
      res は "640x352", "704x384", "864x480", "1056x576", "1344x768" のどれか。seed は 0〜2147483647 の整数。
    - 範囲外は 400 (黙って値を変えない)。
    - id は ASCII の英数字と _ と - だけの 1〜64 文字。他の文字を含む id・id の無い 202 は、AI-Router が壊れた応答として扱う。
    - キュー (最大 8 件) が満杯のとき、または今は受けられないときは、429 か 503 を返し、Retry-After (秒の整数) を付ける。AI-Router は 1〜60 秒 (無いか読めなければ 10 秒) 待って送り直し、全体で 30 分で諦める。
      429 / 503 は「ジョブを作っていない」ことを意味するので、ジョブを作ってから 429 / 503 を返してはいけない。
    - 同じ要求を見分ける鍵はないので、202 の応答が AI-Router に届かないときは、ジョブが残る。AI-Router は開始の前後に GET /api/jobs を読んで、新しい 1 件だけなら取り消す。GET /api/jobs を正しく返すこと。
GET  /api/jobs             直近のジョブの一覧 (20 件程度)。200。配列か {"jobs": [...]}。
    [{"id": "a1b2c3", "state": "running", "prompt": "A red fox in snow", "seed": 12345}]
    - 各要素に id (文字列) が必須。state (または status)・prompt (文字列)・seed (整数) があると、AI-Router は自分の開始と他の呼び手のジョブを見分けるのに使う。無くてもよい。
    - id が無い要素が 1 つでもあると、一覧全体が壊れた応答として扱われる。
GET  /api/jobs/<id>        ジョブの様子。200。知らない id は 404。
    {"id": "a1b2c3", "state": "running", "progress": 0.42, "error": null, "url": null}
    - id はリクエストの id と同じでなければならない (違うと失敗)。
    - state (別名 status) は次の 5 つだけ: "queued", "running", "done", "error", "cancelled"。他の語 (failed, succeeded など) は壊れた応答として扱われる。
    - progress は 0〜1 の小数 (JSON の小数。0.5 など。1.0 も可)。整数 (0, 1, 50) や百分率は割合として読まれず、無いものとして扱う。
    - error は state が "error" のとき、人が読む 1 行の理由 (パス・URL を入れない)。1000 字に切られる。
    - code は state が "error" のとき、失敗の種類: "out_of_memory" (VRAM か RAM が足りない)・"timeout"・"invalid_input"・"failed"。AI-Router は out_of_memory を呼び手の out_of_memory (呼び手が短く・小さくして頼み直す) に写し、他は engine_failed にする。code は ASCII の英数字と _ と - の 32 字まで。
    - url は state が "done" のときだけ、ちょうど "/out/<ジョブの id>.webm" の文字列にする。絶対 URL・別のホスト・別のスキーム・".."・クエリ・別のジョブのファイルは全て拒否される (SSRF の防ぎ)。
    - AI-Router は 1 秒ごとに聞く。
POST /api/jobs/<id>/cancel  取り消し。200 (走っていれば sd-cli などの処理を止める)。知らない id は 404 (止まったと見る)、もう終わっていれば 409 (終わったと見る)。
    - AI-Router は取り消したあと、ジョブが終わる (state が done / error / cancelled) か 404 になるまで最大 60 秒待ち、GPU を手放さない。**cancelled は、処理 (sd-cli など) のプロセスと VRAM が本当に無くなってから**にする。止まるまで state は "running" のまま (status の running も true) にする。待ち (queued) のジョブはすぐ cancelled でよい。
DELETE /api/jobs/<id>       任意。終わったジョブの記録と出力ファイルを消す。200。動いている・待っているジョブは 409、知らない id は 404。
    - AI-Router は動画を取ったあと (取れなかったときも) 呼ぶ。404・405・409・失敗は全て無視する (動画は作られたまま)。無ければ、out/<id>.webm は向こうに増え続けるので運用者が片づける。
GET  /out/<id>.webm        できた動画。200・Content-Type: video/webm・Content-Length 必須 (chunked は不可)。Range・リダイレクトは使わない (206・3xx は失敗)。
    - 本体は 1 バイト以上 512 MiB 以下、言った長さちょうど、先頭が EBML の WebM (DocType が webm か matroska)。映像の流れがあること (ffprobe が読める)。音声は付いていてよい (映像と音声を同時に作る)。
POST /api/offload          GPU のモデルを降ろす。JSON {"target": "gpu", "force": false}。AI-Router は ram や force:true を送らない。
    - 成功は 2xx。ジョブが動いているときは 409 (AI-Router は失敗とせず、そのまま続ける)。モデルがジョブごとに起動するプロセスの中にしかないなら、ジョブが無ければ何もせず 200。

## エラーの形
- 本体は {"error": {"code": "queue_full", "message": "..."}} (共通の誤りの形) にする。AI-Router は「HTTP <状態> <code>: <message>」の 1 行にしてログと理由に残す (1000 字まで)。この形でない本体 ({"error": "..."} など) は「HTTP <状態>: <本体>」として残す。
- サービスの場所 (URL・パス) を本体に入れない。
- AI-Router の側の読み分け: 開始の 4xx は「エンジンの断り」で取り消しもしない。5xx も同じ。429 / 503 だけ待って送り直す。キューが満杯のときは 400 でなく 429 と Retry-After を返す (400 だと AI-Router のジョブは待たずに失敗する)。

## 守ること
- AI-Router は応答を信じず、上限まで読んで形を確かめる (JSON は 1 MiB、動画は 512 MiB)。
- 1 ジョブが長くても、開始の待ち・キューの待ち・生成・取得を合わせて 30 分で AI-Router は諦めてジョブを取り消す。生成は 45 秒〜12 分程度を想定している。
- 出力の道 (/out/<id>.webm) は、他の呼び手のファイルと混ざらないよう、id ごとに別のファイルにする。
- 終わったジョブの動画は、AI-Router が DELETE /api/jobs/<id> で消させる (道があれば)。道が無い古い版では、向こうの運用者が片づける。
- 先頭の画像 (first) は、エンジンが出力の解像度に合わせて中央を切り出す (縦横比が違えば端が切れる)。AI-Router は長辺を res の長辺までに縮めて送るだけで、切らない。

## 確かめ方 (AI-Router を向ける前に curl で)
  KEY=あなたの鍵; B=http://127.0.0.1:7861; H="X-API-Key: $KEY"
  curl -s -H "$H" $B/api/status                                                      # {"running": ..., "queue": ...}
  ID=$(curl -s -H "$H" -d '{"prompt":"a fox","mode":"t2v","steps":4,"frames":56,"res":"864x480","seed":7}' $B/api/jobs | python3 -c 'import sys,json;print(json.load(sys.stdin)["id"])'); echo $ID   # 202 {"id": ...}
  curl -s -H "$H" $B/api/jobs/$ID                                                    # state が queued → running → done、progress は小数、done で url が /out/$ID.webm
  curl -s -H "$H" $B/out/$ID.webm -o out.webm -w '%{http_code} %{content_type} %{size_download}\n'   # 200 video/webm
  ffprobe -v error -show_entries stream=codec_type -of csv=p=0 out.webm              # video (と audio)
  curl -s -H "$H" $B/api/jobs                                                        # {"jobs": [{"id": ...}]}
  curl -s -H "$H" -X POST $B/api/jobs/$ID/cancel -w ' %{http_code}\n'               # 終わったジョブは 409
  curl -s -H "$H" -d '{"target":"gpu","force":false}' $B/api/offload                 # 2xx (走っていれば 409)
  curl -s -o /dev/null -w '%{http_code}\n' $B/api/status                             # 鍵なしは 401
全部通ったら、AI-Router の管理画面で service を hyperflow、URL を上の B、API キーを KEY にした行を足す。
```

## 概要

AI-Router の `hyperflow` の行は、次の 3 つの場面でエンジンを呼びます。

1. **死活の巡回** (15 秒ごと、2 秒の待ち): `GET /api/status`。
2. **動画を作る**: 呼び手の `POST /v1/jobs` (`kind: "video"`) を、AI-Router がジョブとして受け、エンジンのジョブ (`POST /api/jobs`) を作り、1 秒ごとに聞き、できた `/out/<id>.webm` を取ります。
3. **下ろす**: GPU のグループを他のモデルに渡すとき、`POST /api/offload`。

先頭の画像は、AI-Router が呼び手のファイルをそのまま送らず、画像を読む子のプログラム (`ai_router_image`) が向き・大きさ (長辺は `res` の長辺まで)・形式を整えた JPEG にして base64 で送ります (8 MiB まで)。子が無い機械では PNG・JPEG だけがそのまま通ります。**エンジンの画像の扱い (出力の解像度に合わせるか) は、本物では見ていません** (**未確認**)。

重みのライセンス (MiniMax H3 Community License: 地域の制限・AI 生成の明示・製品の UI への表示・ホストの条件など) は、AI-Router が判断しません。出力に AI 生成の印も付けません。運用者と呼び手の責任です。

## エンドポイント

| メソッド・パス | 使い方 | いつ呼ばれるか | 時間切れ |
| --- | --- | --- | --- |
| `GET /api/status` | 死活・仕事中か | 15 秒ごとの巡回 | 2 秒 |
| `GET /api/jobs` | 直近のジョブの一覧 | ジョブの開始の前と、開始の答えが届かなかったとき | 30 秒 |
| `POST /api/jobs` | ジョブを作る → `202 {"id"}` | 動画のジョブごと | 120 秒 |
| `GET /api/jobs/<id>` | 状態・進み具合・結果の道 | 1 秒ごと | 30 秒 |
| `POST /api/jobs/<id>/cancel` | 取り消し | 呼び手が取り消したとき・30 分の期限が来たとき・開始の答えが届かなかったとき | 30 秒 |
| `GET /out/<id>.webm` | できた動画 | ジョブが `done` になったあと | 600 秒 (本体の転送を含む) |
| `POST /api/offload` | GPU から降ろす | 順番待ちが下ろすとき | 120 秒 |

エンジンの `GET /api/files`・`/api/jobs` の削除・`/api/offload` の `ram` / `force` などは呼びません。

## 認証

[README.md](README.md#認証) のとおり、行の API キーがあれば **`X-API-Key`** で、行の URL にだけ送ります (この種類は `Authorization: Bearer` ではありません)。鍵が空の行は何も付けません。リダイレクトは辿りません。行の URL は、ループバック・私的アドレス・私的な名前だけです (公開アドレスは設定の保存が `needs_private_address` で断ります)。

- エンジンの鍵 (`H3UI_API_KEY`) と行の「API キー」を同じ値にします。HyperFlow の WebUI は `Authorization: Bearer`・`X-API-Key`・HTTP Basic のどれでも受けますが、AI-Router が送るのは `X-API-Key` だけです。
- 認証は鍵 1 つだけで、HTTPS ではありません。向こうの機械では、AI-Router の機械のアドレスからの接続だけを通します。
- 鍵が違うと `401` で、巡回は「HTTP 401: ...」で行を down にして、理由に出します。

## 状態と下ろす

**状態** (`GET /api/status`):

| 応答 | AI-Router の読み |
| --- | --- |
| 2xx でない・接続できない・時間切れ | down (理由は「HTTP 状態」か「HyperFlow did not answer」) |
| 2xx で JSON のオブジェクトでない・1 MiB 超 | down (「unexpected reply」) |
| 2xx で JSON のオブジェクト | up。`busy` = `running` (真偽値) と `queue` (数) のうち、ある欄のどちらかが「動いている」 (`true`・0 より大きい数・空でない配列・空でないオブジェクト)。両方とも無ければ不明。`loaded` は `busy` と同じ値 |

モデルは常駐しません (ジョブごとに `sd-cli` が起きる) ので、`loaded` は「ジョブが動いている間だけ」の意味で、大きさ (VRAM) は言いません。AI-Router の順番待ちは、**ジョブの間だけ使う 1 つのモデル**として 1 つずつ載せます。VRAM 約 16 GB・RAM 約 35 GB を使い切るので、**この行のグループは HyperFlow だけにする**ことを勧めます (強制はしません)。

**下ろす** (`POST /api/offload`): 本体は `{"target": "gpu", "force": false}` です (時間切れ 120 秒)。成功は 2xx、`409` (ジョブが動いている) も**失敗にしません** (そのまま続けます)。それ以外の状態は失敗です。`ram` (RAM のページキャッシュを捨てる) と `force: true` は送りません。

## 要求と応答

### ジョブを作る (`POST /api/jobs`)

テキストから (`mode: "t2v"`):

```json
{"prompt": "A red fox walks through a snowy forest at dawn", "mode": "t2v", "steps": 4, "frames": 56, "res": "864x480", "seed": 12345}
```

先頭の画像から (`mode: "i2v"`。`first` は base64 の JPEG):

```json
{"prompt": "gentle motion", "mode": "i2v", "steps": 4, "frames": 56, "res": "864x480", "seed": 7, "first": "/9j/4AAQSkZJRg..."}
```

| 欄 | 値 | 備考 |
| --- | --- | --- |
| `prompt` | 1〜2,000 字 (空白だけは不可) | いつも送る |
| `mode` | `t2v` (画像なし) か `i2v` (画像あり) | いつも送る。`flf2v`・`ref` は頼まれない |
| `steps` | 4 か 6 | いつも送る (既定 4) |
| `frames` | 56・73・90・107・124 | いつも送る (既定 56。24 fps。行の `max_duration` (秒) × 24 以下) |
| `res` | `640x352`・`704x384`・`864x480`・`1056x576`・`1344x768` | いつも送る (既定 `864x480`) |
| `seed` | 0〜2147483647 の整数 | いつも送る (呼び手が省けば AI-Router が乱数で決める。エンジンの「省略で 42」には頼らない) |
| `first` | base64 (標準の符号化)。画像は 8 MiB (符号化の前) まで | `i2v` のときだけ。JPEG (子が無い機械では PNG・JPEG がそのまま) |

応答: `202`・`{"id": "<id>"}`。

- `id` は `[A-Za-z0-9_-]` の 1〜64 字。他の文字を含む・無い・形が違うと、AI-Router は壊れた応答として扱います (開始の答えが届かなかったときの扱い、下の「ジョブの流れ」)。
- `429` か `503`: ジョブを作っていないことを意味します。`Retry-After` (秒の整数。1 秒未満は 1 秒、60 秒を超える値は 60 秒に丸める。無い・読めなければ 10 秒) だけ待って送り直します。期限は 30 分の 1 つです。
- 上の欄の値の範囲は、AI-Router が頼む前に検べ、範囲外は送りません。エンジンが値の一覧を答える道はないので、一覧は AI-Router が持ちます (`GET /v1/engines` の `video-gen` が同じ値を答えます)。

### 一覧 (`GET /api/jobs`)

```json
{"jobs": [
  {"id": "a1b2c3d4e5f6", "state": "running", "prompt": "A red fox in snow", "seed": 12345},
  {"id": "0f9e8d7c6b5a", "state": "done"}
]}
```

配列そのもの (`[{"id": ...}, ...]`) でも読みます。AI-Router は最大 64 件まで読みます。

- 各要素に `id` (文字列) が必須です。`id` が無い・文字列でない要素が 1 つでもあると、一覧全体が壊れた応答として扱われます。`[A-Za-z0-9_-]` の 1〜64 字でない `id` の要素は読み捨てます。
- `state` (別名 `status`)・`prompt` (文字列)・`seed` (0 以上の整数) は、あれば開始の答えが届かなかったジョブの見分けに使います。無くてもかまいません (無いときは、どの要求とも合うと見ます)。`state` が `queued` か `running` のものだけを「走っているジョブ」と数えます。
- 一覧の `state` の語は、ここでは閉じていません (読み捨てるだけ)。

### ジョブの様子 (`GET /api/jobs/<id>`)

```json
{"id": "a1b2c3d4e5f6", "state": "running", "progress": 0.42, "error": null, "url": null}
```

```json
{"id": "a1b2c3d4e5f6", "state": "done", "progress": 1.0, "error": null, "url": "/out/a1b2c3d4e5f6.webm"}
```

```json
{"id": "a1b2c3d4e5f6", "state": "error", "progress": 0.2, "error": "メモリ不足です", "code": "out_of_memory", "url": null}
```

| 欄 | 約束 |
| --- | --- |
| `id` | 必須。リクエストの `id` と同じ。違うと「別のジョブの答え」として失敗 |
| `state` (別名 `status`) | `queued`・`running`・`done`・`error`・`cancelled` の 5 つだけ。他の語・無い (空) は「約束の外の状態」として失敗 |
| `progress` | 0〜1 の **JSON の小数** (`0.42`・`1.0`)。整数 (`1`・`50`)・百分率・文字列・範囲外は割合と読まれず、進み具合なしになる |
| `error` | `state` が `error` のとき、理由 (1 行の文字列。`{"code", "message"}` の形で来ても `message` を読む)。制御文字を除いて 1,000 字まで。呼び手には出さず、ログに残る |
| `code` | `state` が `error` のとき、失敗の種類 (`out_of_memory`・`timeout`・`invalid_input`・`failed`。ASCII の英数字と `_`・`-` の 32 字まで)。`out_of_memory` は呼び手のジョブの `out_of_memory`、ほかは `engine_failed`。`error` の中の `code` も読む |
| `url` | `done` のとき、**ちょうど** `/out/<ジョブの id>.webm` |

`404`: エンジンがそのジョブを知らない (忘れた・無い)。聞いている最中の 404 は取りこぼしの 1 回として数えます (下の「ジョブの流れ」)。

### 取り消し (`POST /api/jobs/<id>/cancel`)

本体なし。`200` (走っていれば処理を止める)・`404` (知らない。止まったと見る)・`409` (もう終わっている。終わったと見る) のどれも成功として扱います。ほかの状態は失敗です (止められなかった)。

### 動画 (`GET /out/<id>.webm`)

`200`・`Content-Type: video/webm`・`Content-Length` つきで、WebM の本体。

- `200` 以外 (`206`・`3xx` を含む) は失敗です。`Content-Length` が無い・0・512 MiB 超も失敗です。言った長さより多く来る・少なく切れる・転送が 600 秒を超えるのも失敗で、書きかけは消します。
- 先頭が EBML の WebM のヘッダ (`DocType` が `webm` か `matroska`) で、さらに ffprobe (変換の子) が WebM か Matroska として読め、映像の流れがあるときだけ、AI-Router は出力として保存します。音声は付いていてかまいません。

### 状態 (`GET /api/status`)

```json
{"status": "ok", "running": true, "queue": 2, "current_job": "a1b2c3d4e5f6", "max_queue": 8}
```

AI-Router が読むのは `running` と `queue` だけです。毎回の巡回 (15 秒ごと) で呼ばれるので軽くします。

### 下ろす (`POST /api/offload`)

```json
{"target": "gpu", "force": false}
```

応答の本体は読みません (2xx か 409 なら成功)。

## ジョブの流れ

エンジンのジョブ API は 1 つのジョブで、次のように使われます (時間の合計は 30 分の 1 つの期限。呼び手のジョブの `stage` は `preparing` (画像あり)・`generating`・`receiving`)。

1. **開始**: 開始の前に `GET /api/jobs` を読んで (読めなくても進む)、`POST /api/jobs` を送る。`202 {"id"}` を受けたらそれがエンジンのジョブ。`429`・`503` は待って送り直す (ジョブを作っていない扱い)。
2. **進み具合**: 1 秒ごとに `GET /api/jobs/<id>` を聞く。`progress` は呼び手のジョブの進み具合に写す。`queued`・`running` は続ける。聞くのが失敗 (接続・時間切れ・形の違い・404 を含む) しても **5 回までは続け**、連続で 6 回目の失敗でジョブを取り消して終える。
3. **終わり**: `done` で終わり (`url` が約束どおりでなければ失敗)、`error` は `error` の理由で失敗、`cancelled` は「エンジンが取り消した」で失敗。
4. **結果**: `GET /out/<id>.webm` を 1 回で取る。`url` を信じて別の所へは行かない。取ったあと (取れなかったときも)、`DELETE /api/jobs/<id>` を 1 回送る (任意の道。どの答えも無視)。
5. **取り消し**: 呼び手が取り消すか、30 分の期限が来ると、`POST /api/jobs/<id>/cancel` を送り、ジョブが終わる (`done`・`error`・`cancelled`) か `404` になるまで 500 ミリ秒おきに聞く (最大 60 秒)。**その間、行の枠とモデルの使用を手放さず**、次のジョブはエンジンが止まってから始まる。取り消しがまだ `running` のままなら、取り消しをもう一度送る。出力の取得中に取り消されたときは、エンジンは何も走らせていないので、すぐ手放す (書きかけは消す)。
6. **開始の答えが届かないとき**: 接続は張れたが応答が途切れた・時間切れ・202 なのに `id` が無い/形が違うときは、二重に開始せず、もう一度 `GET /api/jobs` を読み、**前に無く今ある `queued`/`running` のジョブ**が 1 つだけならそれを取り消して止まるまで待ち、ジョブは `engine_failed` で終わる。2 つ以上・読めない・前を読めていない・取り消しの POST が失敗したときは、何も取り消さず、ログに「ジョブが残っているかもしれない」と書いて終わる。接続できない・リクエストを組み立てられない・`3xx`・`4xx`・`5xx` は、「作っていない」と見て調べず、取り消しもしない。完全には防げない (同じ瞬間の他の呼び手のジョブは区別できない)。

## エラー

AI-Router の読み方:

| 応答 | AI-Router の読み |
| --- | --- |
| `POST /api/jobs` が `429`・`503` | ジョブを作っていない。`Retry-After` だけ待って送り直す (期限の 30 分まで)。期限を過ぎたら失敗 |
| `POST /api/jobs` がそれ以外の 2xx でない (`400`・`401`・`500` など) | 失敗 (`engine_failed`)。作っていないと見るので取り消しもしない |
| `202` で `id` が無い・約束の外 | 開始の答えが届かなかった扱い (上の 6) |
| `GET /api/status`・`GET /api/jobs`・`GET /api/jobs/<id>` の 2xx でない | 失敗。ジョブの様子は 5 回まで続けて、6 回目で失敗 |
| `GET /api/jobs/<id>` の `state` が `error` で `code` が `out_of_memory` | `out_of_memory` (呼び手が短く・小さくして頼み直す) |
| `GET /api/jobs/<id>` の `state` が `error` (ほかの `code`・`code` なし) | `engine_failed`。`error` の理由はログ・理由に残る |
| `DELETE /api/jobs/<id>` (動画を取ったあと) | どの答えも無視 (`404`・`405`・`409`・失敗でも動画はできたまま) |
| `POST /api/jobs/<id>/cancel` が 404・409 | 成功 (止まった・終わった) |
| `POST /api/offload` が 409 | 成功 (動いているので降ろさなかった) |
| `GET /out/<id>.webm` が `200` でない・長さが言ったとおりでない・形が違う | `engine_failed` |

- 本体は共通の `{"error": {"code", "message"}}` にしてください。AI-Router は `HTTP <状態> <code>: <message>` として記録します (1,000 字まで)。この形でない本体は `HTTP <状態>: <本体の先頭 1,000 字>` として記録します。
- 呼び手が見る code はジョブの API のもの (`invalid_prompt`・`invalid_steps`・`invalid_frames`・`invalid_res`・`invalid_seed`・`invalid_params`・`unreadable_image`・`image_too_large`・`unsupported_image`・`engine_failed`・`model_down` など)で、エンジンの本体は呼び手に出ません。

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| 接続の待ち | 5 秒 |
| `GET /api/status` (巡回) | 2 秒 |
| `POST /api/jobs` | 120 秒 |
| 一覧・様子・取り消しの 1 回 | 30 秒 |
| `GET /out/<id>.webm` (転送を含む) | 600 秒 |
| `POST /api/offload` | 120 秒 |
| ジョブ 1 つの全体 (`429`・`503` の待ち・キュー・生成・動画の取得まで) | 30 分 |
| 取り消したジョブが止まるのを待つ | 60 秒 |
| 取りこぼしの許容 (様子を聞く) | 連続 5 回まで |
| `Retry-After` | 1〜60 秒 (無ければ 10 秒) |
| エンジンのキュー (想定) | 8 件 |
| `prompt` | 2,000 字 |
| 先頭の画像 | 8 MiB (符号化の前) |
| 動画 | 512 MiB |
| JSON (状態・一覧・様子) | 1 MiB |
| 一覧で読む件数 | 64 件まで |

## 最小の模擬サーバーと curl での確かめ

Python の標準ライブラリだけの骨です。ジョブは聞かれるたびに進み、3 回目で `done` になります。配る WebM は、映像の流れがある本物の WebM を `WEBM` で指します (このリポジトリの `apps/backend-rs/core/src/ai_service_client/mock_hyperflow.webm` は 64x48 の VP8 と Opus の小さい見本です)。`hf.py` として保存して動かします。

```python
import json, os, re, threading, uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

KEY = os.environ.get("H3UI_API_KEY")                  # 未設定なら認証なし
WEBM = os.environ.get("WEBM", "clip.webm")            # 配る WebM (映像の流れがあるもの)
jobs = {}                                             # id -> {"state","polls","prompt","seed"}
guard = threading.Lock()
STEPS, FRAMES = (4, 6), (56, 73, 90, 107, 124)
RES = ("640x352", "704x384", "864x480", "1056x576", "1344x768")

class H(BaseHTTPRequestHandler):
    def send(self, code, body, ctype="application/json", extra=None):
        data = body if isinstance(body, bytes) else json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        for k, v in (extra or {}).items():
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(data)

    def ok(self):
        if KEY and self.headers.get("X-API-Key") != KEY:
            self.send(401, {"error": "unauthorized"})
            return False
        return True

    def do_GET(self):
        if not self.ok():
            return
        with guard:
            if self.path == "/api/status":
                running = any(j["state"] == "running" for j in jobs.values())
                queued = sum(j["state"] == "queued" for j in jobs.values())
                return self.send(200, {"running": running, "queue": queued})
            if self.path == "/api/jobs":
                last = list(jobs.items())[-20:]
                return self.send(200, {"jobs": [{"id": i, "state": j["state"], "prompt": j["prompt"], "seed": j["seed"]} for i, j in last]})
            m = re.fullmatch(r"/api/jobs/([A-Za-z0-9_-]+)", self.path)
            if m:
                j = jobs.get(m[1])
                if not j:
                    return self.send(404, {"error": "no such job"})
                if j["state"] in ("queued", "running"):    # 見本: 聞かれるたびに進める
                    j["polls"] += 1
                    j["state"] = "running" if j["polls"] < 3 else "done"
                progress = min(j["polls"] / 3, 1.0)           # 小数 (整数は割合と読まれない)
                url = f"/out/{m[1]}.webm" if j["state"] == "done" else None
                return self.send(200, {"id": m[1], "state": j["state"], "progress": progress, "error": None, "url": url})
            m = re.fullmatch(r"/out/([A-Za-z0-9_-]+)\.webm", self.path)
            if m and m[1] in jobs and jobs[m[1]]["state"] == "done":
                return self.send(200, open(WEBM, "rb").read(), "video/webm")   # Content-Length 必須
        self.send(404, {"error": "not found"})

    def do_POST(self):
        if not self.ok():
            return
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        with guard:
            if self.path == "/api/jobs":
                try:
                    req = json.loads(body)
                    assert 0 < len(req["prompt"]) <= 2000
                    assert req.get("steps", 4) in STEPS and req.get("frames", 56) in FRAMES and req.get("res", "864x480") in RES
                    assert req.get("mode", "t2v") in ("t2v", "i2v") and (req.get("mode") != "i2v" or req.get("first"))
                except Exception:
                    return self.send(400, {"error": "invalid request"})
                if sum(j["state"] in ("queued", "running") for j in jobs.values()) >= 8:
                    return self.send(429, {"error": "queue full"}, extra={"Retry-After": "10"})
                jid = uuid.uuid4().hex[:12]
                jobs[jid] = {"state": "queued", "polls": 0, "prompt": req["prompt"], "seed": req.get("seed", 42)}
                return self.send(202, {"id": jid})
            m = re.fullmatch(r"/api/jobs/([A-Za-z0-9_-]+)/cancel", self.path)
            if m:
                j = jobs.get(m[1])
                if not j:
                    return self.send(404, {"error": "no such job"})
                if j["state"] in ("queued", "running"):
                    j["state"] = "cancelled"
                    return self.send(200, {"ok": True})
                return self.send(409, {"error": "already over"})
            if self.path == "/api/offload":
                req = json.loads(body or b"{}")
                if any(j["state"] == "running" for j in jobs.values()) and not req.get("force"):
                    return self.send(409, {"error": "a job runs"})
                return self.send(200, {"ok": True})
        self.send(404, {"error": "not found"})

ThreadingHTTPServer(("0.0.0.0", int(os.environ.get("PORT", "7861"))), H).serve_forever()
```

```sh
H3UI_API_KEY=k3 WEBM=clip.webm python3 hf.py &
B=http://127.0.0.1:7861; H='X-API-Key: k3'

curl -s -H "$H" $B/api/status                  # {"running": false, "queue": 0}
ID=$(curl -s -H "$H" -d '{"prompt":"a fox","mode":"t2v","steps":4,"frames":56,"res":"864x480","seed":7}' $B/api/jobs \
  | python3 -c 'import sys,json;print(json.load(sys.stdin)["id"])'); echo $ID          # 202 で id
for i in 1 2 3; do curl -s -H "$H" $B/api/jobs/$ID; echo; done
# {"id": "...", "state": "running", "progress": 0.33..., "error": null, "url": null}
# {"id": "...", "state": "running", "progress": 0.66..., ...}
# {"id": "...", "state": "done", "progress": 1.0, "error": null, "url": "/out/<id>.webm"}
curl -s -H "$H" $B/out/$ID.webm -o out.webm -w '%{http_code} %{content_type} %{size_download}\n'   # 200 video/webm <バイト数>
curl -s -H "$H" $B/api/jobs                    # {"jobs": [{"id": ..., "state": "done", "prompt": "a fox", "seed": 7}]}
curl -s -H "$H" -X POST $B/api/jobs/$ID/cancel -w ' %{http_code}\n'   # 終わったジョブは 409
curl -s -H "$H" -d '{"target":"gpu","force":false}' $B/api/offload   # {"ok": true}
curl -s -o /dev/null -w '%{http_code}\n' $B/api/status               # 401
```

これは上の骨で実際に確かめた手順です。本物のエンジンは、`POST /api/jobs` でキューに積み、ジョブごとに生成のプロセス (`sd-cli`) を起こし、取り消しでそのプロセスを止め、`/out/<id>.webm` に映像と音声の WebM を書きます。

## 管理画面で足す

[README.md](README.md#管理画面で行を足す) のとおり、管理画面で行を足します。この種類の欄:

| 欄 | 値 |
| --- | --- |
| service | `hyperflow` |
| URL | `http://<機械>:7861` (私的アドレス・ループバックだけ) |
| API キー | エンジンの `H3UI_API_KEY` と同じ値 |
| GPU グループ | 既定は `gpu1`。VRAM・RAM を使い切るので、**この行のグループは HyperFlow だけ**にすることを勧めます |
| `max_duration` | 最も長い動画 (秒)。5〜600、既定 6。`frames` は「`max_duration` × 24」以下に切られる (6 秒なら全部、5 秒なら 124 フレームは頼めない) |
| `license_note` | 任意。重みのライセンスの要約や、表示の義務など (200 字まで)。`GET /v1/engines` には出ない |

モデルの欄・同時に取る数の欄はありません (1 つずつ)。呼び手が使う道は `POST /v1/jobs` の `kind: "video"` です ([../ai-router.md](../ai-router.md#別の機械のエンジン-tts-wrappertriposrtrellis2hyperflow))。`input.file_id` の画像は任意で、あれば `i2v`、なければ `t2v` です。

## 出どころ

実装は、`apps/backend-rs/core/src/ai_service_client/hyperflow.rs` (道・読み方・開始の答えが届かないときの扱い・出力の検査)・`own_api.rs` (状態・下ろす)・`mock_hyperflow.rs` (約束どおりの見本)・`apps/backend-rs/router/src/video_job.rs` (ジョブ・画像の整え・ffprobe)・`liveness.rs` (巡回)・`apps/backend-rs/core/src/config.rs` と `ai_backends.rs` (行の欄・`max_duration`・私的アドレスの検査)。仕様の文書は [../ai-service-protocols.md](../ai-service-protocols.md) の「`hyperflow`」、エンジンの API の写しは `docs/NewBackends/HyperFlow.md`。欄の名前は、エンジンの README (`sskrc/HyperFlow-H3-Flash-V100` の「AI-Router から呼ぶときの API」、Pull Request 1) の形で読んでいます。本物の sd-cli・GPU では見ていません (**未確認**)。

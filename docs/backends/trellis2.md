# trellis2: TRELLIS.2 (画像から PBR テクスチャ付きの 3D メッシュ)

- 種類 (kind): `mesh-gen` (3D のメッシュ)。分類: 動画と 3D。**独自 API** (TRELLIS.2 のサーバーの非同期の `/api/*`。AI-Router の `/api/ai/*` の共通の約束は使わない)。
- サービス名・系統 (family): `trellis2`。行の URL の例: `http://<機械>:8000`。GPU: パイプラインごとに、エンジンの言う最大の大きさを、ジョブの間だけ取る。
- 動かす場所: **AI-Router とは別の機械**。このリポジトリは入れも起こしもしない。行の URL はループバックか私的アドレスだけ。

共通のつなぎ方・認証・タイムアウトは [README.md](README.md) にあります。この文書は、この種類に固有の部分と、エンジンを自作・改造する人のための仕様です。エンジン側の元の仕様は sskrc/ai-router#22、AI-Router 側の決めは `trellis2-mesh-2026-11-30.md` です。

同じエンジンが同じポートで TripoSR 互換の道 (`/status`・`/generate`・`/unload`) も出していれば、`triposr` の行からも使えます ([triposr.md](triposr.md))。`trellis2` の行は、この文書の `/api/*` だけを話します。

## 実装依頼のプロンプト

次の文面を、そのまま AI エージェントに渡せます。

```text
あなたは、AI-Router (GPU とモデルの基盤になるゲートウェイ) の背後に置く「画像から 3D メッシュを作るエンジン」(TRELLIS.2 の非同期 HTTP API) を実装する。
AI-Router は画像 (PNG、透明を保つ) を送ってジョブを作り、進み具合を聞き、できた glb / obj を取る。言語・フレームワークは自由。

## 認証
- 全ての道で、リクエストヘッダ X-API-Key: <鍵> を確かめる。無い・違うは 401。AI-Router は鍵があるときだけ付ける。リダイレクト (3xx) は辿らない。

## 道
GET  /api/status          死活。200 の JSON オブジェクト。軽くする (CUDA に問い合わせない)。AI-Router が 15 秒ごとに 2 秒の待ちで呼ぶ。
    {"status": "ok", "running": false, "queue": 0, "model_in_memory": true, "model_on_gpu": false, "vram_reserved_mb": 0}
    - running (真偽値)・queue (整数) のどちらかが「動いている」なら仕事中。model_on_gpu は、モデルが GPU にあるか (段ごとに載せ降ろしするなら、ジョブが無いときは false)。
GET  /api/info            受ける欄と、パイプラインごとの実測。200。
    {"pipelines": {"512": {"measured_seconds": 57, "measured_peak_vram_mb": 4800}, "1024_cascade": {"measured_seconds": 272, "measured_peak_vram_mb": 14500}}, ...}
    - pipelines はオブジェクト (名前 → 中身)。AI-Router は {"name": ...} の配列も受ける。名前は英数字と _ - の 32 字まで。measured_seconds など、ほかの欄は読まない。
    - measured_peak_vram_mb は、そのパイプラインの 1 ジョブの GPU メモリの最大 (MB)。AI-Router はこれをジョブの間に取る大きさにする。無ければ大きさ不明として 1 つずつ載せる。
POST /api/jobs            ジョブを作る。JSON。新しいジョブは 202、同じ id のジョブがもうあれば作らずに 200 でそのジョブを返す。
    {"id": "job_0123abcd...", "image": "<PNG の base64>", "format": "glb", "pipeline": "512", "seed": 7,
     "ss_steps": 12, "shape_steps": 12, "tex_steps": 12, "ss_guidance": 7.5, "shape_guidance": 7.5, "tex_guidance": 1.0,
     "decimation_target": 500000, "texture_size": 2048, "texture_format": "webp", "remesh": true, "remove_background": true, "foreground_ratio": 1.0}
    → {"id": "job_0123abcd...", "state": "queued", "seed": 7, "created": true}
    - (AI-Router が読むのは答えの id だけ。同じ id のときの状態は 200・202 のどちらでもよい)
    - AI-Router は上の欄を全部送る。id は AI-Router のジョブの id (英数字と _ - の 1〜64 字)。答えの id はこの id と同じにする。
    - 答えが届かなかったとき、AI-Router は同じ id で送り直す (二重に作らないこと)。
    - 範囲外は 400 {"error": {"code": "invalid_params", ...}}。待ち行列 (8 件) が満杯なら 429 queue_full と Retry-After (秒)。429 はジョブを作っていないことを意味する。
GET  /api/jobs/<id>       ジョブの様子。200。知らない id は 404。
    {"id": "...", "state": "running", "stage": "shape", "progress": 0.42, "error": null, "code": null, "url": null}
    - state は "queued" "running" "done" "error" "cancelled" の 5 つだけ。stage は英数字と _ - の 32 字まで (queued, waiting_gpu, loading, preprocess, sparse_structure, shape, texture, decode, bake, export, done)。
    - progress は 0〜1 の小数。error は state が error のときの 1 行、code は out_of_memory・invalid_input・failed。
    - url は state が done のときだけ、ちょうど "/out/<id>.<glb|obj>"。それ以外 (絶対 URL・別のジョブ・..) は拒否される。
POST /api/jobs/<id>/cancel  取り消し。待ちはすぐ cancelled。動いていれば止まるまで running のまま (GPU を離してから cancelled)。終わったものは 409、知らない id は 404。
DELETE /api/jobs/<id>     終わったジョブと出力を消す。動いている・待っているものは 409。
GET  /out/<id>.<glb|obj>  出力。200・Content-Length 必須。glb は model/gltf-binary、obj は text/plain; charset=utf-8。
POST /api/offload         {"target": "gpu"}。GPU のモデルを降ろす。ジョブが動いていれば 409 (AI-Router は失敗にしない)。

## エラーの形
- {"error": {"code": "...", "message": "..."}}。サービスの場所 (URL・パス) を本体に入れない。
```

## 概要

AI-Router の `trellis2` の行は、次の場面でエンジンを呼びます。

1. **死活の巡回** (15 秒ごと、2 秒の待ち): `GET /api/status`。あわせて、`GET /v1/engines` のために `GET /api/info` (5 秒の待ち)。
2. **メッシュを作る**: 呼び手の `POST /v1/jobs` (`kind: "mesh"`) を AI-Router がジョブとして受け、受けるときに `GET /api/info` でパイプラインを確かめ、エンジンのジョブ (`POST /api/jobs`) を作り、1 秒ごとに聞き、できた `/out/<id>.<format>` を取って、`DELETE /api/jobs/<id>` で消させます。
3. **下ろす**: GPU のグループを他のモデルに渡すとき、`POST /api/offload`。

画像は、呼び手のファイルをそのまま送らず、画像を読む子のプログラム (`ai_router_image`) が向き・大きさ (長辺 2,048 まで) を整えた **PNG** にして base64 で送ります (56 MiB まで)。**透明はいつも保ちます** (`remove_background` が `false` でも灰色に合成しません)。TRELLIS.2 は透明を物体の形として使うためです (TripoSR の行は、背景を除かないときに灰色に合成します)。どこも不透明な alpha (スクリーンショットなどに多い) は付けずに RGB で送ります。中身の無い alpha を「切り抜き済み」と読まれて、`remove_background: true` の背景除去が飛ばされないためです。

## エンドポイント

| メソッド・パス | 使い方 | いつ呼ばれるか | 時間切れ |
| --- | --- | --- | --- |
| `GET /api/status` | 死活・仕事中か・GPU にあるか | 15 秒ごとの巡回、ジョブのあと | 2 秒 (巡回)・30 秒 |
| `GET /api/info` | パイプラインとその実測 | 巡回、ジョブを受けるとき | 5 秒 (巡回)・30 秒 |
| `POST /api/jobs` | ジョブを作る | メッシュのジョブごと (答えが失われたら同じ id で 3 回まで) | 300 秒 |
| `GET /api/jobs/<id>` | 状態・段・進み具合・結果の道 | 1 秒ごと | 30 秒 |
| `POST /api/jobs/<id>/cancel` | 取り消し | 呼び手が取り消した・30 分の期限・エンジンの答えが続けて 5 回失われた | 30 秒 |
| `GET /out/<id>.<glb\|obj>` | できたメッシュ | ジョブが `done` になったあと | 600 秒 |
| `DELETE /api/jobs/<id>` | ジョブと出力を消させる | メッシュを取ったあと (取れなかったときも) | 30 秒 |
| `POST /api/offload` | GPU から降ろす | 順番待ちが下ろすとき | 120 秒 |

`GET /api/jobs` (一覧) は呼びません。ジョブの id は AI-Router が決めるので、一覧と見比べる要がないためです。

## 認証

[README.md](README.md#認証) のとおり、行の API キーがあれば **`X-API-Key`** で、行の URL にだけ送ります。鍵が空の行は何も付けません。リダイレクトは辿りません。行の URL は、ループバック・私的アドレス・私的な名前だけです (公開アドレスは設定の保存が `needs_private_address` で断ります)。

## 状態と下ろす

**状態** (`GET /api/status`):

| 応答 | AI-Router の読み |
| --- | --- |
| 2xx でない・接続できない・時間切れ | down (理由は「HTTP 状態」か「TRELLIS.2 did not answer」) |
| 2xx で JSON のオブジェクトでない | down (「unexpected reply」) |
| 2xx で JSON のオブジェクト | up。`busy` = `running` (真偽値) と `queue` (数) のどちらかが動いている。`loaded` = `model_on_gpu`。`vram_reserved_mb` は読まない (そのときの 1 段の大きさで、ジョブの最大ではないため) |

**下ろす** (`POST /api/offload`): 本体は `{"target": "gpu"}`。成功は 2xx、`409` (ジョブが動いている) も**失敗にしません**。`ram` は送りません。

## GPU の順番待ち (パイプラインごとの大きさ)

TRELLIS.2 は段ごとにモデルを載せ降ろしするので、待機中はほぼ 0、ジョブ中の最大はパイプラインで大きく違います (V100 の実測で `512` は約 4.8 GB、`1024_cascade` は約 14.5 GB)。AI-Router は、ジョブごとに**パイプラインを名前にしたモデル** (GPU グループ・`trellis2`・`"512"` の組) の順番を取り、その大きさを `/api/info` の `measured_peak_vram_mb` にします。

**これが効くのは、GPU グループのメモリの総量が分かっているときだけ**です。別の機械のグループは `nvidia-smi` で読めないので、設定ファイルに `[groups.<グループ>] vram_mb = 16384` を書いてください。書かなければ、そのグループのモデルは 1 つずつ載り、`512` のジョブでも GPU を独り占めします (前と同じ)。総量があれば、`512` のジョブの間は、大きさの分かっている他のモデルが並んで載れます (`1024_cascade` の間は載れません)。大きさを言わないエンジン (同じグループの `hyperflow` など) は、どちらのパイプラインとも並ばず、1 つずつです。

ジョブのあと、エンジンが `model_on_gpu: false` と言えば、そのモデルを順番待ちの表から外します (大きさは覚えておく)。巡回でも同じです。他の呼び手のジョブが動いていて `true` のままなら、表に残り、場所が要るときに `POST /api/offload` で降ろさせます。

`/api/info` が答えないエンジンでは、パイプラインは文書の 2 つ (`512`・`1024_cascade`) として受け、大きさは不明 (前に見た大きさがあればそれ、無ければ 1 つずつ載せる) です。

## 要求と応答

### 呼び手の params

| 欄 | 範囲 | 既定 |
| --- | --- | --- |
| `format` | `glb`・`obj` | `glb` |
| `pipeline` | エンジンの `/api/info` が挙げるもの (文書では `512`・`1024_cascade`) | `512` |
| `seed` | 0〜2147483647 | AI-Router が乱数で決める |
| `ss_steps`・`shape_steps`・`tex_steps` | 1〜50 | 12 |
| `ss_guidance`・`shape_guidance`・`tex_guidance` | 0〜20 | 7.5・7.5・1.0 |
| `decimation_target` | 10,000〜2,000,000 | 500,000 |
| `texture_size` | 512・1024・2048・4096 | 2048 |
| `texture_format` | `webp`・`png` | `webp` |
| `remesh` | 真偽値 | `true` |
| `remove_background` | 真偽値。エンジンへそのまま送る。`true`: 画像に透明が無ければエンジンが BiRefNet で背景を除く (透明があれば、それを物体の形として使う)。`false`: 除かない (透明の無い画像は四角全体が物体になる) | `true` |
| `foreground_ratio` | 0.5〜1.0 | 1.0 |

範囲の外・知らない欄 (TripoSR の `mc_resolution` も) は、ジョブが待つ前に `400 invalid_params` です。真偽値の欄 (`remesh`・`remove_background`) は JSON の `true`・`false` だけで、`"false"` のような文字列も `400 invalid_params` です。

**行の選び方**: `engine` (`triposr`・`trellis2`) か `model` (行の id) を書けば、その行です。どちらも書かなければ、`params` の欄で系統を決めます。`mc_resolution` があれば `triposr`、上の表の TRELLIS.2 だけの欄 (`pipeline`・`seed`・`*_steps`・`*_guidance`・`decimation_target`・`texture_size`・`texture_format`・`remesh`) があれば `trellis2`、共通の欄 (`format`・`remove_background`・`foreground_ratio`) だけなら、どちらの行でも。前から `mc_resolution` を送っている呼び手は、`trellis2` の行が表に増えても TripoSR のままです。

**`remove_background` だけでは TRELLIS.2 に決まりません**: 共通の欄なので、`{"remove_background": false}` だけのジョブは、`triposr` の行が表にあればそちらへ行くことがあり、そのときは透明が灰色に合成されます (TripoSR の扱い)。TRELLIS.2 の扱い (透明を保つ) が要る呼び手は、`engine: "trellis2"` を書いてください。同じ TRELLIS.2 のエンジンを `triposr` の行 (互換の道) でも登録しているときも同じです。

### 呼び手の例

```sh
curl -sS -N "$AI_ROUTER_URL/v1/jobs" -H "Authorization: Bearer $AI_ROUTER_TOKEN" \
  -F 'spec={"kind": "mesh", "engine": "trellis2", "params": {"pipeline": "512", "seed": 7, "format": "glb", "remove_background": true, "texture_size": 2048}};type=application/json' \
  -F "input=@chair.png"
# → 200 multipart/mixed; boundary=…   (ジョブが終わるまで流れ続ける)
```

応答は他のジョブと同じ `multipart/mixed` の流れです。`{"type":"progress","state":"running","stage":…,"progress":…}` の `stage` と `progress` はエンジンの段と進み具合そのもの (`loading`・`sparse_structure`・`shape`・`texture`・`decode`・`bake` など)、成果物の part は `mesh.glb` (`model/gltf-binary`) か `mesh.obj` (`model/obj`) が 1 つ、最後が `{"type":"done"}` か `{"type":"failed","error":{"code",…}}` です。流れの形と取り消し (接続を切る) は [../api/reference.md の「ジョブ」](../api/reference.md#315-ジョブ-v1jobs) にあります。トークンの方針の `services` に `mesh-gen` と、`jobs` が要ります。エンジンが受ける範囲 (パイプラインの名前など) は `GET /v1/engines` の `mesh-gen.trellis2` で見られます。

### ジョブの流れ

1. 画像を子の PNG にする (`uploading`)。
2. `POST /api/jobs` (id は AI-Router のジョブの id)。`429`・`503` は `Retry-After` (1〜60 秒、無ければ 30 秒) を待って送り直す。答えが届かなければ同じ id で送り直す (3 回まで)。
3. 1 秒ごとに `GET /api/jobs/<id>`。エンジンの `stage` と `progress` を、呼び手のジョブの `progress` の出来事にそのまま写す。
4. `done` なら `/out/<id>.<format>` を取り、形を確かめ (glb は glTF 2 の形、obj は obj の行だけ)、`DELETE /api/jobs/<id>`。出力は `mesh.glb` (`model/gltf-binary`) か `mesh.obj` (`model/obj`)。

**取り消し**: 呼び手が切った・30 分の期限・エンジンの答えが続けて失われたときは、`POST /api/jobs/<id>/cancel` を送り、ジョブが終わる (`done`・`error`・`cancelled`) か 404 になるまで**最大 10 分**待ちます。その間、GPU の順番を離しません。サンプリング中なら約 3 秒で止まります。デコードと焼き込みは止まらず、`1024_cascade` の decode 中の取り消しは 23.8 秒かかりました (エンジン側の実測)。10 分で止まらなければ、ログに残して順番を離します。

**しばらく使わなかったあとの最初のジョブ**: エンジンは待機中にモデルを読まず (VRAM 0・RAM 約 0.1 GB)、10 分使われなければ推論の子プロセスごと終わって RAM と VRAM を返します。そのあとの最初のジョブは、モデルをディスクから RAM に読む (V100 の機械で 146〜184 秒) のを待ちます。呼び手には、エンジンの段 `loading` として見えます。30 分の期限の中に入ります。ベンチマークは、そのとき (`/api/status` の `model_in_memory` が `false`) の時間に「(モデルの読み込みを含む)」と付けます。

**巡回**: 推論はエンジンの子プロセスで動くので、ジョブ中も `GET /api/status` はすぐ答えます (エンジン側の実測で最大 0.06 秒)。TripoSR の行のように、AI-Router が自分の要求を開けている間だけ `up` と見なす扱い (`Liveness::hold`) はしません。前の版のエンジン (推論が HTTP と同じプロセスで、最大 10 秒止まった) では、ジョブ中に巡回が down と見ることがあります。

## エラー

| エンジンの様子 | 呼び手のジョブの `code` |
| --- | --- |
| ジョブの `code` が `out_of_memory` | `out_of_memory` (`512` で、または別の `seed` で頼み直す。`1024_cascade` の焼き込みのメモリ不足は seed によって再現する) |
| ジョブの `code` が `invalid_input` | `unreadable_image` |
| ほかの失敗・開始の `4xx`・`5xx`・出力の形の誤り・30 分の期限 | `engine_failed` (エンジンの言葉はログにだけ) |
| 呼び手が切った | (取り消し。何も残さない) |

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| 1 ジョブの全体 (開始の待ち・エンジンの待ち行列・生成・取得) | 30 分 |
| 送る画像 | PNG、長辺 2,048、56 MiB まで (base64 の前) |
| 取るメッシュ | 256 MiB と `[files] max_file_mb` の小さい方 |
| 止めたジョブを待つ | 10 分 |
| JSON の応答 | 1 MiB まで |

## 管理画面で足す

種類 `trellis2` を選び、URL (`http://<機械>:<ポート>`)、GPU グループ、API キー (エンジンの鍵) を入れます。1 度に 1 ジョブ (エンジンの待ち行列ではなく、AI-Router が GPU の順番を渡す)。ベンチマークは `512`・`glb` の 1 ジョブで測ります (重い生成系なので、既定の走りには入りません)。

## 出どころ

- エンジンの仕様: sskrc/ai-router#22 (V100 16GB での実装と実測)。
- AI-Router 側: `apps/backend-rs/core/src/ai_service_client/trellis2.rs` (クライアント)、`apps/backend-rs/router/src/mesh_job.rs` (ジョブ)、試験用の偽のエンジン `mock_trellis2.rs`。
- **本物のエンジンには、まだ当てていません。** Issue に書かれていない形 (`/api/info` の本体の全体、同じ id のときの答え) は、AI-Router がどちらでも受けるように読んでいます。

# TRELLIS.2 (画像から 3D) を新しい系統 `trellis2` として足す (2026-11-30)

sskrc/ai-router#22。エンジン側の仕様は Issue の本文 (TRELLIS.2 API、`/api/*`)。それを [docs/backends/trellis2.md](../../../backends/trellis2.md) に写す。

## Issue の 6 つの問いへの答え

| 問い | 決め | 理由 |
| --- | --- | --- |
| 1. 新しい系統か、`triposr` の行のまま `/api/info` で切り替えるか | **新しい系統 `trellis2`** (種類 `mesh-gen`)。`POST /v1/jobs` の `kind: "mesh"` は、行の系統で `triposr` の道と `trellis2` の道を分ける。`engine` (`triposr`・`trellis2`) を曲 (`music-gen`・`yue2-turbo`) と同じく受ける | 話す API も欄も違う。行の中で黙って道が変わると、運用者が表を見ても何が動くか分からない。曲で 1 つの種類に 2 つの系統を持つ形が既にある |
| 2. `params` を広げるか | **広げる**。`trellis2` の行には `pipeline`・`seed`・`ss_steps`/`shape_steps`/`tex_steps`・`ss_guidance`/`shape_guidance`/`tex_guidance`・`decimation_target`・`texture_size`・`texture_format`・`remesh`・`remove_background`・`foreground_ratio`・`format`。範囲は文書の値をルーターが持ち、`pipeline` だけはエンジンの `/api/info` が挙げるものに限る (起動オプションで `1024`・`1536_cascade` が増える)。`/api/info` が読めなければ文書の 2 つ (`512`・`1024_cascade`) | 範囲の検査はジョブが待つ前に `400` で返したい。パイプラインはエンジンごとに違う |
| 3. 時間切れ | **全体で 30 分** (HyperFlow と同じ)。`stage`・`progress` を呼び手のジョブの `progress` に写す | 1024 は 1 ジョブ 5 分近く、待ち行列 8 件 |
| 4. GPU メモリをパイプラインごとに | **する**。GPU グループの順番を取るキーのモデルの欄をパイプラインにし (`(グループ, trellis2, "512")`)、大きさは `/api/info` の `pipelines.<名前>.measured_peak_vram_mb` をエンジンの言う大きさとして覚える。ジョブのあと `/api/status` が `model_on_gpu: false` なら、そのキーを表から外す (段ごとに載せ降ろしするエンジンは、待機中ほぼ 0)。**グループのメモリの総量 (`[groups.<g>] vram_mb`) が分かっているときだけ効く**。dev の設定には V100 のグループが無い | 512 のジョブで 16 GB 全部を取らずに済む |
| 5. 画像の渡し方 | **透明を保った PNG をそのまま**送る。`trellis2` の行では、`remove_background` に関わらず灰に合成しない | TRELLIS.2 は透明を物体の形として使う |
| 6. 取り消しと offload | 取り消しは `POST /api/jobs/<id>/cancel` のあと、終わりの状態になるまで最大 60 秒待ち、その間 GPU の順番を離さない。`/api/offload` の `409` は失敗にしない (動いているジョブがある = 使っている) | HyperFlow と同じ扱い |

Issue の本文とコメントの更新 (2026-11-30 の 12:32・13:00 JST) で足されたこと:

| 足されたこと | 扱い |
| --- | --- |
| 7. ジョブ中にエンジンが最大 10 秒止まるので、巡回で down にしないでほしい | **要らなくなった** (エンジンが推論を子プロセスに分け、ジョブ中も `/api/status` は最大 0.06 秒)。`Liveness::hold` はしない |
| 取り消しの実測: decode 中で 23.8 秒 | 待つ上限 10 分のまま (十分) |
| `1024_cascade` のメモリ不足は seed で再現する | `out_of_memory` の案内に「`512` か別の `seed`」を書いた |
| 待機中はモデルを読まず、10 分使われなければ子プロセスごと終わる。次のジョブは読み込み (146〜184 秒) を待つ | 30 分の期限に入る。ベンチマークは `model_in_memory: false` のとき「(モデルの読み込みを含む)」と付ける |

ほか:

- 二重開始は、呼び手の決める `id` にジョブの id (`job_` と 24 桁の 16 進) を渡して防ぐ。答えが失われた `POST /api/jobs` は同じ `id` で送り直す (エンジンはそのジョブを返す)。HyperFlow のように一覧を見比べない。
- `429 queue_full` は `Retry-After` を待って送り直す (30 分の中で)。
- 出力は `/out/<id>.<glb|obj>` の道だけを取る (エンジンの `url` を行き先にしない)。形の検査は `triposr::check_mesh` を使う。上限は `min(256 MiB, [files] max_file_mb)`。取ったあと `DELETE /api/jobs/<id>`。
- 死活と大きさ: `GET /api/status` (`running` → 忙しい、`model_on_gpu` → 載っている、`vram_reserved_mb`)。アンロードは `POST /api/offload {"target":"gpu"}`。
- ベンチマークは `512`・`glb` で 1 ジョブ。

## 進捗

| 段 | 中身 | 状態 |
| --- | --- | --- |
| T1 | 系統 `trellis2` (contract・`ai_backends`・管理画面の種類) | ✅ 2026-11-30 |
| T2 | エンジンの client `ai_service_client::trellis2` と偽のエンジン (試験用) | ✅ 2026-11-30 |
| T3 | `mesh` ジョブ: `engine`、系統ごとの `params`、透明の PNG、30 分、進み具合、取り消し | ✅ 2026-11-30 |
| T4 | GPU メモリのパイプラインごとのキーと大きさ、ジョブのあとの片付け | ✅ 2026-11-30 |
| T5 | 死活・アンロード (`own_api`)、`GET /v1/engines`、ベンチマーク | ✅ 2026-11-30 |
| T6 | 文書 (`docs/backends/trellis2.md`・`reference.md`・`ai-router.md` ほか) | ✅ 2026-11-30 |
| T7 | 本物のエンジンで確かめる (V100 の機械の URL とキーが要る)。`512` と `1024_cascade` の glb・obj、取り消し、`/api/info` の形、`created: false` の答え | 未 (エンジンの URL を利用者に聞く) |

実装の記録: [trellis2-mesh-2026-11-30.md](../../prs/trellis2-mesh-2026-11-30.md)。

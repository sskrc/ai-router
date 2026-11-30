# TRELLIS.2 (画像から 3D) を新しい系統 `trellis2` として足した (2026-11-30)

sskrc/ai-router#22。方針: [trellis2-mesh-2026-11-30.md](../plan/open/trellis2-mesh-2026-11-30.md) (Issue の 6 つの問いへの答えもそこ)。エンジンの仕様の写し: [docs/backends/trellis2.md](../../backends/trellis2.md)。

**本物のエンジンには当てていない** (段 T7)。エンジンのソースも手元に無く、線の上の形は Issue の本文だけから作った。`/api/info` の形・`created: false` の答えの形は、寛く読むようにしてある。

## 変えたこと

| 何 | どこ |
| --- | --- |
| 系統 `trellis2` (種類 `mesh-gen`、独自 API、別の機械、`X-API-Key`、私的アドレスだけ) | `deploy/ai-services.json`、`contract/src/ai_services.rs` (`Family::Trellis2`)、`core/src/ai_backends.rs` (行の欄は `license_note` だけ。1 度に 1 ジョブ) |
| エンジンのクライアント: `status` (`model_on_gpu` を「載っている」に。大きさは言わない)・`info` (パイプラインと `measured_peak_vram_mb`。オブジェクトか配列)・`submit` (呼び手の id。答えが失われたら同じ id で 3 回まで。`429`/`503` は `Retry-After`)・`await_job` (1 秒ごと。取り消し・期限・答えが 5 回続けて失われたら止めて終わるまで待つ)・`stop` (最大 10 分)・`fetch_output` (`/out/<id>.<format>` だけ。Content-Type・長さ・`triposr::check_mesh`)・`delete_job`・`unload` (`409` は失敗にしない) | `core/src/ai_service_client/trellis2.rs` (新)。`triposr::MeshFormat::is_said_by_the_engine` を公開した |
| 試験用の偽のエンジン | `core/src/ai_service_client/mock_trellis2.rs` (新) |
| 死活とアンロード | `core/src/ai_service_client/own_api.rs` |
| `mesh` ジョブ: 行の系統で道を分ける (`MeshAsk::Triposr`・`MeshAsk::Trellis2`)。TRELLIS.2 の `params` の検査 (`pipeline` は `/api/info` が挙げるもの。答えなければ文書の 2 つ)、透明を保った PNG、ジョブの id をエンジンの id に、段と進み具合を写す、`out_of_memory`・`invalid_input` → `unreadable_image` | `router/src/mesh_job.rs` |
| `engine` (`triposr`・`trellis2`) を `mesh` でも受ける。書かず行も名指さなければ `params` の欄で系統を決める (`mc_resolution` → `triposr`、TRELLIS.2 だけの欄 → `trellis2`) | `router/src/job_api.rs`、`mesh_job::family_of_params` |
| GPU の順番をパイプラインごとに: 行の 1 つのキーでなく `(グループ, trellis2, <パイプライン>)` の順番を取り、大きさは `/api/info` の実測を `observe_size` で渡す。ジョブのあとと巡回で、エンジンが `model_on_gpu: false` と言えばそのキーを表から外す | `router/src/calls.rs` (`Call::engage_noting_as`・`engage_row_keyed`)、`router/src/job_runner.rs`、`mesh_job::pipeline_key`・`forget_if_let_go`、`router/src/vram.rs` |
| `GET /v1/engines` の `mesh-gen` に `trellis2` (範囲とパイプライン。既定の `512` を先頭に) | `router/client/src/engines.rs` (`Trellis2Engines`)、`router/src/engine_info.rs` |
| ベンチマーク: `512`・`glb` の 1 ジョブ。重い生成系 (`HEAVY_SERVICES`) に入れた | `router/src/benchmark/measure.rs`・`benchmark.rs` |
| 管理画面: 種類の一覧 (アイコン `Cuboid`)・独自 API の系統・重い生成系・ロケール・手で保つ型 | `apps/ai-router-admin/src/`、`apps/ai-types/src/aiSettings.generated.ts` |
| 文書 | `docs/backends/trellis2.md` (新。`GET /admin/docs` にも入れた)、`backends/README.md`、`api/reference.md`、`ai-router.md`、`api/admin-api.md`、`api/glossary.md`、`ai-service-protocols.md` |

## Issue の更新に合わせたこと (同じ日の続き)

- 「決めてほしいこと 7」(ジョブ中にエンジンが止まるので巡回で down にしない) は、エンジンが推論を子プロセスに分けて直したので、入れない。
- 待機中のエンジンはモデルを読まず、最初のジョブが読み込み (146〜184 秒) を待つ。ベンチマークは、`/api/status` の `model_in_memory` が `false` のとき、時間に「(モデルの読み込みを含む)」と付ける (`Trellis2::models_in_memory`、`benchmark/measure.rs`)。偽のエンジンも、最初のジョブまでは `model_in_memory: false` と言うようにした。
- 文書: 取り消しの実測 (23.8 秒)、seed で再現するメモリ不足の頼み直し方、巡回の扱い。

## 前提と、残した小さなこと

- **パイプラインごとの大きさが効くのは、GPU グループのメモリの総量が分かっているときだけ**。別の機械のグループは、設定ファイルの `[groups.<グループ>] vram_mb` が要る (dev の設定には V100 のグループが無いので、dev では今も 1 つずつ載る)。試験 `another_model_fits_beside_a_512_job_and_not_beside_a_1024_one` が、総量があるときの動きを見る。
- 行の 1 つのキー (`endpoint_key`、モデルの欄が空) を見る所には、パイプラインのキーで取った TRELLIS.2 のジョブは映らない: 管理画面の「載っているモデル」の行の対応付け (`admin.rs`。行の id が付かない)、行選びの「混んでいるか」(`calls.rs`)。ベンチマークと窓は行のキー (大きさ不明 = 1 つずつ) で取る。どれも害は小さく、巡回がパイプラインのキーを片付ける。

## RAG-System への影響 (次に crate の tarball を上げるとき)

- `ai-contract` の `Family` に値が 1 つ増えた。`Family` を `_` 無しで全部挙げる `match` は、コンパイルが止まる。
- `ai-router-client` の `MeshEngines` から `Eq` を外した (小数の範囲を持つ `trellis2` を足したため。`PartialEq` は残る)。欄 `trellis2` は `Option` で、前のルーターの答えには無い。

## 確かめたこと

- `cargo test --workspace` (試験を足した: クライアント 8 件、`mesh` ジョブの TRELLIS.2 の道 8 件、`params` の検査と系統の決め方、ベンチマーク 1 件)・`cargo clippy --workspace --all-targets` (警告なし)。
- `python3 -m unittest discover -s scripts/tests`。ai-worker の試験は dev の venv で 166 件通った (手元の Python には依存が無く、前から import で落ちる)。
- 管理画面の `pnpm typecheck`・`pnpm lint`・`pnpm test` (192 件)。`scripts/check-doc-links.py`。

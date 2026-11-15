# 3D のメッシュ (TripoSR) のジョブ `mesh` (段 M1)

方針は [new-backends-2026-11-15.md](../plan/open/new-backends-2026-11-15.md) の §1 (c) と §4 の M1、入口は [new-backends-p0a-2026-11-15.md](new-backends-p0a-2026-11-15.md)。2026-11-15。進捗表の ✅ はここでは付けない (親が付ける)。★の段: 写しでコミットしたまま返し、push はしない。

## 変えたもの

- `core/src/ai_service_client/triposr.rs`: `Triposr::{state, unload, generate}`。
  - `state` は `GET /status` (`model_on_gpu` → `loaded`、`vram_reserved_mb` × 1 MiB を `model_on_gpu` のときだけ、有限・正・1 TiB 以下のときだけ `vram_bytes` に)。`unload` は `POST /unload` (`full` なし)・応答が `model_on_gpu` 真なら失敗。
  - `generate` は multipart の 1 本の要求 (時間切れ 330 秒)。段は `uploading`・`generating`・`receiving`。507 は `GenerateError::OutOfMemory`。本体は `max_bytes` まで、`Content-Type` は文書の値だけ、`Content-Length` は受けた長さと照合、そして `check_mesh` (glb: `glTF`・版 2・全長・JSON チャンク / obj: UTF-8・NUL なし・行の長さと数の上限・文と数の形・頂点と面が 1 つ以上)。失敗したら `dest` を消す。画像は PNG か JPEG だけ・16 MiB まで。
- `core/src/ai_service_client/mock_triposr.rs`: 鍵 (`start_with_key`)・`/status`・`/load`・`/unload` (推論が終わるまで待つ)・`/generate` (欄の検査 400)。**推論は別のタスク**で、接続が切れても止まらない (`in_flight`・`peak_in_flight`)。遅い推論・止めておく推論 (`hold`/`release`)・形の違うメッシュ・NUL の obj・長さの違う glb・終わらない本体 (`Oversized`)・途中の切断・文書にない Content-Type・507・400。
- `core/src/ai_service_client/own_api.rs`: 試験を、`triposr` は書けている (届かない行は NOT_YET でない理由で down) に直した。
- `router/src/mesh_job.rs`: `MeshAsk`・`ask_of` (`invalid_params`・画像を読む子が無ければ `503 model_down`)・`run`。
  - 画像は **親で読まない**。`Upscaler::copy` (子の `copy`) が向きを直し、長辺 2,048 以内の JPEG に書き直したものだけを送る。子の失敗は `unreadable_image`・`image_too_large`・`conversion_failed`。
  - **取り消しても `Engaged` を手放さない**: 要求を `cancel` と競わせず、エンジンへの要求が返るまで `run` を返さない (`execute` の `_turn` はそのあいだ生きる)。返ったあと、取り消されていれば何も残さず `Cancelled`。要求を送る前の取り消しは何も送らない。
  - 507 → `out_of_memory` (自動で下げて再試行しない)。それ以外 → `engine_failed`。出力は `mesh.glb`/`mesh.obj` (`model/gltf-binary`/`model/obj`・`Kind::Model`)、`keep` で取り込む。上限は `min(256 MiB, [files] max_file_mb)`。
- `router/src/mesh_tests.rs` (新): 上の道を HTTP で。`router/src/new_backends_tests.rs` は `mesh` が骨でなくなった分 (「失敗する」の部分・liveness の期待) を直した。
- `docs/ai-service-protocols.md`: `triposr` の節。

## 骨との食い違い

- **画像は PNG でなく JPEG** (方針は 8 ビット RGB の PNG)。新しい子のコマンドを足さず、既にある `copy` (JPEG・品質 85・透明は黒) を流用した。`remove_background` を偽にした透明な画像は背景が黒になる (文書に書いた)。PNG が要るなら子に `--format` を足す (V1 も同じ子を使うので親が決める)。
- `engine_info.rs` の `mesh_engines` は P0a のままで変えていない (定数から作る形で足りた)。
- `ask_of` の失敗のコードは全部 `invalid_params` (方針 §1 (c) の「頼むときに 400」)。

## 検証

- `cargo test --workspace --locked --no-fail-fast`: 869 件すべて通る (P0b・L1 を取り込んだあと。M1 の追加は core 12 件・router 12 件)。clippy `-D warnings --all-features --all-targets`・`python3 -I -m unittest discover -s scripts/tests` (23 件)・`check-doc-links.py`・`check-code-doc-refs.py`: 通る。
- **変異** (5 件。全部試験が落ちた): (1) 取り消しで要求を `cancel` と競わせて `Engaged` を早く手放す → `a_deleted_job_keeps_the_engine_until_its_request_returns` (2) 出力の形の検査を外す → `a_mesh_that_fails_says_why_and_leaves_nothing` (3) サイズの上限を外す → `a_body_without_end_is_read_to_the_limit_and_no_further` (4) 507 の対応を外す → 同じ `a_mesh_that_fails...` (5) 親が呼び手の画像をそのまま送る → `a_mesh_is_made_from_the_childs_picture...` と `real_child_...`。
- 共有の `~/nb-target` は、別の写しの rlib を拾うことがあった (最初の router の試験が T1 の試験を走らせた)。ソースを touch して作り直した。

## 見られなかったこと

- 本物の TripoSR (`vram_reserved_mb` の意味・`/status` が推論中も答えるか・`X-API-Key` を本物が受けること・`remove_background` の挙動・JPEG の入力)。`/status` が推論中に詰まるなら、そのあいだ行が down に見える (未確認)。
- 本物の `ai_router_image` での全体の流れは `real_child_*` の 1 件だけ (子がビルドされていれば)。

## 次の段への注意

- `own_api.rs` の試験・`new_backends_tests.rs` は T1・V1 も直す。衝突したら両方の意図を残す。
- `Upscaler::copy` は V1 の画像にも使える (JPEG)。

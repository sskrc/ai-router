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

- (最初の版は画像が JPEG だったが、レビューのあとに PNG にした。下の「レビューでの直し」。)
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

## レビューでの直し

親の決め: 画像は PNG にする。

- **PNG と透明** (親の決め): 子の `ai_router_image copy` に `--format png` (既定は今の JPEG のまま。V1 の経路は変わらない) と `--matte V` (透明を灰 V に合成した 8 ビット RGB) を足した。組み合わせが意味を持たないもの (`--matte` だけ・`png`/`jpeg` 以外) は `failed`。`Upscaler::copy_png` が呼ぶ。mesh は `remove_background` 真なら RGBA のまま (rembg が透明を使える)、偽なら灰 128 に合成した RGB。TripoSR の文書は alpha の読み方を書いていないので、**筋からの決め** (TripoSR 自身が背景を灰で埋める) で、本物での確認はまだ。画素数・辺・メモリの上限は子のまま。送る画像の上限は 16 から 64 MiB に (ノイズの 2,048 角の RGBA PNG が 16 MiB を超えうる)。
- **1 (中) 画像の事前検査**: `job_api` の mesh の枝が `mesh_job::check_picture` (= upscale と同じ `check`) を呼ぶ。壊れた画像は `400 unreadable_image`、大きすぎる画像は `400 image_too_large`、子が動かなければ `503 model_down`。ジョブは作られない。
- **2 (中) `/status` が推論中に詰まる**: `Liveness::hold(url)` (ガード) を足し、`mesh_job::run` が要求を開けているあいだ持つ。巡回で down だった行は、保持中は `health_of`/`reach_of` で「up・busy」になり、巡回の発表の前にも同じ上書きをする。次のジョブは `model_down` でなく行の順番を待つ。モックに「推論中は `/status` が答えない」(`status_waits`) を足して試験。なお `/v1/capabilities` が保持中でない時に見る snapshot は、巡回の結果のままなので、巡回が保持の外で down を見つければ道具は出なくなる (最大 15 秒)。
- **3 (中) 時間切れの後**: 時間切れは `GenerateError::TimedOut` にし、`mesh_job::run` が `Triposr::settle_after_timeout` (= `POST /unload`。エンジンの文書で推論の完了まで待つ) を最大 10 分待ってから順番を手放す。待っても終わらなければログに残して諦める。`/status` には busy の欄が無いので、状態確認でなく `/unload` の待ちを使った。330 秒の時間切れを `run` 越しに試すことはできない (定数) ので、核の試験 (`a_timeout_is_waited_out_until_the_engine_is_free`) で `generate` の `TimedOut` と `settle` が解放まで返らないことを確かめた。
- **4 (低) glb の検査**: チャンクを全長ちょうどまでたどる (4 の倍数・収まる・16 個まで)・最初は JSON (空でない・64 MiB まで・`serde_json` の構文のみ)。空の glb (全長 20) は断る。
- **5 (低) `clip`**: 制御文字を空白にする (ログが 1 行)。
- **6 (低) obj の `mtllib`/`usemtl`**: 語は英数と `._-` だけ・`..` なし・1 つ以上・128 字まで。
- **7 (低) 子の変換が順番の中**: 割り切りにして文書に書いた (順番の前に出すには `job_runner::execute` を全種類について変えることになる。1 の事前検査で読めない画像は弾く)。
- 変異 (追加): (1) 取り消しで要求と競わせる → `a_deleted_job_keeps_the_engine_until_its_request_returns`が落ちた (4a) チャンクの収まる検査を外す・(4b) JSON の構文と空の検査を外す・(4c) 最初のチャンクで走査を打ち切る → 4 件とも試験が落ちた (1 は `a_deleted_job_keeps_the_engine_until_its_request_returns`、4a〜4c は `a_glb_is_walked_chunk_by_chunk_to_the_end`)。
- 検証 (この直しのあと、origin/main の V1・T1 の直しを取り込んで): `cargo test --workspace --locked --no-fail-fast` 927 件すべて通る (core 406・router 385 ほか)。clippy `-D warnings --all-features --all-targets` 通る。`ai_router_image` の試験 (`tests/image_helper.rs`) は PNG の 1 件を足して通る。`scripts/tests`・doc-links・code-doc-refs 通る。取り込みの衝突は `own_api.rs`・`new_backends_tests.rs`・`job_api.rs` (V1・T1 が骨を埋めたため、残った骨の試験を消し、`mesh` の枝と `video` の枝を両方残した)。

## 2 回目の直し

- **H-1 (中) 能力の表が保持を見ない**: `Liveness::snapshot()` が保持中の URL を up・busy に重ねて返す (内部の発表・差分は重ねない `raw_snapshot`)。`/v1/capabilities`・`/v1/models` は `snapshot()` を読むので同じになる。`a_row_is_not_down_while_the_router_waits_for_its_engine` が capabilities の `mesh-gen` を見る。
- **H-2 (低〜中) 保持中に始まった巡回**: 保持が切れた時刻を URL ごとに控え (`released`・10 分で捨てる)、巡回の開始時刻より後に切れた URL は、巡回の結果が down でも 1 回は up・busy にする (`finish_round`)。次の巡回 (保持の切れた後に始まる) は見つけたとおり。`liveness::tests::a_round_that_began_during_a_hold_is_not_found_down_for_it` が「保持中に巡回が始まり、完了前に保持が切れる」順序を扱う。
- **M-3 (低) 縮小で透明の縁が暗くなる**: 子の `copy`。灰の経路は合成してから縮め、alpha を残す経路は (浮動小数で) 前乗算してから縮めて戻す。JPEG の既定は変えない。`a_shrunk_copy_does_not_darken_a_transparent_edge` (8x2 → 4x1。縁が [200,100,0] のまま)。
- **S-2 (低) 応答の無い失敗**: `GenerateError::TimedOut` を `NoAnswer(text)` にし、`send()` が応答の始まる前に失敗した (時間切れ・接続が切れた) ときを入れる。`run` は時間切れと同じ settle (`/unload`) を待つ。接続できなかった (`is_connect`) ときは何にも届いていないので `Failed`。
- **S-1 (低) 本文の時間切れ**: 応答が始まったあとの失敗 (本文の時間切れ・途中の切断・HTTP の誤り・形の違い) は `Failed` で、settle しない (推論は終わっている)。モックに `StallMidway` を足し、`a_failure_after_the_response_began_is_not_waited_out` が `/unload` が 1 回も送られないことを見る。
- 古い `own_api.rs` 冒頭のコメント (骨で NOT_YET) を、3 つとも書けている今に直した。`docs/ai-router.md` の mesh の節と `ai-service-protocols.md` の `triposr` の節に、PNG の透明の扱い・応答が無いとき・保持の扱いを反映した。
- 変異 (追加 3 件。全部試験が落ちた): H-2 の猶予を外す → `a_round_that_began_during_a_hold_is_not_found_down_for_it`。M-3 の alpha を残す経路の前乗算を外す → `a_shrunk_copy_does_not_darken_a_transparent_edge` (最初の試験は透明の下が黒だけで、前乗算を外しても割り算で偶然合ったので、**透明の下が緑の場合も足して**落ちるようにした)。M-3 の灰の経路を「縮めてから合成」に替える → 同じ試験。

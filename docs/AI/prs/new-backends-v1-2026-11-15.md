# 動画 (HyperFlow H3 Flash) のジョブ (段 V1)

方針は [new-backends-2026-11-15.md](../plan/open/new-backends-2026-11-15.md) の §1 (d) と §4 の V1、事実は [同名の調査](../research/open/new-backends-2026-11-15.md)、骨は [new-backends-p0a-2026-11-15.md](new-backends-p0a-2026-11-15.md)。2026-11-15。進捗表の ✅ はここでは付けない (親が付ける)。★の段なので push せず、写しでコミットしたまま返す。

## 変えたもの

- `core/src/ai_service_client/hyperflow.rs`: クライアント。`state` (`GET /api/status`、`running`/`queue` が読めれば busy・loaded は同じ値・VRAM は言わない)・`unload` (`POST /api/offload {"target":"gpu","force":false}`、409 は失敗でない)・`submit` (開始)・`job`・`cancel`・`await_job`・`fetch_output`・`output_path`・`is_webm_head`。鍵は `X-API-Key` で行の URL にだけ。応答は上限まで読んで形を検べる (id・状態の語・進み・長さ)。
- `core/src/ai_service_client/mock_hyperflow.rs` + `mock_hyperflow.webm` (2.4 KB の本物の WebM): 模擬のエンジン。開始の答えの喪失・保留・id でない本体・作った後の 500・`429`/`503`・キュー 8・同じ瞬間の他の呼び手のジョブ・`GET /api/jobs` の失敗・出力の道が外を指す・WebM でない・ヘッダだけの WebM・途中の切断・巨大と言う・長さ無し・リダイレクト。鍵があれば全部の道で `X-API-Key` を求め、`Authorization` が来たかも覚える。
- `router/src/video_job.rs`: `VideoAsk`・`ask_of` (`invalid_prompt`・`invalid_steps`・`invalid_frames`・`invalid_res`・`invalid_seed`・`invalid_params`)・`run` (最初の画像は画像の子の `copy` で JPEG にして base64、子が無い機械は PNG/JPEG だけそのまま。開始→追跡→取得→ffprobe→`video.webm` を `Kind::Video` で取り込み)。
- `own_api.rs`・`new_backends_tests.rs`: hyperflow が書かれたので、「まだ使えない」を前提にした試験の hyperflow の部分を外した (骨の他の 2 系統の部分はそのまま)。
- `docs/ai-service-protocols.md` の `hyperflow` の節 (ジョブ・道・守ること・ライセンス・向こうに残るもの)。

## 決めたこと

- **出力の道は「そのジョブの `/out/<ジョブの id>.webm` と 1 バイトも違わない」だけ**。方針の「`/out/<英数 1〜64 字>.webm` なら受ける」より狭い。エンジンは他の呼び手と共有されうるので、別のジョブの動画 (他人の動画) を指されても取らないため。本物の `url` が別の名前なら 1 行 (`output_path`) で緩める。
- **長さを言わない (`Content-Length` が無い) 本体は断る**。切れたのを見分けられないため。本物が chunked で返すなら見直す。
- **取り消しはエンジンのジョブが止まるまで (60 秒) 枠とモデルの使用を手放さない**。試験は 2 つ目のジョブが 1 つ目の停止の後にだけ始まることを見る。
- **開始の答えが失われたとき**: 二重に開始せず、前に無く今ある `queued`/`running` が 1 つだけなら取り消す。確かでないときは取り消さず、ログに残す。**方針の「`warnings` に残す」は実現していない**: 失敗したジョブには warnings を載せる口が無い (`finish_failed` は code だけ) ので、ログ (`engine_failed` の行) と文書だけ。
- 待ちの上限は 30 分 (エンジンのキュー込み)。既存の `JOB_MAX_WAIT` (3 時間) は使わず `hyperflow::JOB_MAX_WAIT` を置いた。生成そのものは数分、キューは最大 8。
- `mode` は画像の有無で `i2v`/`t2v`、`flf2v`・`ref` は頼めない (方針どおり)。

## 検証

- `cargo test --workspace --locked --no-fail-fast`: 全部通る (router 387・core 351・ほか)。clippy `-D warnings --all-features --all-targets`・`python3 -I -m unittest discover -s scripts/tests` (23)・`check-doc-links.py`・`check-code-doc-refs.py`: 通る。origin/main (L1・P0b) に rebase した上で流した。
- 足した試験: クライアント 18 (鍵が `X-API-Key` で bearer が無い・頼めない値は送らない・`Retry-After` の上限・`429`/`503` だけやり直す (ほかの 4xx/5xx は 1 回)・キュー満杯・開始の答えの喪失 3 種で二重に開始せず 1 つ取り消す・確かでないとき何も取り消さない・保留中の取り消しは作ったジョブを id で止める・待ちの中の取り消し・走るジョブの取り消しが止まるまで待つ・時間切れで止める・失敗の言葉の切り詰め・id や状態の語が違う応答・出力の道 19 通り・外を指す出力と鍵・リダイレクトを辿らない・大きさ/長さ無し/切断/WebM でない・EBML ヘッダ・状態と下ろす)、router 9 (置いた値が模擬に届く・画像で `i2v`・400 の code 12 種と `invalid_engine`・エンジンの失敗・外を指す道 3 種とリダイレクト・WebM でない 5 種・開始の喪失・`503` のやり直し・DELETE の後に次のジョブ・死活)。
- 変異試験 5 件 (`hyperflow.rs` を 1 か所ずつ壊して `cargo test -p ai-router-core --lib hyperflow`): 5 件とも試験が落ちた (表は下)。

## 見られなかったこと

- 本物の HyperFlow (この機械では動かさない)。応答の欄の名前 (`state`・`progress`・`error`・`url`・`running`・`queue`・`jobs`)・キュー満杯の状態コード・鍵が `/out` にも要るか・出力の `Content-Length`・画像を出力の解像度に合わせる必要があるか・取り消しの答えは、文書に無いので推測で、`ai-service-protocols.md` にそう書いた。
- 画像の子 (`ai_router_image`) が試験の環境に無く、`copy` の経路 (JPEG にする) は動かしていない (子が無い経路だけ試験)。
- 12 分近い長い生成の実機での挙動 (死活の巡回が busy の間に `GET /api/status` を取りこぼして行が「下」になっても、動いているジョブは影響を受けない作りだが、本物では見ていない)。

## 次の段 (D) への注意

- `docs/ai-router.md` のジョブの表に `video` の `params`・code (`invalid_prompt`・`invalid_steps`・`invalid_frames`・`invalid_res`・`invalid_seed`)・段 (`preparing`・`generating`・`receiving`) を書く。ライセンスの注意の本体 (MiniMax H3 の地域の制限・表示の義務・「呼び手の責任」) は `ai-service-protocols.md` の節にあるものを束ねる。
- `job_runner.rs` の冒頭のコメントの「Mesh と Video は書かれるまで `engine_failed`」は、Video が書かれたので古い (M1 が Mesh の分を直すときに一緒に直す。V1 は共有のファイルなので触らなかった)。

## 変異試験の結果

| # | 壊したところ | 落ちた試験 |
| --- | --- | --- |
| 1 | `output_path` の検査を外す | `the_output_path_is_the_jobs_own_file_and_nothing_else`・`an_output_that_points_elsewhere_is_never_fetched` |
| 2 | 長さの上限 (`length > max_bytes`) を外す | `a_video_that_is_too_large_cut_or_not_a_webm_is_not_kept` |
| 3 | 答えが失われたあとに開始を送り直す (二重の開始を許す) | `a_start_whose_answer_is_lost_is_not_sent_twice_and_its_job_is_stopped`・`only_a_429_and_a_503_are_tried_again` (ほかに止まらない試験が出て、タイムアウトで打ち切った) |
| 4 | WebM の形の検査を外す | `a_video_that_is_too_large_cut_or_not_a_webm_is_not_kept` |
| 5 | 鍵を `X-API-Key` でなく bearer にする | `a_clip_runs_to_its_webm_with_the_key_as_x_api_key`・`an_output_that_points_elsewhere_is_never_fetched` |

「鍵を他の URL に送る」は、鍵を付ける所が `RowServer` (P0a) の 1 か所で V1 の外なので壊していない。代わりに、外を指す出力・リダイレクトの先の模擬 (別の鍵を求める) に**何も届かない**こと (`requests`・`keys_seen` が 0) を試験が見ている。ffprobe の検査 (`video_job::readable`) は壊していない (ヘッダだけの WebM の試験が通ることは確かめた)。

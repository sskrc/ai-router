# HyperFlow (sskrc/HyperFlow-H3-Flash-V100) と AI-Router の約束の差 (2026-11-15)

調べたのは、`hyperflow` 系統の相手 (HyperFlow の WebUI サーバー `webui.py`、`:7861`) が、AI-Router のクライアント (`apps/backend-rs/core/src/ai_service_client/hyperflow.rs`・`router/src/video_job.rs`) と `docs/ai-service-protocols.md` の「`hyperflow`」の約束に合っているか。直し方はここには書かない (最後の「AI-Router 側への提案」を除く。依頼で求められた分)。

- 相手の側の直し: https://github.com/sskrc/HyperFlow-H3-Flash-V100/pull/1 (ブランチ `ai-router-contract`。マージはしていない)
- AI-Router のコード・docs は変えていない。この 1 ファイルだけ。

## 事実 1: 差分表 (変更前のエンジンと、AI-Router が読むもの)

エンジンの欄の名前は、AI-Router の docs に「エンジンの README に書かれていないので、この名前で読んでいて、本物では見ていません」とある。本物の `webui.py` を読んで、合っていたかを確かめた。

| 項目 | AI-Router が読むもの | 変更前のエンジン | 結果 |
| --- | --- | --- | --- |
| 認証 | 行の鍵を `X-API-Key` で送る | 認証なし | 鍵を設定しても何も確かめない (約束の前提が無い) |
| `GET /api/status` | 200 で上がり。`running`・`queue` を `busy` に読む (`hyperflow.rs` の `state`) | `busy`・`queued`・`current_job`・`gpu`・`ram` | **`running`・`queue` が無いので busy は `None`** (行は上がるが、忙しいかが分からない)。さらに nvidia-smi と 31GB の mincore を LOCK の中で走らせ、巡回の 2 秒を超えうる |
| 進捗 | `progress` は小数 (0〜1) だけ | running のときだけ小数 | 動くが、queued/done に無い |
| 失敗の理由 | `error` | `message` | **欄の名前が違い、理由が AI-Router に届かない** (`the engine failed the job` だけ) |
| 状態 | `state`: `queued`・`running`・`done`・`error`・`cancelled` | 同じ | 合っている |
| `url` | `/out/<id>.webm` と 1 バイトも違わない | 同じ | 合っている |
| 開始の答え | `202 {"id"}` | 同じ | 合っている |
| キュー満杯 | `429`/`503` は「作っていない」で、`Retry-After` を待って送り直す。`4xx` は即失敗 | `400` | **満杯のとき AI-Router のジョブが即失敗する** (待たない) |
| 取り消し | `POST /api/jobs/<id>/cancel` のあと、止まる (`cancelled`/404) まで 60 秒まで待ち、行の枠と GPU を手放さない | state をすぐ `cancelled` にして SIGTERM を送るだけ | **sd-cli が残っていても「止まった」と見える**。次のモデルが GPU に載りうる。入力の準備 (ffmpeg) の最中の cancel は何も起きない。SIGTERM を無視されると残る |
| 下ろす | `POST /api/offload {"target":"gpu","force":false}`。動いていれば 409 は失敗ではない | `target` の既定が `all`。`force` を `bool()` で読む | AI-Router は `target` を明示するので当たらないが、`"false"` の文字列が真になる・本文が空だと page cache を捨てる |
| 出力 | done のジョブのもの。512 MiB 以下・長さつき・WebM | 書きかけや失敗のファイルも渡す | AI-Router は `url` でしか取らないので当たらない |
| 誤りの形 | (hyperflow の節には書かれていない。共通の節は `{"error":{"code","message"}}`) | `{"error":"文"}` | AI-Router は本文を読まず HTTP の状態だけを見る。形は影響しない |
| メモリ不足 | (hyperflow の節に無い。`triposr` は 507 → `out_of_memory`) | 区別なし | `engine_failed` になる |
| 長さ | AI-Router は 30 分で諦めて cancel | sd-cli の時間切れなし | エンジンが固まると、AI-Router の cancel 頼み |
| ポート・バインド | 私的アドレスで待ち受け | `0.0.0.0:7861` 固定 | 変えられない |

## 事実 2: 約束の曖昧な点・欠けている点

1. **エンジンの JSON の形が AI-Router の docs に書かれていない。** docs は「欄の名前は書かれていないので上の名前で読んでいて、本物では見ていません」とだけ言う。今回エンジンの実装を読めたので、確かめられる (`state`・`progress`・`error`・`url`・`id` は変更前のエンジンにあったが、`error` は `message`)。
2. **`/api/status` の `running`・`queue` の型。** docs は「`running`・`queue` が `busy`」とだけ。クライアントは bool・数・配列・オブジェクトのどれも受ける。エンジン側が何を返すべきかは書かれていない。
3. **cancelled の意味。** docs は「エンジンのジョブが止まるまで待つ」とあるが、「`cancelled` はプロセスが無くなったあとだけ」とは書かれていない。クライアントは `state` の `cancelled` を「止まった」と読む。
4. **キュー満杯の返し方。** docs に「`429` と `503` も『作っていない』と見て `Retry-After` を待つ」とあるが、エンジンがそう返す義務としては書かれていない。変更前は `400` だった (docs の読み手が、エンジンは 429 を返すと思い込める書き方)。
5. **メモリ不足の約束が `hyperflow` の節に無い。** `mesh` は 507 → `out_of_memory` が約束にあるが、`video` にはない。エンジンのジョブの欄に OOM を表す欄が無く、`video_job.rs` は全部を `engine_failed` にする。
6. **画像の扱い。** docs は「エンジンの画像の扱い (出力の解像度に合わせるか) は本物では見ていません」。エンジンは、受けた画像を `scale=W:H:force_original_aspect_ratio=increase,crop=W:H` (中央の切り出し) で出力解像度に合わせる (`prepare_inputs`)。AI-Router の子は「長辺を `res` の長辺まで」縮めて JPEG にするので、縦横比が `res` と違うと、端が切れる。
7. **古い版との見分け。** 変更前のエンジンは `busy`/`queued` を返し、AI-Router は `busy` を知れない (`Some(false)` でなく `None`)。運用者が古い版のまま使うと気づきにくい。
8. **出力を消す道。** docs は「エンジンには消す道が無く、増え続ける」とする。PR で `DELETE /api/jobs/<id>` を足した (AI-Router は呼ばない)。

## 事実 3: 確かめたこと・確かめられなかったこと

- 相手の PR に `tests/` の unittest 41 件 (GPU・モデル無し。生成スクリプトを代役にした)。通った (連続 9 回)。
- **AI-Router の本物のクライアントを、本物の Python サーバー (代役の生成スクリプト) に向けて動かした。** AI-Router の作業ツリーの外にコピーして、統合試験 1 ファイル (`core/tests/hf_live.rs`、リポジトリには入れていない) を足し、`Hyperflow::{state, submit, await_job, fetch_output, cancel, unload}` を呼んだ。7 件が通った: 状態の読み (`busy = Some(false)`)・誤った鍵と鍵なしが 401・進捗が小数で戻らない・WebM が取れる・I2V (PNG を `first` で送る)・失敗の理由が `error` に届く (`メモリ不足です…`)・取り消しが止まってから戻る (戻った時点で `busy` が false で job は `Cancelled`)・満杯の 429 の `Retry-After` を待つ (9 秒以上)。
- できなかった: 本物の sd-cli・GPU・モデルでの実行。`parse_progress` (sd-cli のログの正規表現) と OOM を見つけるログの文言は実機で見ていない。ブラウザでの WebUI。
- 作者の手元にある未 push の変更 (`serve.sh`・`.api_key`・`H3UI_NO_AUTH`・Bearer/Basic) が `docs/NewBackends/HyperFlow.md` (README の写し) にだけある。origin の README には無い。PR は同じ形に揃えた。

## AI-Router 側への提案 (判断は別。ここでは直していない)

docs (`docs/ai-service-protocols.md`「`hyperflow`」・`docs/ai-router.md`「動画 (video)」「別の機械のエンジン」):

1. 「応答の欄の名前は文書に書かれていない」の段を、エンジンの README (PR の「AI-Router から呼ぶときの API」) への参照に替える。`/api/status` が `running` (真偽)・`queue` (数) を返すこと、ジョブの `progress` が小数であること、`error` (文)・`code` を返すことを、エンジンに求める約束として書く。
2. 「`cancelled` は、エンジンのプロセス (と VRAM) が無くなってから」を、エンジンの義務として書く。
3. 「キュー満杯は `429` + `Retry-After`」を、エンジンの義務として書く (`400` では AI-Router のジョブが待たずに失敗する)。
4. 画像は、エンジンが出力の解像度に中央を切り出すことを書く。
5. 古い版の見分け: 状態に `running`・`queue` が無いとき、行の理由 (`GET /v1/engines` の down の理由か警告) に「エンジンの版が古い可能性」と出す (任意)。
6. `DELETE /api/jobs/<id>` を、「向こうに残るもの」の段に書く。

コード:

1. `video_job.rs`・`hyperflow.rs`: ジョブの `code` を読み (`HyperflowJob` に `code: Option<String>`)、`out_of_memory` なら `Failure::Code("out_of_memory")` に (`mesh_job.rs` の 507 と同じ)。`timeout`・`invalid_input` は `engine_failed` のまま。`out_of_memory` は `docs/ai-router.md` の「失敗」の段と、ジョブのエラーの表にも載せる。それまでは、エンジンの `error` 文がログに出る (`engine_failed` で、利用者には要約)。
2. `fetch_output` のあと、`DELETE /api/jobs/<id>` を最善で呼ぶ (失敗・404・405 は無視)。向こうに出力が増え続ける問題が、運用者の掃除でなく自動で片づく (任意。古い版は 404/405)。
3. `state()` が、`running`・`queue` のどちらも無い応答を `busy: None` のまま上げる点はそのままでよい (古い版でも死活は動く)。
4. 試験: `mock_hyperflow.rs` の `status` は `{"running","queue","gpu","ram"}` で、本物のエンジンの PR と同じ。`create` の満杯 (429 + `Retry-After: 0`) と、`cancel` の `stop_takes` (止まるまで running) も本物と同じ向き。変更は要らない。`error` の欄 (`fail_with`) と、`code` を出すモックの挙動を足す (提案 1 の試験)。

# AI-Router の高解像度化ジョブ (段 R5 の残り、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/open/ai-router-2026-11-01.md) の R5。設計は §6 (API)・§8 (ファイルの仮置き)。前の記録は [ai-router-services-api-2026-11-01.md](ai-router-services-api-2026-11-01.md) で、そこが「残したこと」に挙げた高解像度化 (`POST /v1/jobs` の `kind: upscale`) をここで入れた。これで R5 は全部済み。利用者向けの文書は [docs/ai-router.md](../../ai-router.md)。

## 何が起きていたか

R5 の前の記録の時点で、`kind: upscale` は `501 kind_not_served` で断っていた。理由は 2 つだった。

- エンジンが、エンドポイントの表の外にある。realesrgan-ncnn-vulkan は常駐のサーバーではなく、この機械の実行ファイルで、順番待ち (`use_model`) に載せる鍵が決まらなかった。
- 他人の画像を、デコードして 8 ビットの RGB にし、アルファを分ける仕事がある。RAG-System はこれを `rag_parse` (変換用の子) に出している。AI-Router の本体に `image` クレートを入れて読むのは、10-26 の整理 (記憶 `parser-helper-and-converter-uids`) に逆らう。

## 決めたこと (利用者の判断、オーケストレーター経由)

1. **表の行にしない。AI-Router の組み込みの仕事にする。** RAG-System の高解像度化も、A2b で表の行でなく、手元のグループの `upscaler` という鍵で `use_model` に載っている ([gpu-callers-on-use-model-2026-11-01.md](gpu-callers-on-use-model-2026-11-01.md))。AI-Router も同じ鍵の作り方にそろえた。`deploy/ai-services.json` と `rag-core` の系統は増やしていない。
2. **画像を読む処理は変換用の子に出す。** AI-Router の本体は `image` クレートを使わない。R7 で入る `rag_convert_run` より前でも動くように、`rag-core` の `Converter` (変換用の利用者・空の環境・ネットワークなし・専用の作業場所) でそのまま起動する子を、このクレートに足した。

## 変えたもの

| 何 | どこ |
| --- | --- |
| 画像を読む子 `ai_router_image`。コマンドは 3 つ。`size` (ヘッダだけから大きさ)・`prepare` (向き (EXIF) を直した 8 ビット RGB の `input.png` と、アルファがあれば `alpha.png`)・`merge` (モデルの出力にアルファを戻す)。読む画像は記述子 (`--fd`)、書くファイルは作業場所の中の名前。失敗は stderr の最後の行の符号 (`unreadable`・`too_large`・`failed`)。`image` を使う、このクレートでただ 1 つの場所 | `router/src/bin/ai_router_image.rs`・`router/Cargo.toml` (`[[bin]]` と `image`) |
| 高解像度化の本体 `Upscaler`。`Converter::in_workspace` で、子の `prepare` → realesrgan → (アルファがあれば) 子の `merge` を 1 つの作業場所で行う。大きいタイルから、メモリ不足らしい失敗のあいだは小さいタイルでやり直す。進み具合はモデルの百分率を stdout と stderr のどちらからも拾う。取り消しはモデルを (プロセスグループごと) 殺して待つ。出力は PNG のヘッダ (署名と `IHDR`) を見て、元の 1〜4 倍に収まらなければ `engine_failed`。ファイルは作業場所からリンクを辿らずに仮置きの一時ファイルへ複写する | `router/src/upscale.rs` |
| 組み込みの仕事の入口 `Call::begin_builtin`。方針 (`services` の `upscale`)・クラス・トークンごとの同時実行数は `begin` と同じ。表の行の代わりに、手元のグループ (ループバックの AI サービスの行のグループ、無ければ `local`) の行 `upscale::row` を作り、`engage` が同じ道で行の枠とモデルの使用 (鍵は `upscaler`・モデル名なし) を取る。窓と `batch` は受けない (窓は表の行のもの)。クラスの読み方は `begin` と 1 か所 (`asked_class`) にした | `router/src/calls.rs` |
| `POST /v1/jobs` の `upscale`。`501` をやめ、`params.upscale_model` (RAG-System と同じ id、既定は先頭) と、頼むときの確かめ (子で大きさを見る: 読めない・`max_megapixels` を超える・プログラムが無い) を足した。仕事は `Work::Upscale` で、出力は `<元の名前>-x<倍率>.png` の 1 ファイル | `router/src/job_api.rs`・`router/src/job_runner.rs` |
| 設定 `[upscale]` (`binary`・`model_dir`・`helper`・`tile_sizes`・`max_megapixels`)。環境変数は読まない (AI-Router の決まり)。`Serving.upscale` に持つ | `router/src/config.rs`・`router/src/completion.rs`・`router/src/server.rs` |
| `GET /v1/capabilities` の `services` の `upscale`: プログラムと子が入っていれば `up` (行は 1)、無ければ `unavailable` | `router/src/capabilities.rs`・`router/src/api.rs` |
| 番人: 本体 (`src/bin/` の外) は `image::` を使わない | `router/src/guards.rs` |
| 試験の直し: 前の記録の `upscale` が `501` になる行を `503 model_down` (この機械にプログラムが無い) に。負荷が高い (他の列が cargo を流している) と揺れた前の記録の分離の試験 2 つを、固定の待ちから「着くまで待つ」に (1 つ目は、1 件目が ffmpeg のあとでエンジンに届くまで。2 つ目は、削除したジョブの作業ファイルが消え、枠が戻るまで。ジョブを消すと走っている一覧からは先に外れるので、タスクの終わりと枠の返却は少し遅れる) | `router/src/job_api/tests.rs` |

決めたこと:

- **子はこのクレートの中に置いた。** `rag-core` の `rag_convert_run` は、起動できるプログラムの名前の表 (`convert_broker::PROGRAMS`) を持つ。そこへ足さず、`Converter::new` が持つ 3 つの道 (root なら変換用の利用者・root でない試験や手元ならそのまま・ブローカー) のうち、前の 2 つで動かした。`rag-core` は変えていない。
- **画像の読みは頼むときと動かすときの 2 回。** 頼むとき (`size`) は、ヘッダだけを子に見せて `400` を早く返す (順番を 30 分待った後に失敗しない)。動かすとき (`prepare`) は、順番が来て 1 件だけが走ってから読む (待っている件数ぶんの作業場所・PNG は持たない)。
- **アルファが全部不透明なときは、戻さない。** `prepare` は、その場合アルファを分けず (`alpha: false`)、モデルの出力をそのまま返す (再エンコードしない)。
- **子の制限**: ファイル 256 MiB・1 辺 32K 画素・デコードのメモリ 2 GiB (`prepare`)・6 GiB (`merge`)・アドレス空間 8/16 GiB・時間 10 分。モデルの 1 回は 30 分で打ち切る。
- **CPU への切り替え (lavapipe) は持ち込まなかった。** RAG-System では既定で切ってある (`AI_IMAGE_UPSCALE_ALLOW_CPU_FALLBACK`)。AI-Router の設定の行にもしていない。必要になったら足す。
- **`model` の書き方**: 書かないか `upscale` のみ。ほかは `404 model_not_found`。

## どう確かめたか

- `cargo test -p ai-router`: 通る (新規 = 設定 1・番人 1・`upscale` 18・`job_api::upscale_tests` 13 の 33 件と、子の単体 7・子の統合 6)。
  - `upscale` (偽の子と偽のモデルの shell スクリプトを、本物と同じ `Converter` で起動): 入っている条件・モデルの場所・行の鍵が RAG-System と同じ・百分率とメモリ不足の読み方・PNG のヘッダ・頼むときの確かめ (大きさ・画素数・子の 3 つの符号・子が無い)・2 倍で大きさが倍・モデルへ渡る引数 (`-s`・`-m`・`-n`・`-t`)・進み具合が戻らない・アルファで `merge` まで行く・メモリ不足で 128→96→64 と小さくなる・直らない失敗は 1 回で終わる・子の符号が job の符号になりモデルを動かさない・モデルが嘘をつく (PNG でない・5 倍) と何も複写しない・容量に収まらないと `file_too_large` で何も残さない・取り消しでモデルが殺される・取り消し済みならモデルを動かさない。
  - `job_api::upscale_tests` (HTTP): 画像が 1 ファイルになり、中身の大きさが倍で、一時ファイルが残らない・既定のモデルと 4 倍・アルファで `size`→`prepare`→`merge`・ほかのトークンはジョブも出力も読めず、そのファイルも入力にできず、その要求は子に届かない・断る 9 通りと方針 2 通り・大きすぎる (30 百万画素)・読めない・子が動かない (503)・この機械にプログラムが無い (503)・モデルの失敗と嘘で出力が残らない・容量で `files_full`・2 件目が 1 件目のあいだ `queued` で待ち、1 件目を消すとモデルに届く・取り消しでモデルが死ぬ・トークンの同時実行数の枠・**モデルが手元のグループの `upscaler` の使用になり、同じグループの分離が待ち、終わると進む**・`capabilities` に出る。
  - 本物の子 (`ai_router_image`) を `cargo test -p ai-router` が隣に作る。子の統合 6 件は、それを記述子 0 で起動して、EXIF の向きと RGB への書き直し・アルファを分けて戻す・読めない中身の符号・名前がパスなら拒否・不正なコマンドを確かめる。`upscale::tests::the_real_picture_child_*`・`job_api::upscale_tests::the_real_picture_child_through_the_router` は、それと偽のモデルで、アルファ付きの PNG が 2 倍になって RGBA のまま戻る・アルファ無しは RGB のまま・画素数の上限で断る・PNG の先頭だけで中身が壊れたファイルは 400、を通す。`--lib` だけで流すと子が作られず、この 3 件は何もせず通る (標準エラーに `skipped` が出る)。
  - `cargo test -p ai-router` を 6 回続けて流して、5 回は全部通り、1 回は F7 が書きかけの `admin::tests::a_token_is_made_listed_changed_and_revoked` だけが落ちた (この段の分ではない)。
- 実機: このホストに `realesrgan-ncnn-vulkan` は無い (`/usr/local/lib/realesrgan-ncnn-vulkan` も無く、`which` も空)。本物のモデルは試していない。代わりに、本物の `ai_router serve` を `[upscale] binary` に ffmpeg で拡大する偽のモデルを指して起動し、curl で、RGBA の PNG (40x30) を預け → `upscale` (4 倍) → 完了を待ち → 出力を取った。結果は `{"state":"done","progress":1.0,"outputs":[{"name":"sprite-x4.png","mime_type":"image/png"}]}`・取った PNG は 160x120・RGBA (カラータイプ 6)。`GET /v1/capabilities` の `services` は `upscale` が `up`・行 1。終わってから `serve` を止めた。
- `cargo clippy -p ai-router --all-targets -- -D warnings`: この段の分は 0 件。ほかの列 (F7) が書きかけの `router/src/admin.rs` の `redundant_closure` 3 件だけが出る (`-A clippy::redundant_closure` を付けると 0 件)。

## 残したこと

- **本物の realesrgan での確認** (R7 で dev に入れてから)。プログラムの引数・出力のファイル名・百分率を出す場所・タイルとメモリ不足の言葉は、RAG-System の `services/user_jobs/upscale.rs` が使っているものと同じにしてある。
- **R7 が決めること**:
  - AI-Router を誰として動かすか。`Converter` は、root なら変換用の利用者になり (GPU の `with_gpu` も使える)、root でなければ、`use_broker` を呼んだときだけブローカーを通る。ブローカーは `PROGRAMS` の名前 (ffmpeg など) だけを起動し、`with_gpu` と共有の作業場所を通さない。realesrgan は `with_gpu` と共有の作業場所を使うので、AI-Router を root でない利用者で動かすなら、ブローカーでは動かない。今の AI-Router は `use_broker` を呼ばない (root か、そのままの利用者)。
  - `ai_router_image` を `ai_router` の隣 (変換用の利用者が実行でき、読める場所) に入れる (R7 の「作るもの」に足す)。変換用の子から見えなくする場所 (`converter_sandbox::Hidden`) に AI-Router のデータの場所を入れることも、R7。
  - 手元のグループが表の行に無い (`local`) 機械では、予算 (`vram::apply_budgets`) が付かず、`upscaler` はモデルの大きさも分からない。ほかのモデルとの並べ方は R7 の設定 (`[groups.<名前>]`) で決める。
- **窓の下の高解像度化は受けない。** 窓は表の行 1 つのためにある。`batch` の高解像度化は用途が無いので、`400 batch_not_supported` で断る。
- C4 (ファイルのジョブを AI-Router に) で、RAG-System の `services/user_jobs/upscale.rs` を呼び手に替える。このクレートの本体とモデル表 (`rag_core::image_upscale`) は、方針 §10 のとおり D2 で AI-Router のリポジトリへ移る。
- 範囲外で気づいたこと: `router/src/cli.rs` の試験が `Config` を全部の欄で書いており (F7 が編集中)、`[upscale]` の欄を足したので、`upscale: Default::default()` を 1 語足した。F7 の `admin.rs` の clippy 3 件は直していない。

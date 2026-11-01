# インデックスを AI-Router の窓と API に載せ替える (段 C2、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/done/ai-router-2026-11-01.md) の C2 (設計は §4 窓・§9 埋め込み)。前の段は [ai-router-client-and-capabilities-2026-11-01.md](ai-router-client-and-capabilities-2026-11-01.md) (C1: 「使える機能」を AI-Router の答えに)、AI-Router の側は [ai-router-arbiter-windows-2026-11-01.md](ai-router-arbiter-windows-2026-11-01.md) (R3: 窓)・[ai-router-embeddings-2026-11-01.md](ai-router-embeddings-2026-11-01.md) (R4)・[ai-router-services-api-2026-11-01.md](ai-router-services-api-2026-11-01.md) (R5)。利用者向けの文書は [docs/ai-router.md](../../ai-router.md) の「インデックスと検索 (段 C2)」と [docs/ai-features.md](../../ai-features.md)。

## 何が起きていたか

C1 で「出すか」は AI-Router の答えで決まるようになったが、AI サービスを呼ぶ所はまだ RAG-System の表の行を直に呼んでいた。インデックスは、バックエンドの調停役 (`GpuClient`) からグループを借り、グループ中のモデルを入れ替え、チャットが来ると項目の切れ目で譲っていた。埋め込みは同じ機械の llama-server (かローカルの CLI) に直に頼み、検索の問い合わせも同じ。埋め込みのモデルが変わっても、古いベクトルの上に新しいベクトルを重ねて検索が静かに壊れた。

## 何を変えたか

### 窓 (`workers/stage_batch.rs`、書き直し)

`StageRunner` を、グループの借り出しから AI-Router の窓に替えた。

- ステージごとに、キューの件数と一番古い 1 件の待った秒 (`QueueClient::depth`、新設) を添えて窓を頼む (`wait_seconds: 0`)。順番が来なければ何も claim せず (`Blocked`)、ループが 3 秒ごとに頼み直す。需要は AI-Router が 1 分覚えるので、頼み直すことが順番を保つ
- 窓をもらってから `AI_INDEX_BATCH_SIZE` 件まで claim し、窓の下 (`X-AI-Window`、`batch`) で 1 項目ずつ処理する。窓の更新 (20 秒ごと、残りの件数と古さつき) は `HeldWindow` (`services/index_router.rs`) の裏のタスクが続け、`yield` か期限切れ (404) を旗に立てる
- 処理側は項目の切れ目で `WindowTurn::must_stop()` を見る。立っていれば、手元の 1 項目を終え、始めていない項目を試行回数を使わずにすぐキューへ返し (`release_unfinished`)、窓を返す。キューが空になるまで、同じ窓で続けて claim する
- 行 (`StageWork`): AI-Router の `capabilities` の、その系統で落ちていない最初の行。行が無い・スイッチが切れているなら `NoRow` (ワーカーが片づける)、行が全部落ちている・AI-Router に届かないなら `Down` (60 秒の遅延つきでキューに戻し、試行回数は使わない)
- 外したもの: グループの借り出し・同じグループのモデルの入れ替え (`take_model` / `give_model` / `yield_to_chat`)・グループの競合の並べ替え・分け前の計算・ワーカーが持っていた調停役のクライアント (`impl GpuClient for BackendClient`)・ワーカー起動と停止での `release_holder`

### 段の処理を AI-Router の API に

| 段 | 呼び方 | 縮める形 |
| --- | --- | --- |
| キャプション (RAG・動画のフレーム) | 窓 `{work: {model}}` の下の `POST /v1/chat/completions` (`index_router::ChatRoute`) | 今のまま (長辺 1536 に縮めた写し。動画のフレームは `CAPTION_FRAME_EDGE`) |
| OCR | `RouterClient::ocr` | 今のまま。座標は送った画像の比率 |
| 文字起こし | `RouterClient::transcribe` | 16 kHz モノラルの FLAC。15 分ずつの区間に切り、時刻を足して繋ぐ |
| 顔・CLIP (写真) | `RouterClient::faces`・`clip_images` (12 枚か 48 MB ずつ) | 今のまま (長辺 1536 の静止画、256 のフレーム) |

- キャプションの行は、RAG-System の割り当て (`ai_assignments.caption`) の行のうち、AI-Router にも同じ id の行があり、落ちておらず、画像を読めるもの。窓は `{work: {model: 行の id}}` で頼み、呼びは窓の行の名前で行う
- 呼びが失敗したとき、AI-Router かそのサービスが落ちているなら、残りは試行回数を使わずに待つ (今までの「サービスが落ちたら残りを返す」と同じ)。落ちていなければ、その項目の失敗として数える
- 要求は 1 回に 1 つしか送らない。窓の同時件数 (`max_in_flight`) を超えることはない
- 動画の顔・フレームの時刻 (`frame_ms`): AI-Router の顔の API は受け取らず、すべての顔が「フレーム 0」で返る。時刻は呼び手が切ったものなので、呼び手が結果に付け直す (`photo_index_worker::restore_frame_times`)

### 埋め込みと記録 (`services/index_router.rs`、`workers/rag_index_worker/embedding.rs`)

- インデックスの埋め込みは、AI-Router の埋め込みの行の窓 (常駐なのですぐ出る) の下で `POST /v1/embeddings`、16 件ずつ、`batch`。窓は使われなくなって 30 秒で返す
- 最初のベクトルを作ったとき、モデルの名前 (`/v1/embeddings` の答えの `model`) と次元を `system_kv` の `rag_embedding_record` に記録する。ワーカーは別のプロセスなので、バックエンドの `GET`・`POST /api/v1/worker/embedding/record` で読み書きする (すでにある記録と違うものは 409 で書かせない)
- 記録と違うとき: ワーカーは親タスク (インデックス・削除・名前の変更) を取らずに待ち (`IngestionGate`)、新しいベクトルを作らない。検索は問い合わせの埋め込みを頼まない。照合は 2 段で、先に `capabilities` の行の `model` で見て、頼むたびに答えの `model` とベクトルの長さでも見る
- 管理者の「再インデックスを始める」: `POST /api/fs/ai/embedding/reindex` (管理者のみ)。埋め込みを 1 回頼んで次元を知り、RAG のコレクションを新しい次元で作り直し (`Qdrant::recreate_collection`)、全ファイルの `rag_index_state` を消し (reconcile が全部を拾う)、記録を新しいモデルにする。キャプション・OCR・文字起こしの結果は残っているので、モデルを呼び直さず埋め込み直すだけ
- 設定画面の AI-Router の欄 (`AiRouterPart`): 埋め込みの状態 (`AiRouterStatus.embedding`: `compatible`・`unrecorded`・`changed`) が `changed` のとき、警告と「再インデックスを始める」ボタンを出す

### 検索の問い合わせ

- RAG の検索 (`search::rag::embed_queries`): `interactive` で `POST /v1/embeddings`。AI-Router に届かない・埋め込みの行が無い・モデルが記録と違うとき、ベクトルを得られず、結果に `variant_errors` (`stage: embedding`) が付く
- 写真の検索 (`services::clip::encode_texts`): `interactive` で `POST /v1/clip/text`。写真の検索は、CLIP・キャプション/OCR のベクトル・字句 (FTS5 の BM25) を融合しているので、AI-Router に届かないときは字句だけで答える

### キューの深さ (`QueueClient::depth`)

窓に件数と古さを伝えるために、キューの操作を 1 つ足した (`tasks/depth`: 取れる件数と一番古い 1 件の待った秒)。`TaskQueue` と、ワーカーの HTTP のクライアントの両方が実装する。

## 判断

- **窓は 1 ステージに 1 つ、要求は 1 項目に 1 つ**。方針の文は「窓の同時件数だけ取る」と読めるが、顔・CLIP は 1 要求に最大 12 枚を載せるのが GPU の効率の要で、同時件数ぶんの件数だけ claim すると要求が小さくなる。要求の数を同時件数以下に保つことで、窓の取り決めは守る
- **claim は窓をもらってから**。claim が先だと、窓を待つあいだ貸し出し (lease) が減り、`yield` で返す件数が増える
- **埋め込みの窓は遅延して開き、使われなくなって閉じる** (`EmbeddingRuntime`)。親タスクの仕上げ・名前の変更の再埋め込み・再インデックスが、同じ窓を使う
- **記録は `system_kv`**。スキーマを変えない (形の違う DB は開くときに止まるため)。Qdrant の側に置くと、コレクションの中身 (検索・走査・件数) に記録の点が混ざる
- **文字起こしは区間で送る**: `RouterClient::transcribe` の待ちは 600 秒固定で、1 時間の音声は超えうる。15 分ずつなら 1 回の要求は収まる。区間の境目で、1 語ほどが切れうる
- **ChatRoute を `index_router` に置いた**: クライアントの crate に `chat` が無く、`router/` に触れない決めのため。C3 が `chat` を足したら寄せる

## 確かめたこと

(`HEAD` の写し + この段のファイルを別の `CARGO_TARGET_DIR` で組んで確かめた。作業ツリーは C3 の書きかけで組めなかったため)

- `cargo clippy --workspace --all-targets -- -D warnings`: 0 件
- `cargo test -p fs --lib`: 1644 件が通る。落ちた 7 件のうち、前から落ちる 3 件 (`a_child_cannot_read_the_workers_environment`・`a_job_reserves_the_disk_until_its_work_is_over`・`pdftotext_and_soffice…`) のほかは、すべて C3 の書きかけ (`ai_chat/router_tests.rs`・`fake_turns.rs`・`turn_driver`) への番人の指摘で、この段のものではない
- `cargo test -p rag-core --lib`: 522 件が通る。落ちるのは前からの `converter_sandbox` の 1 件と、C3 の書きかけへの `save_inode_is_only_called_where_inodes_are_made` (rag-core は変えていない)
- `cargo test -p ai-router-client`: 7 件
- 新規の試験:
  - `index_router` 8 件: 記録の照合・窓が更新され `yield` と期限切れで止まり返すと伝える・窓の無い `batch` の呼びは断られる・検索の問い合わせが `interactive`・モデルが違う/大きさが違う/行が無い/届かないときのふるまい・記録は上書きされない
  - `stage_batch` 5 件 (偽の AI-Router): 窓の下で処理し返す・窓を頼み直す (204)・`yield` で手元の 1 項目を終え残りが即キューに戻る・AI-Router が落ちていれば何も claim しない・行が無い/落ちている
  - `rag_index_worker` 7 件: 窓の下で 16 件ずつ埋め込み記録する・モデルが変わると止まり再インデックスで戻る・行のモデルが違えば何も頼まない・段の行の選び方 (キャプションの行・スイッチ・落ちている行)・キャプション・OCR・文字起こしが窓の下に `batch` で届く・15 分ずつの区間
  - `photo_index_worker` の既存 3 件 (サービスを落とす入力の数え方) を AI-Router の形で通す。新規 2 件: 動画のフレームの時刻の付け直し・12 枚ずつ窓の下で送る
  - `services::clip` の 1 件を AI-Router の形に書き直した (`interactive`・窓なし・別のモデルのベクトルは使わず保たない)
- 画面: `tsc`・`eslint`・`vitest` (`Config`・`locales`)。新規の 1 件 (警告とボタンは `changed` のときだけ)

## dev での確かめ

`2bd8928c` の `git archive` を dev の `clean-src` でビルドし (`fs`・`rag_index_worker`、release、`--locked`)、`rag-backend`・`rag-index-worker` を入れ直した。本物の `rag-ai-router` (同じ機械、127.0.0.1:8700) とつないで確かめた。スキーマの変更は無い。

| 確かめたこと | 結果 |
| --- | --- |
| 文書・画像・音声のインデックス | RAG の reconcile が積んだ仕事が、キャプション・OCR・文字起こしの順に窓をもらって進んだ (`running a batch stage=caption row=… max_in_flight=1`・`stage=ocr`・`stage=transcription`)。画像 (`samune.png`) のキャプションは gemma で 24 秒 (`provider=ai-router`)、OCR は yomitoku (cuda) で 7 秒 (19 字)、別のセッションの音声 (`voice.wav`) の文字起こしは 6 秒 (`provider=ai-router`)。最後の埋め込みと Qdrant への登録まで通った (`embedding_provider=ai-router embedding_model=bge-m3`、3 点) |
| 埋め込みの記録 | 最初のベクトルで `rag_embedding_record` が `{"model":"bge-m3","dimension":1024}` になった |
| 写真のインデックス | 2 枚の写真の CLIP・顔の分析を消して再起動すると、バックエンドの写真ワーカーが `stage=face` の窓をもらい、2 枚とも `ready`・`image_embedding_model` が付いて戻った |
| 検索が答える | 写真の検索 (`POST /photos/search`) の `search_meta.retrievers` が `clip: 16`・`text: 1`・`lexical`。AI-Router の `rag-ai-router` を止めると、`clip` と `text` が `degraded` になり、字句のインデックスだけで答えた (語「samune」は 1 件)。起こし直すと戻った。設定の API (`/config/ai-backends`) の `router.embedding.state` は `compatible` |
| 埋め込みのモデルの食い違い | 記録を `old-model` に書き換えると、`router.embedding.state` が `changed` になり、検索の `text` が `degraded`、ワーカーが「the embedding or Qdrant does not answer; the files wait in the queue」と言ってインデックスの親タスクを取らなくなった |
| 再インデックス | `POST /api/fs/ai/embedding/reindex` が `{"dimension":1024,"files":83,"model":"bge-m3"}` を返し、記録が `bge-m3` に戻り、reconcile が 82 件を積み、約 2 分で `ok` 80・`partial` 2 (音声の無い動画 2 本の文字起こしの失敗。前から) に戻った |

後始末: 試験のために消した `rag_index_state` の行・画像のキャプション・文字起こしの記録は、再インデックスで作り直された。写真 2 枚の分析も戻った。ほかに dev に残した試験の資料は無い。**設定画面の警告とボタンを実際のブラウザで開いての確かめは未** (型・文言・試験までで、API は上のとおり確かめた)。窓の `yield` の本物の AI-Router との通し (チャットが割り込んで窓が返る) も未で、偽の AI-Router の試験で確かめた。

## 残したこと・範囲外・決めてほしいこと

- **RAG の文書の検索は、字句の検索器を持たない。** AI-Router に届かない間、写真の検索は字句 (BM25) で答えるが、RAG の文書の検索は結果が空になる (今の検索は Qdrant のベクトルで候補を出し、字句で点を付け直す形)。方針の「BM25 だけで答える」を文書にも広げるには、字句の候補を出す所 (Qdrant の全文の索引か、SQLite の FTS5) を新しく作る必要がある。**決めてほしい**
- AI-Router の顔の API (`vision_api.rs`) と `RouterClient::faces` が、動画のフレームの時刻を受け取って渡すのが筋 (今は呼び手が付け直す)。`RouterClient::transcribe` に待ちの時間の引数があれば、区間に切らずに済む。`RouterClient` に `chat` があれば、`ChatRoute` は要らない。いずれも `router/` の変更で、この段では触れていない
- キャプションの行は RAG-System の割り当てと AI-Router の id の一致に頼る。段 C5 で割り当てを AI-Router の側に移すとき、あわせて決める
- rag-core の `http.rs` の `AI_SERVICE_FILES` に、消した `rag_index_worker/ai_services.rs` が残っている (rag-core を変えない決めのため)
- 調停役の GPU の部分 (`/api/v1/worker/arbiter/*`)・`embedding_native`・ローカルの `llama-embedding` の道・ベンチマークの埋め込みの測定は、C5 で消す。`common::embedding_profile` の検索のしきい値は、まだ手元の環境の埋め込みのモデルの名前で読む (AI-Router の行の `model` と同じ `bge-m3` なら同じ値)
- ダッシュボードの埋め込みの表示 (`ai_chat/status_payload.rs`) も、まだ手元のサーバーを見る (C5)

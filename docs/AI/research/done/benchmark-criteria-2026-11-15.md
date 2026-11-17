# AI のベンチマークの旧実装の判断基準 (調査)

調べた日: 2026-11-15 (書いた日は 2026-11-16 に変わった。ファイル名は依頼のまま)。読むだけで、どのリポジトリのコードも変えていない。
事実だけを書く。どう作るかは別の plan で決める。

背景: AI-Router に測る機能を新しく作る。旧実装は RAG-System (`/home/riichi/Desktop/RAG-System-2`) の `apps/backend-rs/src/benchmarks/` にあり、コミット `64c70780` (2026-11-01 C5) で消えた。AI-Router 側の残骸 (行の欄 `benchmark`・`LlmClient::measure`) も 2026-11-15 に消した ([benchmark-leftovers-removed-2026-11-15.md](../../prs/benchmark-leftovers-removed-2026-11-15.md))。そのとき利用者は「ベンチマークは要らない」と言っていた。今回の依頼はその後に出たもの。

## 0. 先に言っておくこと (読み方)

- **引用の書き方。** 旧実装は、`git -C /home/riichi/Desktop/RAG-System-2 show 64c70780^:<パス>` で読める。以下では `RAG:` を `64c70780^:` の略として使う。行番号はその版のもの。
  - `mod.rs` = `RAG:apps/backend-rs/src/benchmarks/mod.rs` (1,944 行)
  - `heavy.rs` = `RAG:apps/backend-rs/src/benchmarks/heavy.rs` (375 行)
  - `llm.rs` = `RAG:apps/backend-rs/core/src/llm.rs`
  - `ai_backends.rs` = `RAG:apps/backend-rs/core/src/ai_backends.rs`
  - `upscale.rs` = `RAG:apps/backend-rs/src/services/user_jobs/upscale.rs`
- **旧実装に「合格/不合格のしきい値」「順位づけ」「既定の行を決める」「遅い行を外す」は、バックエンドのコードには無い。** あったのは次の 3 つだけ (2 と 3 に詳しく書く)。
  1. 失敗か成功か (`error` か `operational`)。成功の条件は「エラーなく答えが返った」だけで、速さの下限は無い。
  2. 打ち切り (タイムアウト)。超えたら失敗の文字を付けて `error`。
  3. 画面だけの 4 段の目安 (`benchmarkPerformance.ts`)。バックエンドは知らない。画面の色を決めるだけで、どの行を使うかには影響しない。
- 結果の数字は、バックエンドのどこでも行の選び方に使われていなかった (`git grep metric_value` が表示用と試験にしか当たらない。下の 3.4)。
- 画面側の 3 ファイル (`BenchmarkCard.tsx`・`benchmarkPerformance.ts`・`benchmarkText.ts`) は、`64c70780^` ではもう無い。コミット `a3688d96` (段 C5 の画面側) で消えたので、`a3688d96^` で読む。以下では `WEB:` を `a3688d96^:apps/frontend-web/src/components/` の略とする。
- サンプルのメディアは RAG-System の `benchmarks/` に今もある (`OCR.jpg` 960x540・`Face.jpg` 1280x810・`upscale.jpg` 960x638・`transcript.mp3` 32.9 秒)。AI-Router のリポジトリには無い。

## 1. 対象の種類ごとに何をどう測っていたか

旧実装は、起動時に 1 本の非同期タスクで、**1 項目ずつ順に** (並行しない) 測った (`mod.rs:1570-1732`)。順序は、LLM の行 (チャット既定の行が先頭、あとは表の順。`mod.rs:282-289`)、埋め込み、OCR、顔、画像検索のテキスト埋め込み、高解像度化、Whisper、重いサービスの行 (表の順)。

### 1.1 一覧

| 項目 (key) | 何を測る | 入力 | 測る回数・ウォームアップ | 打ち切り | 数値の単位 (`metric_label`) | 根拠 |
| --- | --- | --- | --- | --- | --- | --- |
| LLM の行 (`llm:<行 id>`、行ごとに 1 項目) | 短い 1 回の生成の速さ | プロンプトは `"Hi"` だけ。思考は最小 (`ThinkingAsk::Least`) | 1 回。ウォームアップなし。ただし、Ollama の足りないモデルは先に pull する。測った後に `unload` (Ollama の `keep_alive: 0`。ほかの系統は何もしない) | 120 秒 (`Duration::from_secs(120)`) | `tokens/sec` | `mod.rs:826-837`、`mod.rs:1576-1600`、`llm.rs:1044-1115` |
| 埋め込み (`rag_embedding`) | 1 文の埋め込み 1 回の時間 | `"RAG-AI startup benchmark sentence <uuid>"` の 1 文 | 1 回捨ててから 2 回目を測る (時計は 2 回目だけ) | 個別の打ち切りなし (`embedding_native` の既定に従う) | なし (時間 `duration_ms` のみ) | `mod.rs:839-865` |
| OCR (`yomitoku`) | 1 枚読む時間 | `OCR.jpg` | 1 回捨てて 2 回目を測る | 要求 120 秒。準備の待ちは 900 秒 | `images/s` = 1000 / ms | `mod.rs:867-897`、`mod.rs:652-657` |
| 顔 (`face_detection`) | 1 枚の顔検出の時間 | `Face.jpg` (`frame_ms: Some(0)`) | 1 回捨てて 2 回目を測る | 要求 120 秒。準備の待ちは 900 秒 | `images/s` | `mod.rs:912-943` |
| 画像検索のテキスト埋め込み (`photo_embedding`) | 8 つの検索語を 1 つの要求で encode する時間 | 日本語 6 語と英語 2 語 (`海辺の夕焼け` など。`mod.rs:164-173`) | 1 回捨てて 2 回目を測る | 要求 120 秒。準備の待ち 900 秒 | `queries/s` = 8 × 1000 / ms | `mod.rs:951-1002` |
| 高解像度化 (`image_upscale`) | 1 枚を大きくする時間 | `upscale.jpg` と既定モデル | 1 回。ウォームアップなし | 1 回の試行 120 秒 (デバイス × タイルの大きさの組み合わせで、メモリ不足なら小さいタイルで再試行) | なし (`duration_ms` のみ) | `mod.rs:595-607`、`upscale.rs:298-330`、`upscale.rs:491-532` |
| Whisper (`whisper`) | サンプルの文字起こしが、音の何倍速か | `transcript.mp3` を、インデックスと同じやり方で 16 kHz モノラルの FLAC に切り出したもの | モデルを先に読み込む (`load`、最大 600 秒。時計の外)。そのあと 1 回だけ。測った後に `unload` (120 秒) | 文字起こしの要求は 3600 秒 (実質、打ち切りなし) | `x real time` = 音の秒 / 経過秒 (小数 1 桁。0.001 秒を下限) | `mod.rs:1076-1110`、`heavy.rs:275-278`、`core/src/transcription.rs:163-172` |
| 読み上げ (`<service>:<row id>`、`Kind::Speech`) | 1 文の合成が、音の何倍速か | 声の一覧から日本語の声 (無ければ先頭) を選び、日本語なら「こんにちは。今日は良い天気ですね。」、そうでなければ `"Hello. This is a short test."`。速さ 1.0 | 1 回。モデルを先に読み込み (`load`、600 秒)、測った後 `unload` | 要求 600 秒、全体 15 分 (`JOB_TIMEOUT`) | `x real time` | `heavy.rs:177-186` |
| 音源の分離 (`Kind::Separation`) | 30 秒の音を分離する時間が、音の何倍速か | 自作の 44.1 kHz ステレオ WAV 30 秒 (220 Hz と 330 Hz の正弦波に少しのノイズ。`heavy.rs:132-160`)。モデルは、エンジンが並べる最初の 1 つ | 1 回。読み込みは時計の外 | 要求 600 秒、ジョブの完了待ち 15 分。終わったらジョブを消す | `x real time` (音は 30 秒) | `heavy.rs:187-206` |
| 画像生成 (`Kind::Image`) | 1 枚作ってジョブが終わるまでの時間 | `"a red circle on a white background"`、512x512、1 枚、seed 1 | 1 回 | 要求 600 秒、ジョブ 15 分 | なし (`duration_ms` のみ) | `heavy.rs:207-217`、`heavy.rs:260-271` |
| 音楽生成 (`Kind::Music`。`music-gen` と `yue2-turbo`) | ひとふしを作ってジョブが終わるまでの時間 | タグ `"piano, calm"`、歌詞 `"[Verse]\nla la la, the morning light\n"` (長さを指定できて、かつ歌詞なしにできるエンジンは歌詞なし)、長さを指定できるエンジンは 10 秒、seed 1、譜面なし (`plan: off`)、候補 1 | 1 回。`music-gen` はモデルを先に読み込み、測った後 `unload`。YuE2-Turbo は読み込みも降ろしもしない | ジョブ 15 分 | なし (`duration_ms` のみ) | `heavy.rs:225-257` |

補足 (事実):

- 旧実装の対象は、AI-Router の `ServiceKind` に近い言葉で言うと、**llm・embedding (RAG-System 側のローカル llama サーバー。AI-Router の埋め込み行ではない)・ocr・faces・clip・upscale・whisper・tts (`Family::Tts` の kokoro)・separation・image-gen・music**。`tts-wrapper`・`triposr`・`hyperflow` の 3 系統は、旧実装が作られた時点でまだ無かった (AI-Router で 2026-11-15 に入った)。
- 埋め込みは、`embedding_native` が RAG-System の中でローカルの `llama-embedding`/`llama-server` を呼ぶ経路 (`mod.rs:323-354`) で、「行」の埋め込みサーバーではない。行は `benchmark` 欄そのものを持たなかった (`ai_backends.rs:171-177`。`Family::Embedding` の欄は `Model` と `MaxParallel` だけ)。
- LLM の速さの出し方は 3 系統 (`llm.rs:1044-1115`、`llm.rs:1135-1141` の `stream_rate`):
  - Ollama: `eval_count / (eval_duration / 1e9)`。モデルの読み込みの時間は `eval_duration` に入らない。
  - OpenAI 互換 (llama-server): 応答の `timings.predicted_per_second`。無いときは下の公開 API と同じ計算。
  - 公開の API (Anthropic ほか): ストリームで受け、サーバーが数えた出力トークン数 ÷ 「最初の断片が来てから終わるまで」の時間。**出力が 2 トークン未満、または窓が 1 ms 未満なら速さを出さない** (`None`)。
  - 答えは返ったが速さが無いときは、エラーにせず `reason: no_speed` (`mod.rs:1382`)。
- OCR・顔・画像検索は、測る前に「ワーカーの準備」を最大 900 秒、5 秒おきに待つ (`mod.rs:37-38`、`mod.rs:756-822`)。この待ちは `ensure_loaded=true` の状態問い合わせ (モデルを実際に読み込ませる口) で行う。OCR は OCR 部分だけ、顔は顔の部分だけ、画像検索は「ワーカーが答える」だけを待つ (`mod.rs:712-754`)。401/403 は待たずに失敗 (`mod.rs:795-798`)、状態の答えが上限より大きければ待たずに失敗 (`mod.rs:803`)。
- 画像検索はさらに、ワーカーのモデルのベクトルの幅が Qdrant の `photo_clip_v1` コレクションの幅と違えば失敗にする (`mod.rs:972-990`)。測定とは別の健全性の検査が 1 つ入っていた。
- 「VRAM」は測っていない。旧ベンチマークの項目に VRAM の欄は無い。結果に付いたのは、使ったデバイス (`backend`: cuda・cpu など) と実行ファイル (`binary`) の名前だけ (`mod.rs:206-215`)。デバイスの出どころは、OCR は応答の `device`、顔は状態の `face.device`、埋め込みは `report.device`、高解像度化は試行したデバイス、Whisper は文字起こしの答えの `device` (`mod.rs:889-896`、`mod.rs:941`、`mod.rs:1100-1108`)。
- 「初回トークンまでの時間 (TTFT)」も測っていない。`FirstPiece` は最初の断片の時刻を取るが、速さの計算の起点にだけ使い、結果には出さない (`llm.rs:1117-1131`)。
- 全項目、**繰り返しの平均・中央値・外れ値の除外は無い**。測る回数は 1 回 (ウォームアップを捨てる項目は 1 + 1 回)。

## 2. 結果の「判断基準」

### 2.1 バックエンドの状態

項目 (`StartupBenchmarkItem`、`mod.rs:41-76`) の `status` の値と意味:

| status | 意味 | 根拠 |
| --- | --- | --- |
| `pending` | 測る予定で、まだ | `mod.rs:438` ほか (seed) |
| `running` | 測っている | `mod.rs:1370-1375` |
| `operational` | エラーなく答えが返った。速さの良し悪しは問わない | `mod.rs:1377-1398` |
| `error` | 失敗 (`error` に文字列)。ただし `enabled=false` の項目に失敗が付くときは `disabled` のまま | `mod.rs:1400-1409` |
| `disabled` | 測らない。理由は `reason: off` (管理者が切った) など | `mod.rs:438-451` |

全体 (`StartupBenchmarksSnapshot.status`): `pending` (最初) → `running` → `complete` (全項目を回し終えた。失敗があっても `complete`)。`RAG_STARTUP_BENCHMARKS=off` のときは `skipped` (`mod.rs:1551-1557`、`mod.rs:1728`)。

項目の補助の欄: `reason` (`off`・`no_speed`)、`billed` (公開の API の行で、測るたびに課金される。`mod.rs:73-75`)、`label` (LLM の行・重い行は自分で名乗る)、`detail`、`error`、`backend`、`binary`。

### 2.2 しきい値・点数の式

**バックエンドには無い。** 画面にだけ、4 段の目安があった (`WEB:Dashboard/benchmarkPerformance.ts:16-104`)。段は 3 (最も良い) から 0。「低いほど良い」は `value <= しきい値[0]` なら 3、`<= [1]` なら 2、`<= [2]` なら 1、それ以外は 0。「高いほど良い」は不等号が逆。

| key | 何で採点するか | しきい値 (3 / 2 / 1。これを超えると 0) |
| --- | --- | --- |
| `llm:*` (と旧 `ollama`・`openai`・`anthropic`) | `metric_value` (tokens/sec)、高いほど良い | 100 / 50 / 30 以上 |
| `rag_embedding` | `duration_ms`、低いほど良い | 30 / 70 / 160 ms 以下 |
| `image_upscale` | `duration_ms` | 2,000 / 5,000 / 12,000 ms 以下 |
| `whisper` | `duration_ms` | 15,000 / 30,000 / 90,000 ms 以下 |
| `face_detection` | `duration_ms` | 300 / 600 / 900 ms 以下 |
| `photo_embedding` | `duration_ms` (8 クエリ 1 要求) | 150 / 400 / 1,000 ms 以下 |
| `yomitoku` | `duration_ms` | 4,000 / 7,000 / 10,000 ms 以下 |
| 読み上げ・分離・画像生成・音楽生成 (`<service>:<id>`) | **採点しない** (`default: return undefined`) | なし |

この表について分かること (事実):

- 段のラベルは「遅い・普通・快適・とても快適」の 4 つ (`dashboard.benchmarks.performance.*`。`WEB:Dashboard/BenchmarkCard.tsx:89-94`)。
- 段は画面の飾りで、保存もされず、API にも出ない。`BenchmarkCard` は「所要時間で点数を付け、数値は並べて出すだけ」と、PR の記録に書いてある (RAG-System の `docs/AI/prs/benchmark-figures-2026-10-28.md`)。
- Whisper の段は `duration_ms` (サンプル 32.9 秒の文字起こしの経過時間) で採点している。2026-10-28 に Whisper の数値が `x real time` に変わった後も、段のしきい値は `duration_ms` のままだった。つまり段のしきい値 15 / 30 / 90 秒は、サンプルの長さ (32.9 秒) を前提にした値で、サンプルを替えるとそのまま使えない。
- 画面の「点数」は、同じ種類の行の間の順位づけには使われていない (1 項目ずつ独立に採点する)。

### 2.3 使う / 外すの判断

- 「この行を既定にする」「遅すぎるので外す」に当たる処理は、旧バックエンドに無い。LLM の行を何に使うか (チャット・キャプション・字幕の翻訳) は、管理者が決める割り当て (`AiAssignments`、`ai_backends.rs`) で、ベンチマークの結果を読まない。
- 行を選ぶ規則 (`row_choice`) の順は、(1) 直近の死活の巡回で落ちていた行は最後、(2) 仕事 (使用中) の少ない GPU グループの行、(3) 表の順。速さは入っていない。AI-Router の今の `row_choice` (`core/src/row_choice.rs:1-22`) と `router/src/calls.rs:86-122` (`pick_row`) も同じ作りで、`Up` > `Unknown` > `Down` の順 (`calls.rs:112-116`)。
- 唯一「使えなくする」方向の判断は、測る側の入口にある:
  - 測るか測らないか (下の 2.4)。
  - 項目を作らない: 表に whisper の行が無いか、文字起こしがオフなら Whisper を測らない (`mod.rs:410-420`)。OCR・顔・画像検索・高解像度化も、機能のスイッチ (`yomitoku_ocr_enabled` など) がオフなら測らない (`mod.rs:368-408`)。
  - 画像検索の「モデルの幅がコレクションと違う」を失敗にする (上の 1.1 の補足)。

### 2.4 「測るか」の判断 (行の `benchmark` と `benchmark_by_default`)

- 行の欄 `benchmark: Option<bool>` (`AiEndpoint`)。`benchmark_by_default` は系統ごとの既定 (`ServiceTraits`)。測るかを決める場所は 1 か所 (`ai_backends::benchmarks(row)`、`ai_backends.rs:212-214`):

  ```
  (系統が Benchmark 欄を持つ) && row.benchmark.unwrap_or(benchmark_by_default(row))
  ```

- `benchmark_by_default(row)` (`ai_backends.rs:205-207`): 「系統の既定が true」かつ「行の URL が公開の API (`RowReach::HostedApi`) でない」。
- 系統の既定 (`ai_backends.rs:161`): `ImageGen`・`MusicGen`・`Yue2Turbo`・`Embedding` が false、それ以外は true。LLM の 3 系統は true (`ai_backends.rs:147`)。ただし URL が公開の API の行 (OpenAI の本家・Anthropic) は、系統が true でも既定は false。
- 理由 (PR の記録): 公開の API は呼ぶたびに課金される・時間が回線の遅れを含む (`benchmark-switch-2026-10-24.md`)。生成系は重いので既定で測らない (`heavy.rs:1-6`)。
- 管理者が `benchmark: true` にした公開 API の行は測り、`billed: true` を付けて画面が「測るたびに課金されます」と出した (`mod.rs:301`)。
- OFF の行も項目として残り、`status: disabled` と `reason: off` を持つ (`mod.rs:296-304`、`heavy.rs:112-128`)。画面の「測っていない」の理由は 3 つに絞られた: 管理者が切った (`off`)・速さが返らない (`no_speed`)・失敗 (`error`)。「つながらない」を別の状態にせず、失敗の文に任せた (`benchmark-switch-2026-10-24.md`)。
- 欄を持つ系統 (`ai_backends.rs:166-177`): LLM の 3 系統・ImageGen・MusicGen・Yue2Turbo・Separation・Whisper・AiWorker・Tts (それ以外の既定の `_ => vec![Benchmark]` に当たるもの)。Embedding は持たない。

### 2.5 失敗の分類・タイムアウト・GPU の取り合い

失敗は区別されず、`error` の 1 種類で、理由は `error` の文字列。文字列の出どころ (種類と確定できるもの):

- つながらない・HTTP エラー・応答が上限を超える (応答を上限まで読む `AI_RESPONSE_MAX_BYTES`・状態は `AI_STATUS_MAX_BYTES`。SE-60 の試験)。
- 準備が時間切れ: `AI worker did not become ready within 900s ...` (`mod.rs:817-821`)。
- 鍵の拒否 (401/403): 待たずにすぐ失敗 (`mod.rs:795-798`)。
- 重い系: `<名前> took more than 15 minutes` (`heavy.rs:172`、`heavy.rs:256`)。ジョブの失敗はジョブの文言 (`failure()`)。エンジンが失敗しても、`unload` は呼ぶ (`heavy.rs:171`、試験 `an_engine_that_fails_is_an_error_and_is_still_let_go_of`)。
- 声や分離モデルの一覧が空: `the engine lists no voice` / `the engine lists no model` (`heavy.rs:179`、`heavy.rs:193`)。
- 画像検索の幅の食い違い (上述)。
- 顔の応答の先頭の結果に `error` があれば、その文 (`mod.rs:935-937`)。

タイムアウトの一覧は 1.1 の表を見る。LLM 120 秒、OCR/顔/画像検索の要求 120 秒・準備 900 秒、重い系は読み込み 600 秒・要求 600 秒・全体 15 分、高解像度化は 1 試行 120 秒、Whisper の読み込み 600 秒・文字起こし 3600 秒。

**GPU の取り合い・同時に走らせない条件。**

- `heavy.rs` の役割は、重いサービス (読み上げ・分離・画像生成・音楽生成) の測り方を決めるだけで、GPU の調停はしない。調停の仕組み (アービター・リース) は呼んでいない (`mod.rs` の `arbiter` は Whisper の音声切り出しの `MediaJobClass::Index` 1 か所だけ。`mod.rs:1088`)。
- 同時に走らせない仕組みは「1 つのタスクで順に回す」だけ (`mod.rs:1573-1574` の注釈: 「1 行ずつ。1 つの GPU で 2 つ走らせると互いを測ってしまう」)。
- 測った後にモデルを降ろす: LLM は `client.unload()` (`mod.rs:1598`)、AI サービスは `service.unload` (`heavy.rs:171`、`mod.rs:1097`)、`music-gen` も降ろす。YuE2-Turbo と埋め込みサーバーは降ろさない/降ろせない。理由は、起動直後にインデックスのワーカーが GPU を欲しがるから (`mod.rs:1585-1588`)。
- 古い走りの打ち切り: 設定を保存すると新しい走り (世代 `generation` +1) が始まり、古い走りは、**次の項目の前に**自分の世代を見て、変わっていれば黙って終わる (`mod.rs:233-250`、`mod.rs:1580`、`1603` ほか)。実行中の 1 項目の通信は止めない。したがって、古い項目の測定が走っている間に新しい走りが別の項目を始める重なりは、コードの上ではあり得る (確かめてはいない)。
- 走る時機のほかの条件: `ai_processing_enabled` がオフなら埋め込みを測らない (`mod.rs:338`)。

## 3. 結果の保存形式と使われ方

### 3.1 保存

- **メモリ**: `StartupBenchmarks` の `snapshot` (`RwLock`) と `generation` (`AtomicU64`)。1 項目測るごとに公開される (`mod.rs:217-250`)。
- **ディスク** (再起動をまたぐ): `system_params` の `startup_benchmarks_snapshot` (RAG-System の DB の表) に、JSON の `PersistedBenchmarks { signature, saved_at, snapshot }` を 1 つ (`mod.rs:1477-1525`)。履歴はない。最新 1 つだけ。
- 保存の条件: 走りが `complete` になり、かつ**有効な項目に `error` が 1 つも無い**とき (`has_failed_item`。`mod.rs:1505-1510`、`mod.rs:1729-1731`)。失敗を含む走りは画面に出すが保存しない。理由: 通りすがりの失敗 (ワーカーがまだ起動中・GPU が混んでいた) が 7 日使い回されたため (PA-136)。
- 署名 (`signature`): 種の snapshot 全体 (どの項目が有効か・ラベル・detail・モデル名・バイナリ) に、OCR/顔/CLIP/Whisper の URL と、重い行の URL の一覧を足した JSON (`mod.rs:1541-1549`)。行を足す・URL を替える・モデルを替える・`benchmark` の切り替えを替えると署名が変わり、測り直しになる。**行を 1 つ足しても、項目単位でなく全項目が測り直される** (`llm-rows-in-benchmarks-2026-09-21.md`)。
- 有効期間: 7 日 (`PERSISTED_SNAPSHOT_TTL`、`mod.rs:1479`)。

### 3.2 いつ走るか

- 起動時: `app/workers.rs:131-133` の `WorkerSpec::new("startup-benchmarks", Kind::Once, ...)` が `spawn_startup_benchmarks` を 1 回呼ぶ (`RAG:apps/backend-rs/src/app/workers.rs`)。
- 設定を保存したとき: `api/config.rs:170-171` が毎回呼ぶ。保存のたびに新しい走り (世代 +1) になる。
- 環境変数 `RAG_STARTUP_BENCHMARKS` (`mod.rs:1453-1475`):
  - `auto` (既定): 署名が同じで 7 日以内の保存があれば測らず、それを使う。なければ測る。
  - `always`: 起動と設定の保存のたびに測る。
  - `off` / `false` / `0` / `disabled`: 測らない。種の項目を `skipped` で出す。
- これが「毎回全部のモデルを読み込むので、Python ワーカーの遅延読み込みとアイドル時の解放を台無しにする」ため、2026-09-19 に「署名つきの保存と使い回し」が入った (`mod.rs:1527-1534`)。

### 3.3 どこから読まれたか

| 読み口 | 内容 | 根拠 |
| --- | --- | --- |
| `GET /api/fs/ai/status` の `benchmarks` (管理者だけ。それ以外は `None`) | スナップショット全体 (`status` と `items`) | `RAG:apps/backend-rs/src/ai_chat/status_payload.rs:8-38`、`:316`、`api/mod.rs:671` |
| `GET /api/fs/config/ai-backends` の各行の `benchmark` と `benchmark_default` | 行ごとに「最後に測った結果の項目」(`row_item_key` で行と項目を突き合わせる。LLM 行は `llm:<id>`、重い行は `<service>:<id または表の位置>`、その他は 1 サービス 1 項目 `SERVICE_ITEMS`) と、既定の切り替え | `RAG:apps/backend-rs/src/api/ai_backends.rs:60-82`、`:134-159`、`:209`; `mod.rs:260-277` |
| ダッシュボードの `BenchmarkCard` | 項目ごとのカード: 状態の色・デバイスのバッジ・detail・error・課金の注意・所要時間 ms・数値と単位・4 段の目安 | `WEB:Dashboard/BenchmarkCard.tsx`、`Dashboard.tsx:495-505` (全体の状態と完了数 = `operational` の数) |
| 設定の表の「ベンチマーク」の欄 (`benchmarkChip`) | 短いチップ: 数値があれば `<数値> <単位>`、`no_speed`・失敗・実行待ちの言葉、数値が無くて時間だけあれば `<秒> s`。`off` の行は何も出さない | `WEB:Config/AiBackends/benchmarkText.ts:15-34` |

- 表示のための `metric_value` の丸め: 画面で `toFixed(1)`。Whisper・分離・読み上げの `x real time` は、バックエンドで小数 1 桁に丸める (`heavy.rs:276`)。
- 結果が行の選び方・既定・並べ替え・自動の切り替えに使われた箇所は、バックエンドに無い (`git grep -n "metric_value\|startup_benchmarks" 64c70780^ -- apps/backend-rs ':!apps/backend-rs/src/benchmarks'` が、表示用の読み口 (`status_payload.rs:316`・`api/ai_backends.rs:134`) と試験にしか当たらない)。

### 3.4 実際の数値の例 (dev、2026-10-28 の記録)

ollama 110.7 tokens/sec・Whisper 13.6 x real time・OCR 1.8 images/s (322 ms〜340 ms)・顔 5.6 images/s (141〜147 ms)・CLIP 615.4 queries/s・読み上げ 4.1 x real time・分離 3.0 x real time。落ちていた機械の行は「計測失敗」。(`benchmark-figures-2026-10-28.md`、`architecture-review-benchmarks-2026-10-18.md`)。

## 4. 今の AI-Router の対応物

AI-Router (`/home/riichi/Desktop/ai-router/apps/backend-rs`) の現状 (2026-11-15):

- エンドポイントの系統 (`Family`、`contract/src/ai_services.rs:28-`) と、依頼の種類 (`ServiceKind`、同 `:89-`、`of_service` は `:135`)。
- `deploy/ai-services.json` の 16 サービス: ollama・openai・anthropic (llm)、whisper (whisper)、yomitoku・face・clip (ai-worker)、kokoro (tts)、separator (separation)、image-gen、music-gen、yue2-turbo、tts-wrapper、triposr、hyperflow、embedding。
- 行の欄 `benchmark`・`benchmark_by_default`・`LlmClient::measure` は消えている (`rg -i benchmark core/src router/src contract/src llm-wire/src` は `core/src/http.rs:701`・`:903` の `startup_benchmarks.rs` という史実の語 2 か所だけに当たる)。

### 4.1 種類ごとの表

「旧」は旧ベンチマークの対象だったか。「呼び出し口」は AI-Router の中で、その種類を呼べる入口 (外向けの HTTP と、内部のクライアント)。

| 種類 (`ServiceKind` / 行の service) | 旧ベンチマークの対象 | 外向けの入口 (`router/src/api.rs:122-145`) | 内部のクライアント | 備考 |
| --- | --- | --- | --- | --- |
| llm (`ollama`・`openai`・`anthropic`) | 対象 (行ごとに 1 項目) | `POST /v1/chat/completions`・`/v1/messages`、`GET /v1/models` | `llm-wire/src/llm.rs`: `LlmClient::chat` (`:1051`)・`facts` (`:887`)・`residency` (`:1239`)・`unload` (`:1261`) | 旧の `measure` は消えた。`chat` は `AssistantReply` に `usage` (prompt/completion のトークン数) を返す。llama-server の `timings` は `openai_compat.rs:394-395` の `ChatReply.timings` まで来るが、`AssistantReply` (`llm.rs:560-`) には持ち上がらない |
| embedding (`embedding`) | 旧は RAG-System のローカルの llama (行ではない) を測った。行は対象外 | `POST /v1/embeddings` | `core/src/embedding_server.rs` の `EmbeddingServer::embed` (`:129`)・`probe` (`:107`)。ほかに `core/src/embedding_service` (`/api/ai/*` を話す) | 行の欄は `Model`・`MaxParallel` だけ |
| whisper (`whisper`) | 対象 | `POST /v1/audio/transcriptions` | `core/src/ai_service_client/mod.rs:260` の `AiService::transcribe`・`load` (`:162`)・`unload` (`:171`)、`core/src/transcription.rs` (音の切り出し)、`core/src/whisper_service` | 外向けの要求は 3600 秒 (`audio_api.rs:45`) |
| ocr (`yomitoku`) | 対象 | `POST /v1/ocr` | `AiService::ocr` (`mod.rs:187`) | `vision_api.rs:41-42`: 作業 600 秒・テキスト 120 秒 |
| faces (`face`) | 対象 | `POST /v1/faces` | `AiService::faces` (`mod.rs:199`) | |
| clip (`clip`) | 対象 (テキストの encode だけ) | `POST /v1/clip/image`・`/v1/clip/text` | `AiService::encode_text` (`mod.rs:270`)・`embed` (`mod.rs:205`) | 旧はテキスト側だけ。画像側は測っていない |
| tts (`kokoro`、`Family::Tts`) | 対象 (「読み上げ」) | `POST /v1/audio/speech` | `core/src/ai_service_client/speech.rs` の `SpeechEngine`、`heavy.rs:236-296` の `AiService::voices`・`speech` | |
| tts (`tts-wrapper`、VOICEVOX/COEIROINK) | 対象外 (旧に無い系統) | 同じ `/v1/audio/speech` | `core/src/ai_service_client/tts_wrapper.rs:335` `voices`・`:375` `speech`・`:420` `unload` | `SpeechEngine` が両系統を 1 つにまとめる (`speech.rs:20-76`)。キーは `X-API-Key`、URL は私設アドレスだけ |
| separation (`separator`) | 対象 (30 秒の音) | `POST /v1/jobs` (`kind: "separation"`) | `heavy.rs:296` `separation_models`・`:308` `separate`・`:413` `await_job`・`:398` `delete_job` | 1 行に複数モデル (`allowed_models`)。旧は先頭 1 つだけ測った |
| upscale | 対象 (表の行ではなく、機械の上のプログラム) | `POST /v1/jobs` (`kind: "upscale"`) | `router/src/upscale.rs` (realesrgan-ncnn-vulkan を直接動かす。大きいタイルから、メモリ不足なら小さいタイルで再試行) | 行は無い。旧は 1 試行 120 秒、AI-Router は 1 試行 `ATTEMPT_LIMIT` = 30 分 (`upscale.rs:64`) |
| image-gen (`image-gen`) | 既定では対象外 (行が `benchmark: true` にしたときだけ測った) | `POST /v1/images/generations` (`image_api.rs`。`START_TIMEOUT` 120 秒) | `heavy.rs:332` `generate_image`・`:385` `job`・`:398` `delete_job` | |
| music (`music-gen`・`yue2-turbo`) | 既定では対象外 (同上) | `POST /v1/jobs` (`kind: "music"`・`"cover"`) | `core/src/ai_service_client/music.rs` の `MusicEngine` (`:83` `for_row`・`:99` `capabilities`・`:118` `start`・`:168` `await_done`・`:222` `finish`) | 能力 (`MusicCapabilities`) で長さの指定・歌詞なしの可否が分かる |
| video-gen (`hyperflow`) | 対象外 (旧に無い系統) | `POST /v1/jobs` (`kind: "video"`) | `core/src/ai_service_client/hyperflow.rs`: `state` (`:365`)・`submit` (`:462`)・`job` (`:510`)・`await_job` (`:576`)・`fetch_output` (`:627`)・`unload` (`:385`) | 長さの上限は行の `max_duration` (既定 6 秒、`config.rs`) |
| mesh-gen (`triposr`) | 対象外 (旧に無い系統) | `POST /v1/jobs` (`kind: "mesh"`) | `core/src/ai_service_client/triposr.rs`: `state` (`:218`)・`unload` (`:236`)・`generate` (`:261`。要求を開いたままにして、書き出しまでを 1 つの呼び出しで) | |
| search | 対象外 (行ではない。GPU を使わない) | `POST /v1/search` | `router/src/search.rs`・`web_search` | 測る対象にはならない種類 |

(画像生成の外向けの入口について: `router/src/api.rs:134` は `/v1/images/generations` の 1 つで、`/v1/jobs` の kind には `image` が無い。`jobs.rs:39-44` の kind は separation・upscale・music・cover・video・mesh。)

### 4.2 既存の「測りに近い」もの (別目的で、すでにある)

- 死活の巡回 (`router/src/liveness.rs:26-28`): 15 秒ごとに 1 回、1 サーバーにつき 2 秒の制限で probe。結果は `Health` (`state`・`latency_ms`・`busy`・`loaded`・`resident`)。これは「答えるか」で、生成の速さではない。
- VRAM: `router/src/vram.rs` が、Ollama の `/api/ps` の `size_vram` と、AI サービスの `/api/ai/status` の `vram_bytes` から、モデルが取る VRAM を知る (`vram.rs:1-40`)。値はアービター (`core/src/arbiter/models.rs`) の表に保存され (一度読んだ大きさは降ろした後も残す)、`GET /admin/arbiter` で見える。**VRAM は今の AI-Router に既にある数字**。旧ベンチマークは測っていない。
- エンジンの自己申告 (`router/src/engine_info.rs`): 音楽の能力・分離のモデル・声の一覧・CLIP のモデル名。

### 4.3 旧実装が対象にしなかった種類について、同じ考え方で測れるものと測り方の候補 (事実と選択肢。決めるのは別の段)

旧の考え方 (事実としての要約): 「サンプルの入力を 1 回送り、モデルを先に読み込んで時計の外に置き、成功までの時間か、成功したときの比 (実時間比・秒あたりの数・トークン/秒) を 1 つ出す。測った後にモデルを降ろす。重い系は既定オフ。」

| 種類 | 同じ考え方で測れるか | 測り方の候補 (選択肢) | 出入口・条件 (事実) |
| --- | --- | --- | --- |
| tts-wrapper | 測れる。`tts` の考え方がそのまま使える (`x real time`) | 声の一覧 (`voices`) から 1 つ選んで 1 文を合成し、WAV の長さ ÷ 経過秒。旧 (kokoro) と同じ文 | `SpeechEngine` がまとめて持つので、旧の `Kind::Speech` と同じ形で呼べる。URL は私設アドレス、キーは `X-API-Key` |
| image-gen | 測れる。旧が既定オフで残した種類 | 旧と同じ (512x512・1 枚・seed 1・短いプロンプト)。時間のみ。数値 (枚/秒) を足すか (1 枚なら時間の逆数) は選択肢。サイズは行の `max_image_side` の上限に収める必要がある (既定 1024) | `generate_image` は `RemoteJob` を返し、`await_job` で待つ |
| music-gen・yue2-turbo | 測れる。旧が既定オフ | 旧と同じ (ひとふし・10 秒・譜面なし)。秒あたりでなく時間。音の長さが分かるなら実時間比も出せるが、旧は出していない | エンジンの能力 (`length: duration` か) で、長さを指定する・歌詞を付ける、を変える。YuE2-Turbo は降ろせない (`can_unload = false`) |
| video-gen (hyperflow) | 測れるが旧に前例が無い。ジョブ型で、長さは `max_duration` (既定 6 秒) | 短い 1 本 (秒数は行の上限以下。1 つ目の絵ありとなし、のどちらかを選ぶ必要がある)。時間、または生成した動画の秒 ÷ 経過秒 | `submit`→`await_job`→`fetch_output` (WebM)。1 回の要求は私設アドレスの別の機械。課金されるかは行による |
| mesh-gen (triposr) | 測れるが旧に前例が無い | サンプルの 1 枚の絵から 1 回。時間のみ | `generate` は 1 回の呼び出しで書き出しまで。画像は、AI-Router の側にサンプルの絵が必要 |
| transcribe (whisper) | 旧が対象。手段は変わった | 旧: 32.9 秒のサンプルを FLAC にして `x real time`。今の入口は `/v1/audio/transcriptions` | 外向けの要求の制限 3600 秒 |
| upscale | 旧が対象 | 旧: 1 枚・既定モデル・時間のみ (1 試行 120 秒) | 今は `jobs` の 1 種。行ではないので、「行ごとの測定」の対象にならず、機械に 1 つ |
| embedding | 旧は行ではなくローカルの llama を測った | 1 文の `/v1/embeddings` を 2 回 (1 回捨てる)。時間のみ | `EmbeddingServer::embed` が使える |
| search | 測る意味が薄い (GPU を使わず、検索エンジンの SearXNG) | 測らない、または応答時間 | |

共通の選択肢 (事実と、決める必要があるもの):

- **数値の単位**を揃えるか: 旧は種類ごとに違った (tokens/sec・images/s・queries/s・x real time・時間のみ)。画面の段のしきい値も種類ごとに違い、生成系・読み上げ・分離は段なし。
- **ウォームアップ**: 旧は項目ごとに違った (捨てる: 埋め込み・OCR・顔・CLIP。モデルを先に読み込む: Whisper・読み上げ・分離・生成。なし: LLM・高解像度化)。
- **既定オフにする系統**: 旧は課金される公開 API と、重い生成系。
- **外へ出す口**: 旧は `/ai/status` の `benchmarks` と、行ごとの `benchmark` 項目。AI-Router に今 `/ai/status` は無い。管理者向けの口は `/admin/*` (`admin.rs:50-54`) と `/admin/arbiter` (`api.rs:145`)。

### 4.4 GPU の取り合いについて、今の AI-Router の事実

- 旧は、ベンチマークの呼び出しがアービターを通らなかった (上の 2.5)。AI-Router では、外向けの入口を通る呼び出しは、列を作って順番を待つ (`router/src/calls.rs:1-20` の冒頭)。
  - トークンの方針が使ってよい種類か。
  - 優先度の class を読む (`priority` か `X-AI-Priority`。`batch` は窓 `X-AI-Window` の中でだけ)。
  - その種類の行を選ぶ (`pick_row`)。
  - 行のスロットを待つ。
  - GPU グループの上のモデルの使用 (`use_model`) を待つ。
- ベンチマークを AI-Router の外向けの入口から呼べば、トークンの方針・優先度・窓・スロット・アービターの規則を受ける。AI-Router の中のクライアント (`AiService`・`LlmClient`・`SpeechEngine` など) を直に呼べば、それらを通らない (旧の RAG-System はこちらだった)。どちらを選ぶかは未決。
- 行の `row_takes_gpu` (`core/src/gpu_group.rs`) が、GPU を取る行か (URL が機械の内か) を決める。

## 5. 複数モデルを持つ 1 バックエンドを個別に測れるか (今の行の構造から)

行 (`AiEndpoint`、`core/src/config.rs`) の構造の事実:

- **LLM の行は 1 行 = 1 モデル**。`model: Option<String>` が 1 つ (`config.rs:63-67`)。`llm_models` (`config.rs:702`) は、`model` が空でない LLM の行ごとに `LlmModel` を 1 つ作る (`config.rs:469-`、`from_endpoint`)。
- 1 つの OpenAI 互換サーバー (複数のモデルを載せる llama-server のルーターモードなど) のモデルを別々に使うには、**同じ URL で `model` だけ違う行を並べる**。行の `id` は `derive_row_id(service, url, model)` の 12 桁 (`config.rs:243-253`)。同じサービス・URL・モデルの行は同じ `id` になり、取り込みでは同じ `id` が 2 行あると失敗する (`router/src/endpoints.rs:55-60`)。
- 呼ぶ側は、行を `id` で、またはモデル名で指す (`calls.rs:94-100`)。モデル名で指して、同じモデル名の行が複数あるとき、落ちていない行を先に選び、無ければ先頭 (`by_model`、`calls.rs:96-99`)。モデル名での指定は曖昧になり得る (サーバーが違う、同名のモデル)。`id` は一意。
- 死活は URL (とサービス) ごと (`liveness.rs`)。同じサーバーの複数の行は 1 回の probe にまとまる (旧の記録 `llm-rows-in-benchmarks-2026-09-21.md`)。
- アービターのモデルの鍵 `ModelKey { group, service, model }` (`core/src/arbiter/models.rs:54-58`、`gpu_group.rs:50-60`)。LLM の行は `(group, service, model)` で、**同じサーバーの複数のモデルは別々のモデルとして数える**。LLM 以外の行は `model` が空 (行の鍵は `(group, service, "")`)。
- 並列の数 `max_parallel` は LLM の行ごと (`config.rs` の `AiEndpoint::max_parallel`)。
- 同じサーバーの別モデルを測るときの注意 (事実): llama-server のルーターモードでない OpenAI 互換サーバーは「モデルを降ろせない」ので、`needs_group_alone` で GPU グループを 1 行だけで使う (`ai_backends.rs:100-102`)。`router_mode: true` の行だけが降ろせる (`ai_backends.rs:111-113`、`llm-wire/src/llm.rs:359-` `release_model`)。測った後に降ろす旧の流れ (`client.unload()`) は、Ollama と `router_mode` の行だけで効く。
- 別系統の「1 行に複数モデル」:
  - `separator` (`separation`): 行の `allowed_models` (複数)。エンジンが一覧する中で、管理者が許したものだけ (`config.rs:200-210` の `permitted_models`)。何も書かなければエンジンの先頭だけ。ジョブの `params.separation_model` でモデルを指せる (`job_api.rs` の `SeparationParams`)。旧のベンチマークは先頭の 1 つしか測らなかった (`heavy.rs:188-193`)。
  - `embedding`: 行の `model` は「応答に書くモデル名」で、1 行 1 モデル。
  - 音声・画像・音楽・動画・メッシュ・OCR・顔・CLIP: 1 つのサービスは 1 つのモデルを持つ (旧の記録: 「1 つのモデル、使うときに読み込み、`/api/ai/unload` で降ろす」)。行の `model` 欄は無い。
- **行ごとの測定結果の置き場**: 旧は行 `id` と項目の突き合わせだった (LLM 行は `llm:<id>`、重い行は `<service>:<id または表の位置>`、ほかは 1 サービス 1 項目)。同じ種類の行が複数ある OCR・顔・CLIP・Whisper は、**表の先頭の行 1 つだけ**を測っていた (`ai_worker_service` が `endpoints_for_service(...).into_iter().next()`。`mod.rs:361-366`)。複数の OCR の行があっても測るのは 1 つ。LLM の行と重いサービスの行は、行ごとに項目を持った (`mod.rs:282-307`、`heavy.rs:95-110`)。
- 行を `id` で個別に指す入口は、AI-Router の外向けの入口では `model` 欄 (`Wanted.model`)。OCR・顔・CLIP・音声・画像・ジョブの全部が `model` で行を指せる (`vision_api.rs:81`・`:149`・`:202`、`audio_api.rs:89`・`:176`、`image_api.rs:109`、`job_api.rs:310`)。埋め込みの `/v1/embeddings` は `Wanted` を通らない別の経路。

## 6. 補足 (旧実装の他の「ベンチマーク」)

`RAG:apps/backend-rs/src/storage/benchmarks.rs` と `fsops/benchmark.rs`・`api/system.rs` の `fuse-benchmark` は、保存先のプールの読み書きの速さ (ディスク・FUSE) の測定で、AI とは別物。AI-Router には関係しない。

## 7. 確かめたことと、確かめていないこと

- 確かめた: 旧のコードを `64c70780^` と `a3688d96^` から全部読んだ (mod.rs・heavy.rs・`llm.rs` の `measure`・`ai_backends.rs`・`upscale.rs` の測定・`api/ai_backends.rs`・`status_payload.rs`・`benchmarkPerformance.ts`・`benchmarkText.ts`・`BenchmarkCard.tsx`)。AI-Router 側は `contract`・`core`・`router`・`llm-wire` の該当部を読んだ。サンプルの `transcript.mp3` は `ffprobe` で 32.879 秒と確かめた。
- 確かめていない: 旧実装を動かして、各項目の実際の所要時間を測り直すこと (読むだけの調査)。古い走りと新しい走りが重なるか (2.5) は、コードを読んだだけの推測。`ServiceKind::Search` を測る意味、`video-gen`・`mesh-gen` の実際のエンジンの所要時間 (HyperFlow・TripoSR は別の機械で、手元に無い)。
- 旧の画面のしきい値 (2.2) が、いつ・どの機械の実測から決まったかを示す記録は見つけていない。

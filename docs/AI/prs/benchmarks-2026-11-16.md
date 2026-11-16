# ベンチマーク (段 R2): 行ごとの測定・段・順番待ち・保存・管理 API

方針は [admin-redesign-benchmark-multimodel-2026-11-16.md](../plan/open/admin-redesign-benchmark-multimodel-2026-11-16.md) の J4〜J6 と「取り決め」、事実 (旧実装の判断基準) は [benchmark-criteria-2026-11-15.md](../research/open/benchmark-criteria-2026-11-15.md)。2026-11-16。進捗表の ✅ は検証が通ったあとに付けた (末尾の「検証」)。API の形は [api/admin-api.md](../../api/admin-api.md) の 6.3 (エラー code・`metrics` のキー・段のしきい値の表を含む)。

## 変えたこと

### 1. 置き場所: core でなく router (`router/src/benchmark.rs` と `benchmark/`)

測定は外向けの入口と同じ規則で順番を待つ (行のスロット・アービターの `use_model`)・巡回の結果 (`liveness`) を読む・サンプルの置き場に仮置きの場所 (`FileStore::temp_path`) を借りる。これらは router の `AppState` と `Serving` にあり、core にあるのは各クライアント (`LlmClient`・`AiService`・`SpeechEngine`・`MusicEngine`・`Hyperflow`・`Triposr`・`EmbeddingServer`) だけ。クライアントは API の handler と同じものを同じ使い方で呼ぶ。core に置くと、`AppState` の代わりに同じものを引数 5 つで受ける口が要る。

- `benchmark.rs`: 型 (`BenchResult` など)・走りの状態 (`Benchmarks`)・測る行の選び方 (`select`)・走りの本体・結果の読み出し (`report`)。
- `benchmark/measure.rs`: 種類ごとの測り方。`benchmark/grades.rs`: 段のしきい値 (1 か所)。`benchmark/samples.rs`: 測る入力。`benchmark/store.rs`: `router.db` の読み書き。
- 管理 API の handler は `admin.rs` (`start_benchmark`・`show_benchmarks`・`stop_benchmark`)。`AppState` に `benchmarks: Arc<Benchmarks>` を足した (`api.rs`・`server.rs`)。

### 2. 何をどう測るか (旧との違いと理由)

行 (= モデル) ごとに種類で測る。キー・単位・打ち切りは admin-api.md の表。旧 (調査 §1.1) との違い:

| 種類 | 旧 | 今 | 違いの理由 |
| --- | --- | --- | --- |
| LLM | `"Hi"` を 1 回。速さは Ollama = `eval_count / eval_duration`、llama-server = `timings.predicted_per_second`、公開 API = ストリームの出力トークン数 ÷ 最初の断片から終わりまで。初回トークンは測らない。測った後に `unload` | 先に 1 トークンだけ頼んで捨て、次に `Explain in detail why the sky is blue.` を最大 128 トークン。ストリームで、**3 系統とも同じ式**: (トークン数 − 1) ÷ 最初の断片から終わりまで。初回トークンまでの時間 (ms) も出す。トークン数はサーバーの数 (usage)、無ければ受けた断片の数 (見積り。summary に書く)。思考は切る (`ThinkingAsk::Least`、旧と同じ)。打ち切り 120 秒 | 依頼どおり (安定のために質問を長くし、128 で切る)。系統ごとの式をやめたのは、`LlmClient::chat` が `AssistantReply` に `timings` を持ち上げず (`usage` だけ)、系統で式が違うと行どうしが比べられないため。1 トークンの先打ちは、旧が Ollama の足りないモデルを先に pull していたのと同じく、モデルの読み込みを時計の外に置く (これが無いと Ollama の初回は `first_token_ms` に読み込みが入る)。分子を n でなく n − 1 にしたのは、窓が「最初のトークンが来てから」なので、最初のトークンはその窓で作られていないため (128 トークンなら差は 1% 弱) |
| embedding | RAG-System のローカル llama を `duration_ms` のみ | 行の埋め込みサーバーに 1 文を 2 回 (1 回目は捨てる)。`latency_ms` | 旧は「行」を測っていなかった (調査 §1.1 補足)。方針 J4 は行ごと |
| whisper | 32.9 秒の mp3 を FLAC にして 1 回。`x real time` | 30 秒の音を**自分で作った** WAV (16 kHz モノラル) で 1 回。`real_time_ratio` | 実際の音声ファイルを足さない (依頼)。段は秒でなく比 (下) |
| OCR・顔・CLIP | 画像・8 つの検索語。1 回捨てて 2 回目。OCR・顔は `images/s`、CLIP は `queries/s` | 同じ。画像はルーターが作る (OCR = 白地に黒の大きな字 2 行、顔 = 描いた顔、いずれも PNG)。`latency_ms` と、`images_per_second`・`queries_per_second` | 巨大な資産ファイルを足さない。モデルは先に `load` (旧は「準備を最大 900 秒待つ」) |
| 読み上げ | kokoro のみ。日本語の声があれば日本語の文。モデルを先に読み込む | kokoro と **tts-wrapper**。文・声の選び方は旧のまま。`real_time_ratio` (合成した音の秒 ÷ かかった秒)。tts-wrapper は `load` が無いので、1 回目 (VOICEVOX の起動を含みうる) を捨てて 2 回目を測る | tts-wrapper は旧に無い系統 (調査 §4.3)。段は付けない (旧も) |
| 音源の分離 | 自作の 30 秒 44.1 kHz ステレオ WAV。エンジンの最初のモデル | 同じ WAV (220 Hz と 330 Hz の正弦波に少しの雑音)。モデルは**行に許されたうち**エンジンが先に挙げるもの (`permitted_models`)。ジョブが終わるまで。`real_time_ratio` と `duration_ms` | 行の `allowed_models` を尊重 (旧は行の欄が無かった)。出力は取りに行かない (エンジンの仕事を測るので回線は含めない) |
| 画像生成 | 512x512・1 枚・seed 1・`a red circle on a white background`。時間のみ | 同じ。行の `max_image_side` がそれ未満ならそれ。`duration_ms` | 行の上限を超えないため (調査 §4.3) |
| 音楽 | `piano, calm`。長さを指定できるエンジンは 10 秒。歌詞なしにできるエンジンは歌詞なし。譜面なし | 同じ (10 秒は行の `max_duration`・エンジンの上限以下に収める)。YuE2-Turbo は降ろさない (`unloads` で判断) | |
| 動画 (hyperflow) | 旧に無い | 行の `max_duration` 以下で最短 (56 フレーム)・最小の大きさ (640x352)・手順 4・絵なし (`t2v`) を 1 本。ジョブが done になるまで | 「最短」の依頼。絵ありを選ばなかったのは、AI-Router 側に動画用の絵を足さないため。モデルが載っていなければ読み込みを含み、summary に書く (エンジンに `load` が無い) |
| 3D (triposr) | 旧に無い | 512x512 の球の絵 1 枚 → GLB。`generate` は接続を開いたまま答えを待つ | 同上 |

重い生成系の打ち切りは旧どおり全体 15 分、その他の行の全体も 15 分 (読み込み 600 秒・要求 120 秒などはクライアントの呼びごと)、LLM は 120 秒。全体を超えたら行は `failed` (`timeout`) で、エンジンのジョブは止める (`await_job` が cancel で delete する)。

**段** (`grades.rs`。1 か所): 旧の 4 段の目安をそのまま持つ。LLM 100/50/30 tok/s 以上・埋め込み 30/70/160 ms 以下・OCR 4000/7000/10000 ms 以下・顔 300/600/900 ms 以下・CLIP 150/400/1000 ms 以下 (限界ちょうどは良い方)。**whisper だけ換算した**: 旧の 15/30/90 秒は 32.879 秒のサンプル (mp3) を前提にした値で、サンプルを替えるとそのまま使えない (調査 §2.2)。サンプルの長さによらない比 (音の秒 ÷ かかった秒) に直し、2.19・1.10・0.365 以上とした (= 32.879 ÷ 15・30・90。定数は式で書き、根拠はコメントに)。読み上げ・分離・生成系は段なし (旧も)。旧の数字がどの機械の実測から決まったかの記録は無い (調査 §7) ので、新しい根拠は足していない。

測る入力は同じバイト列を毎回作る (`samples.rs`。PNG は圧縮なしの deflate で自分で書く: ルーターは画像を読まない・書かない方針で、`image` クレートは `ai_router_image` の子だけが使う (`guards`))。OCR の絵と顔の絵は目で見て確かめた。

### 3. GPU の順番待ち (J5)

- `calls.rs`: `Call::engage` の中身を自由関数 `engage_row(state, row, owner, class, windowed, wait)` に出した (`Call::engage` はそれを呼ぶだけ。外向けの入口の動きは変わらない)。ベンチマークは LLM 以外の行にこれを使う。
- LLM の行は、チャットと同じ `Serving::take_slot`・`take_model` (`pub(crate)` にした)。埋め込みの行は `POST /v1/embeddings` と同じ順 (モデル → スロット)。
- 優先度は `LeaseClass::Batch`。窓 (`X-AI-Window`) は外から `batch` を許す仕組みなので、内部では要らない: アービターの `use_model` は窓なしでも `Batch` で頼める。待ちは `Serving::model_wait`。取れなければ行は `failed` (`model_busy`) で次へ。
- 同時に走るのは 1 本 (1 つのタスクが表の順に回す)。走りは 1 つだけ (`Benchmarks.active`)。
- **ほかの要求が使っているモデルを奪わない**: `use_model` は、使用中のモデルがあるグループでは待つ (試験 `the_benchmark_waits_for_a_model_another_call_is_using`)。より急ぎの待ち手がいれば、そちらが先 (`the_benchmark_yields_to_a_more_urgent_waiter`)。
- 測った後: **ベンチマークが読み込んだモデルだけ**、ほかに使う呼び出しが無ければ降ろす (測る前にアービターの表に無かった = ベンチマークが載せた)。測る前から載っていたモデルは触らない。LLM は `LlmServer::release` が `Gone` を返したときだけ表から外す (降ろせない行を「降ろした」と表に書かない)。AI サービスは `unload_service` (アービターの eviction と同じ扱い)。旧は測った後に必ず降ろした (旧は、ほかの要求がいなかったため)。確認と降ろしは 1 つの操作ではないので、間に始まった呼び出しは、モデルをサーバーに読み込み直させる (壊れはしない。admin の unload と同じ)。

### 4. 課金される行は測らない (既定)

`POST` の `row_ids` を省略すると、**公開の API でない行**のうち**重い生成系 (image-gen・music-gen・yue2-turbo・hyperflow・triposr) を除く全部**が対象。名指した行は、公開の API の行も重い生成系も測る。公開の API かどうかは `AiEndpoint::is_hosted_api` (URL が `row_reach` で `HostedApi`。埋め込みの行だけは、鍵がなければ公開とみなさない: `row_takes_gpu` と同じ判定にした)。**公開と判定される名前**: 点を含み、`.local`・`.lan` などでない名前 (調査どおりの `row_reach` の流儀。自分の所有する公開名の機械は、名指しすれば測れる)。

### 5. 保存 (J6)

`router.db` に表 `benchmarks (row_id, signature, result, measured_at)` を足した (`schema.sql`)。署名 = `サービス|URL|model` (鍵は入れない)。測定のたびに行の最新で入れ替える (失敗も入れ替える)。`GET` が、行の表と突き合わせて、行が消えた・署名が替わった結果を**削除して**返す (行が戻っても結果は戻らない)。起動時に自動では測らない。**スキーマが替わったので、前の `router.db` は開くときに止まる** (このリポジトリの方針: 移行のコードは書かない。`docs/ai-router.md` の `router.db` の節に書いた)。dev への配備は、ファイル (と `-wal`・`-shm`) を消してトークン・表・束を作り直す。

### 6. API (`admin.rs`)

- `POST /admin/benchmarks` `{row_ids?}` → 202 `{run_id}`。本文なしと `{}` は既定の行。知らない欄・JSON でない本文は 400 `invalid_json`、表に無い id は 400 `unknown_row` (`detail` に id、何も始めない)、測る行が 0 件は 400 `no_rows`、走行中は 409 `benchmark_running`。
- `GET /admin/benchmarks` → `{running, progress?: {run_id, total, done, current_row_id?}, results}`。`results` は表の順で、結果のある行だけ。
- `DELETE /admin/benchmarks` → `{cancelled}`。測っていた行は途中で止めて**何も残さない** (前の結果があれば残る)。まだ着いていない行は未実行 (前の結果のまま。`skipped` は書かない: 前の良い結果を `skipped` で上書きしないため)。それまでに測り終えた行は残る。`triposr` だけは接続を開いたままの要求を最後まで待つ (mesh のジョブと同じ流儀: エンジンは切れた接続の推論を続け、ロックを持つ)。
- `skipped` は、サービスの種類が測れない場合 (今の 16 種はすべて測れるので、防御) と、モデルが空の LLM の行。
- 1 件の失敗で走りは止まらない。失敗は `error: {code, message}` (message は 200 字まで・制御文字なし・行の鍵は `[key]` に置き換え。試験 `a_failure_never_says_the_rows_key`)。`took_ms` は、その行にかかった全体 (順番待ち・読み込み・先打ち・測定) で、測った値そのものではない。
- 管理画面の `api/{routes,client,types}.ts` に `benchmarks`・`startBenchmark`・`cancelBenchmark` と型 (`BenchResult` など)、`contract.test.ts` の `ROUTE_PATTERNS` と「client が組む道」を足した (`.tsx` と locales は触っていない)。

### 7. 試験 (`benchmark/tests.rs`・`grades.rs`・`samples.rs`。router の試験は 431 → 463)

LLM (初回トークン・tok/s・usage 有り無し・速さが出せない返事・段 A と D・打ち切り `timeout`)・失敗の行が残って続行・巡回で落ちている行は呼ばない・モデルが空の行は `skipped`・失敗に鍵が出ない・既定の対象 (`select` の単体と HTTP: 重い行は呼ばれない、名指しで測る、`unknown_row`・`no_rows`)・本文の読み方・管理トークンだけ・409 と取り消し (途中の行は何も残さず、測り終えた行は残り、取り消し後に新しい走りが始まる)・保存と再起動後の読み込み (別の `AppState` で同じ DB)・行を編集/削除すると結果が消え、戻らない・失敗が前の良い結果を入れ替える・アービター (使用中のモデルを待つ・急ぎの待ち手が先・ベンチマークが載せたモデルだけ降ろす)・種類 (ワーカー 4 種・埋め込み・kokoro/分離/image-gen/music-gen の模擬エンジン・tts-wrapper/hyperflow/triposr/yue2-turbo の模擬・行の上限・ジョブの失敗)・段の境界 (両方向の限界ちょうどと旧の値、whisper の換算)・サンプルの PNG (CRC・Adler・形)。`testing.rs` の `Worker` に `/api/ai/load`・`/api/ai/unload` を足した。

## 見つけたこと

1. **`speech_text::seconds` と `Format::rate` は `#[cfg(test)]` だった**。音の長さを測るのに製品のコードが要るので、外した (中身は変えていない)。
2. 旧の LLM の速さは系統ごとに別の式 (Ollama の `eval_duration`・llama-server の `timings`・公開 API のストリーム) だった。今の `AssistantReply` は `timings` を持たない (`usage` まで) ので、全系統を同じ式にした。llama-server の `timings.predicted_per_second` はサーバー側で正確だが、ここでは使えない。
3. 旧の画面の段の値は、いつ・どの機械の実測から決まったか記録が無い。そのまま持った。whisper だけ、サンプルの長さに依る値だったので比に直した。
4. 点を含む名前は `row_reach` で公開 (課金される) とみなされるので、自前の機械が `gpu.example.com` のような名前だと、既定の測定から外れる。名指しすれば測れる (誤って課金される行を測るより安全な側に倒した)。
5. 生成系の測定は、エンジンの `await_job` に cancel を渡して止める。`separate`・`generate_image`・`submit` の「開始」の要求は cancel と競わせない (エンジンがジョブを作っていて、id が答えの中にあるため。mesh のジョブの流儀)。開始の要求自体に 120 秒の打ち切りがある。
6. `Env::new` の `Serving` は `windows::test_groups()` (試験ごとのアービター) で、`evictor` が無くても「1 つずつ」の規則が働く。アービターの試験はそのまま書けた。

## 見られなかったこと (実機のモデルで測っていないこと)

- **どの実機のモデルでも測っていない。** この PC に GPU のモデル・自作バックエンド (HyperFlow・TripoSR・YuE2・tts-wrapper・QwenImage) の実エンジンが無い。模擬 (axum) で、送る本文・順番・保存・アービターを確かめただけ。実エンジンの所要時間と、段が A〜D のどこに入るかは分からない。
- **Ollama・llama-server の実ストリームでの usage**: llama-server は `stream_options.include_usage` を送っている (`openai_compat.rs`) ので usage が来るはずだが、実機では見ていない。来なければ「断片の数」の見積りに落ちる。Ollama の `eval_count` も同様。
- **公開 API (OpenAI の新しいモデルは `max_tokens` でなく `max_completion_tokens` を求める)**: `CallOptions.max_tokens` が通るかは見ていない。公開 API の行は名指しのときだけ測るので、既定では当たらない。
- **サンプルが実物でないこと**: 顔のない描いた絵・声でない音 (声のような周期の音)。検出器は顔が見つかったときの後処理を飛ばし、whisper は声でない音を早く通り過ぎるかもしれないので、顔・文字起こしの実時間比は実物より良く出る可能性がある。OCR の字は 5x7 の大きな字 (読めることは目で確かめた) で、実際のページの密度ではない。
- **モデルが載っていないときの hyperflow・triposr** (読み込みを含む時間): `own_api::state_of` の `loaded` で見分けるが、実機の `/api/status` の答えでは確かめていない。
- **取り消しの実エンジンでの動き** (ジョブの delete が GPU を実際に止めるか)、tts-wrapper の実 VOICEVOX の起動の長さ (1 回目の打ち切りは 600 秒)。
- **dev への配備**: `router.db` のスキーマが替わるので、dev に置くときは前のファイルを消す必要がある。この段では配備していない (V の段)。

## 検証

- `cd apps/backend-rs && cargo test --workspace --no-fail-fast`: 全部通る (contract 10・router 463・router bin 7+9・client 11・core 377・llm-wire 108)。ベンチマークの試験は 4 回続けて通した (時間に依る試験の確かめ)。`cargo clippy --workspace --all-targets -- -D warnings`: 通る。
- `python3 scripts/check-doc-links.py`・`python3 scripts/check-code-doc-refs.py`: 通る (下の結果を参照)。
- `pnpm -C apps/ai-router-admin exec vitest run src/api`: 通る (8 件。ルートの一致・client が組む道を含む)。`tsc --noEmit` で `src/api` に型の誤りは無い。画面 (`.tsx`・locales) の試験は別の担当 (U1) が作業中なので見ていない。
- 変異は試していない。

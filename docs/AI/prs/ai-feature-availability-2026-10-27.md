# AI のエンジンが「無い」「届かない」ときの扱い (2026-10-27)

調査 [ai-feature-availability-2026-10-27.md](../research/done/ai-feature-availability-2026-10-27.md)、方針 [ai-feature-availability-2026-10-27.md](../plan/done/ai-feature-availability-2026-10-27.md) の C1・C2・Q1〜Q5。

## 決めたこと (ユーザーの案のとおり)

- 行が無い (未設定) 仕事はキューに入れない。行が足されたら、飛ばした分を拾い直す。
- 行はあるが届かない仕事は、キューで待つ。待つ間は試行回数を使わない。送った 1 件の最中にサービスが落ちたら、その 1 件だけを数える (SE-56)。
- 画面とチャットのツールは、行が無いか全部の行が落ちているなら出さず、AI にも渡さない。まだ聞いていない行は届く側に数える。

## 変えたこと

### チャットと画面 (C1・C2、b293b818)

- `services::liveness` に `Liveness::answers` / `serves` を足した。「行が落ちていないか」の判断はここ 1 つになった。`row_choice` と読み上げも、これを使うようにした。
- `ai_chat::tool_spec::Offer` が死活を持つ。`Switch::ImageGeneration`・`MusicGeneration`・`Separation` は、届く行があるときだけ真になる。
  - カードを押したときも同じ判断をする。行が落ちたあとに押したカードは「エンジンが設定されていないか、応答していません」で止まる。
- `/jobs/capabilities` の `separation` (ファイル一覧の「音を分ける」) も、届く行があるときだけ返す。
- `/ai/status` に 2 つ足した。
  - `tools`: チャットに渡す組み込みのツールの名前。
  - `speech_output`: 読み上げの行が届くか。
- whisper の行は、最初の 1 つでなく、届く行を選ぶ。
- 画面
  - 「できること」は名前つきの節にした。ツールの名前で出し分ける。画像生成・音楽生成・音の分離の節を足し、ウェブ検索・動画取得・メディア変換・画像高解像度化もツールに従う。
  - マイクは、文字起こしが使えないときは出さない。
  - 空の入力欄のボタンは、文字起こしか読み上げのどちらかが使えないとき、無効の送信ボタンになる。ブラウザの側の理由 (平文の HTTP・録音できない) のときは、今までどおり声の会話のボタンを無効にして理由を出す。
- UVR のツールは、もうあった (`separate_audio`・python-audio-separator)。足していない。

### RAG のキュー (Q1〜Q3、0cc0332b)

- 段の要否は `workers::rag_index_state::rag_stages` の 1 つにした。これは、スイッチが求める段と、その段に行があるかを返す。読むのは保存されたままの設定で、`in_effect` を通す前の値。
- `plan.rs` の `stages_for` は、行のある段だけを作る。キャプションも、キャプションの行が無ければ段を作らない。行の無い段は `unserved_for` が返す。
- `rag_index_state` に `unserved` の列を足した。`Ack.unserved` で記録する。
  - reconcile (`list_rag_stale_inos(served)`) とワーカーの「インデックス済みか」(`is_indexed_and_current(stages)`) は、記録された段に今は行があれば、そのファイルを拾い直す。
  - 「インデックス済みなので飛ばす」ときは、前の記録を引き継ぐ。
- 設定の保存で、行のある段が増えたら `catch_ups.rag` を起こす。
- 動画の文字起こしで whisper の行が無いときは、`without_endpoint` が失敗にせず、切ってあるときと同じ道で済ませる。この道は字幕を読み、無ければ空にする。
  - 前は、これが 6 時間ごとの `partial` の繰り返しになっていた。

### 届かないとき (Q4・Q5、このコミット)

- `stage_output::report_stage_unless_down`: whisper とキャプションで、失敗のあとにサービスが答えなければ、`fail(requeue=true)` でキューに返して数える (OCR と同じ)。サービスが答えていれば、今までどおりファイルの失敗 (`partial`)。
- `rag_index_worker` の `IngestionGate`: 埋め込みと Qdrant の両方が答えるときだけ、親タスクを取る。
  - 埋め込みが答えるのは、ローカルのバイナリがあるか、サーバーの `/health` が答えるとき。結果は 30 秒覚えておく。
  - 閉じている間は親のキューに聞かず、待ちの長さだけ眠る。`has_work` は期限切れのリースや再開を待つ親でも真を返すので、聞くと空回りする。
  - 前は 5 回の失敗で `failed` に固まり、ファイルが書き換わるまで戻らなかった。削除が固まると、消えたファイルのベクトルが残った。

## 変えなかったこと

- 行を消したときにキューに残る段の子は、今のまま失敗する。RAG のファイルは `partial` になり、6 時間後に計画し直すと段は作られず、`unserved` が記録される。写真は警告付きの `ready` か `error` になり、行が戻れば写真の拾い直しが補う。
- 行が足された時刻が、親の 1 段目と 2 段目の間に入ると、その回は段を作らないまま `unserved` も記録しないことがある。2 段目の計画は今の行で作るためで、窓は狭い。次に内容が変わったときに直る。

## 確かめたこと

- 単体テスト (新しく足したもの)
  - `liveness::rows_serve_while_one_is_not_down`
  - `generation::an_engine_found_down_takes_the_tool_away`
  - `status_info::an_engine_found_down_is_not_offered`
  - `voice::without_a_whisper_row_or_with_voice_off_there_is_no_voice_input` (落ちた行)
  - `plan::the_switches_and_the_rows_decide_the_stages`
  - `system_store::a_stage_left_out_for_want_of_a_row_comes_back_with_the_row`
  - `stages::a_video_without_a_whisper_row_is_not_failed`
  - `api::config::a_row_for_a_stage_none_served_brings_the_files_back`
  - `stage_output::a_failure_while_the_service_is_down_is_retried`
  - `embedding::the_embedding_answers_while_its_server_does`
  - `rag_index_worker::the_parents_wait_while_the_embedding_or_qdrant_does_not_answer`
- `cargo test -p fs --lib` は、変換用のサンドボックスを使う 2 件 (`child`・`documents`) を除いて通る。この 2 件は、このホストの環境で前から落ちる。
- フロント
  - `vitest` は、`PersonDetailView.tsx` の規約違反の 1 件 (3c0b7aba で入ったもの) を除いて通る。
  - e2e: `voice-unavailable` (足した) と `voice-call` が通る。「できること」を撮って、11 節が出ることを見た。

## dev の実機で確かめたこと (2026-10-28)

dev には生成の行が無いので、同じ `Liveness::serves` で決まる分離 (`rag-separator`) で見た。画面は headless Chrome で `/chat` を開いて読んだ。GET だけを通し、ほかの `/api` と WebSocket は止めた。

- `rag-separator` を止めた → 5 秒以内に、`/ai/status` の `tools` から `separate_audio` が消えた。`/jobs/capabilities` は `separation: null`・`dubbing: false` になった (`subtitle_translation` は true のまま)。「できること」から「音の分離」の節が消えた。戻すと 3 つとも戻った。
- `rag-whisper` を止めた → 5 秒で `voice_input: false`。入力欄のマイクが消え、空の入力欄のボタンは無効の「送信」になった。戻すと (whisper の起動に約 10 秒) マイクと「音声会話を始める」が戻った。

## 次のセットアップで確かめること

- `rag_index_state` に列を足したので、dev の DB は開くときに `SchemaMismatch` で止まる。行を写して作り直す。
- dev の実機 (2026-10-28 時点で未。共有の dev の設定とファイルを変えるので、auto mode に止められた)
  - OCR の行を消して画像を入れる → 段が作られず `unserved=ocr` が記録される → 行を戻す → 拾い直される。
  - 埋め込みのサーバーを止めて保存する → ファイルがキューで待ち、戻すとインデックスされる。

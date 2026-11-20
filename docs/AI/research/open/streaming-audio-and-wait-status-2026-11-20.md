# 音のストリーミングと、待ち状態の信号の現状 (事実だけ)

2026-11-20。読んだだけで、コードは変えていない。直し方はここに書かない。
対象は AI-Router (`~/Desktop/ai-router`)、ai-chat (`~/Desktop/ai-chat`)、RAG-System (`~/Desktop/RAG-System-2`)。

## A. VOICEVOX と Whisper のストリーミングは端から端までか

結論: AI-Router の入口までは実装されている。呼び手と画面は、どちらも使っていない。

### A1. TTS (`POST /v1/audio/speech`)

AI-Router の側 (`apps/backend-rs/router/src/audio_api.rs`、commit d98a786):

- 本体の `stream: true` を読む (真偽値でなければ `400 invalid_stream`)。`audio/wav` をチャンク転送で返す。
- ストリーミングが実際に効くのは行の種類 `tts-wrapper` (VOICEVOX・COEIROINK) だけ。ラッパーの `POST /tts/stream` を中継する (`ai_service_client/tts_wrapper.rs` の `speech_stream`)。
- `kokoro` などの約束側のエンジン (`SpeechEngine::Protocol`) には stream の道が無い。`speech_stream` は 1 片を全部作ってから 1 つのチャンクで出す (`ai_service_client/speech.rs`)。
- 長い文は `speech_text::pieces` で片に切る。片ごとに `/tts/stream` を呼び、2 片目からは WAV ヘッダを剥がして続ける。最初の片の WAV ヘッダは、片が続くときだけ長さ欄を `0xFFFFFFFF` に直す (`patch_streaming_wav_header`)。
- 最初のチャンクが届くまで応答の頭は返らない (最初の片の最初のチャンクを待ってから 200 を返す)。
- docs/backends/tts-wrapper.md の 16 行目と 110 行目は「`/tts/stream` は呼ばない」と書いたままで、実装と食い違っている (docs/api/reference.md の 311 行目は「中継する」と書いている)。
- PR の文書は `tts-speech-settings-2026-11-16.md` が、実機の VOICEVOX は未確認と書いている。d98a786 に対応する `prs/` の文書は見つからなかった。

呼び手の側:

- `ai-router-client` (`apps/backend-rs/router/client/src/services.rs`) には `speech` はあるが、ストリームを返す呼び出しは無い (`stream` を含むのはファイルのアップロードとチャットだけ)。そのため、Rust の呼び手はストリーミングを頼めない。
- RAG-System: `apps/backend-rs/src/services/speech/mod.rs` が `router.speech(...)` で WAV を全部受け、`wav` で検べてから返す。ストリーミングは使っていない。
- ai-chat の道具 `speak` (`apps/backend-rs/server/src/turns/speak.rs`) は `router.speech(&request)` で全部受け、`checked_wav` で検べてから作業の置き場に書く。ストリーミングは使っていない。
- ai-chat の画面 (`apps/chat-ui/src/ui/speech/audioPlayer.ts`): `synthesize(...)` は `Promise<Blob>`。文の片ごとに 1 つの Blob を作り、次の片を、いまの片が鳴っている間に先読みする。片の中ではチャンクを順に再生しない。

つまり: TTS の端から端までのストリーミングは「いいえ」。AI-Router の入口 (tts-wrapper の行だけ) で止まり、そこから呼び手に出る道 (クライアントの呼び出し) が無い。画面側は文の片ごとの先読みで、体感を縮めている。

### A2. STT (`POST /v1/audio/transcriptions`)

AI-Router の側 (`whisper-realtime-and-streaming-2026-11-17.md`):

- `stream=true` (`response_format` は `json` か `verbose_json`) で OpenAI 互換の SSE (`transcript.text.delta` / `transcript.text.done`) を返す。
- whisper_service (`POST /api/ai/transcribe` に `stream=true`) は、15 秒 (480 KB) を超える 16 kHz mono PCM WAV だけを窓で切って順に `whisper-server` へ送り、窓ごとに `delta` を出す。15 秒以下、または PCM WAV でない入力は、全部できてから `delta` と `done` を続けて出す。SSE に未対応のサーバーの JSON は、ルーターが `Delta` + `Done` に作り直す。
- メモ化に当たったときも SSE で返すが、その場合は全部が一度に出る。
- リアルタイムの音声入力 (音声を送りながら部分結果を受ける道、WebSocket など) は無い。1 回に 1 ファイルを送る道だけ。

呼び手の側:

- `ai-router-client` に `transcribe` はあるが、`stream` の道は無い。
- RAG-System: `apps/backend-rs/src/ai_chat/voice.rs` の 106 行目は `router.transcribe(Upload::bytes("voice.flac", audio), None, ...)` で全部受ける。`workers/rag_index_worker/whisper.rs` も同じ。
- ai-chat の `media_transcript` 道具 (README の 335 行目) も全部受ける。
- chat-ui: `useVoiceInput.ts` は MediaRecorder で録音を止めてから 1 つの Blob を `transport.transcribe(blob, ...)` へ渡す。`voiceMicrophone.ts` と `useVoiceConversation.ts` は声の区切り (`speechEnd`) ごとに録音を切り、それぞれを 1 つの Blob として `transcribe` へ渡す。部分結果 (`delta`) は画面に出ない。

つまり: STT の端から端までのストリーミングは「いいえ」。AI-Router の入口までで止まり、呼び手と画面は使っていない。

### A3. 実測 (dev の ai-router-dev、ルーターの 127.0.0.1:8700 へコンテナの中から 1 回ずつ)

TTS の行は kokoro 系の約束側のエンジンだった (dev には tts-wrapper も VOICEVOX も無い。`ss` で 50021 の待ち受けが無く、ユニットも無い)。そのため、VOICEVOX のストリーミングは dev では測れていない。

日本語 4 文の読み上げ (出力 434,444 バイト):

| 呼び方 | 最初のバイトまで | 全体 |
| --- | --- | --- |
| `stream` 無し (1 回目) | 12.83 秒 | 12.83 秒 |
| `stream: true` (2 回目) | 0.177 秒 | 0.177 秒 |

- 1 回目は、モデルの読み込み (冷えた状態) を含む。2 回目は温まった後なので、2 つの差はストリーミングの効果ではない。
- `stream: true` の最初のバイトと全体が同じ時間なのは、kokoro は 1 片を全部作ってから 1 つのチャンクで出す道だから (A1 のとおり)。ストリーミングの効果の実測は取れていない。

STT (上の WAV を送った。約 14 秒で、窓切りの 15 秒の境目より短い):

| 呼び方 | 最初のバイトまで | 全体 |
| --- | --- | --- |
| `stream` 無し | 1.235 秒 | 1.235 秒 |
| `stream=true` | 0.0017 秒 | 0.0019 秒 |

- `stream=true` は、上の呼び出しで同じ音声がメモ化されていたため、結果が一度に出た。デルタは 4 つ (文ごと) が連続して届いた。
- 実測だけでは、窓ごとの逐次の効果 (15 秒を超える音声) は確かめていない。何度も投げない指示のため、飛ばした。

## B. 「モデル読み込み中」「順番待ち」の信号

### B1. AI-Router が出しているもの

チャット補完 (`/v1/chat/completions` と Anthropic の `/v1/messages`、`router/src/completion.rs`):

- 出している信号は、LLM の行の「スロットの順番待ち」だけ。ヘッダ `X-AI-Wait-Events: 1` を付けた `stream: true` の要求に、SSE の `ai_router_wait` イベント (`{"type":"ai_router_wait","ahead":N,"done":bool}`) を、最初のトークンの前に出す。待ちが `slot_notice` を過ぎたら出し、`ahead` が変わるたびに出し、取れたら `done: true`。
- 出していない信号: 続くモデルの取得 (`serving.take_model` → `use_llm_in`、GPU グループの順番待ちと読み込み、最大 `MODEL_WAIT` 600 秒) は無言。「モデル読み込み中」「GPU の順番待ち」を伝えるイベントは無い。`ai_router_wait` の `ahead` はスロットのものだけ。
- 後の手順 (web_search の複数ステップ) の待ちは伝えない (最初の 1 回だけ)。
- ヘッダ `X-AI-Wait-Events` は `stream` の要求のときだけ効く。

音・画像・ほかのサービスの同期呼び出し (`audio_api.rs` ほか。`Call::engage` → `engage_row`):

- `calls.rs` の `engage_row` は、エンジンの順番待ち (`acquire_for(..., |_| {})`) の通知を空のクロージャで捨てている。GPU の `use_key_in` の待ちも通知しない。待っている間、応答の頭 (ヘッダ) も返らない。
- TTS のストリーミングは、最初のチャンクまで頭が返らないので、読み込み中も順番待ちも見えない。

モデルの状態 (別の API):

- `GET /v1/models` の各行に `state` (dev で `"up"` が返った) がある。行の死活で、「読み込み中」の値かどうかは調べていない。

ジョブ系 (`/v1/jobs`、`router/src/jobs.rs`・`job_runner.rs`):

- 状態 (`state`) は `queued` / `running` / `done` / `failed` の 4 つ。`progress` (0〜1) と `stage` (文字列) がある。
- `stage` は、作成時に `queued`。進行中は `job_runner.rs` が `generating`・`separating`・`composing` や、上流が返す文字列を入れる。「モデル読み込み中」や「GPU の順番待ち」を表す専用の値は無い。順番待ちは `queued` のまま。

### B2. ai-chat が受けて画面に出す道

- ハーネス (`apps/backend-rs/harness/src/router_call.rs`): 呼び出しに `X-AI-Wait-Events: 1` を付け (streaming のとき)、`ai_router_wait` を `Wait::of(event)` で読み、`RouterSink::waiting(ahead, done)` に渡す。`done` でなければ `status` イベント `{"stage":"slot_wait","ahead":N}`、`done` なら `{"stage":"inference"}` (`llm_calls.rs`、`StepEvents`)。
- 届いたイベントは `apps/backend-rs/server/src/turns/events.rs` で `status` として画面へ通り、`chat-ui` の `useChatThread.ts` が `statusStage`・`statusAhead` に入れ、`ChatMessage.tsx` の `StreamingStatus` が `chat.stageSlotWait` の文言で出す。順番待ち (スロット) は、端から端までつながっている。
- 画面は `queue_wait`・`model_downloading`・`model_loading`・`transcribing` の文言も持つ。しかし、ai-chat のサーバーが出すのは `slot_wait` と `inference` だけ (`model_loading`・`model_downloading`・`queue_wait`・`transcribing` を出すコードは `apps/backend-rs` に無い。`host-contract/src/wire.rs` のコメントと `docs/chat-protocol.md` の 248 行目が名を挙げている)。この名は、AI-Router が信号を出さないため、出元が無い。
- `tool_progress` (`call_id`・`message`) は、ツールの進み用。ジョブ系の `state`・`progress`・`stage` を整形して流す (`apps/backend-rs/server/src/turns/services.rs` の 220・300 行目、`media.rs` の 557 行目)。AI-Router のジョブの待ちは `queued` のままなので、読み込み中と順番待ちは区別されない。
- RAG-System の AI チャット (`apps/backend-rs/src/ai_chat` ほか) は、チャットのターンを持たない (ai-chat の領分)。

### B3. 欠けている信号の一覧

| 場面 | 今ある信号 | 欠けているもの |
| --- | --- | --- |
| チャット補完、LLM の行のスロット待ち | `ai_router_wait` (ahead, done)。最初の 1 回だけ | 2 回目以降のステップの待ち |
| チャット補完、GPU グループの順番待ちとモデルの読み込み (`take_model`) | 無し (無言、最大 600 秒) | 読み込み中・GPU の順番待ちのイベント |
| 音 (TTS・STT)・画像など同期の呼び出し | 無し (応答の頭が返るまで無言) | 順番待ち・読み込み中の通知 (空のクロージャで捨てている) |
| ジョブ (`/v1/jobs`) | `queued`/`running`、`progress`、`stage` | `queued` の中身 (順番待ちか読み込みか)・待ちの順位 |
| ai-chat の画面の文言 | `slot_wait`・`inference` を出す | `model_loading` などは文言だけで、出元が無い |

## 確かめていないこと

- 実機 (VOICEVOX・COEIROINK 入りの tts-wrapper) でのストリーミング。dev に無い。
- `GET /v1/models` の `state` に「読み込み中」の値があるか。
- 15 秒を超える音声での `delta` の逐次の様子。
- d98a786 に対応する `prs/` の文書があるか (見つからなかった)。

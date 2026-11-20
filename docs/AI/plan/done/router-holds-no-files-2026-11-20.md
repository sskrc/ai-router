# AI-Router が呼び手のファイルを持たない・待ちの状態・音声のストリーミングの呼び手側 (2026-11-20)

利用者の指示 (2026-11-20): 「AI-Router がファイルを保持することをやめる」「VOICEVOX と Whisper のストリーミング生成が端から端まで出来ているか確かめ、出来ていなければ実装する」「『モデル読み込み中』『順番待ち』の状態を出す。API が足りなければ AI-Router に足す。OpenAI 互換の Chat Completions API は維持する」。

事実 (調査):
- [ai-router-file-holding-2026-11-20.md](../../research/done/ai-router-file-holding-2026-11-20.md)
- [streaming-audio-and-wait-status-2026-11-20.md](../../research/done/streaming-audio-and-wait-status-2026-11-20.md)

呼び手の側 (RAG-System) の方針: RAG-System の `ai-chat-move-back-2026-11-20.md`。チャットは ai-chat から RAG-System に戻るので、AI-Router の呼び手は RAG-System だけになる (ai-chat は廃止)。

## 判断

| # | 判断 | 理由 |
| --- | --- | --- |
| J1 | **「持たない」の定義 = 要求が終わったあと、呼び手のファイルの中身・成果物が `router.db` にも `files/` にも残らない。** 要求の間だけの受け取りの仮置き (`files/tmp`、multipart の spool・ジョブの作業ファイル) は残す (処理に要る)。起動時に空にするのも今のまま。これを試験で表す (要求の後に `files/` の下と `router.db` の表を数える) | 「持たない」を言葉でなく検査にする |
| J2 | `/v1/files` (預ける・取る・消す)・`files` 表・`blobs/`・画像の `response_format:"url"` を消す | 預ける道が無ければ保持は起きない。`url` の呼び手は無い (調査 C) |
| J3 | **ジョブは 1 本の要求の中で終わる。** `POST /v1/jobs` は入力を multipart の本文で受け、応答は同じ接続で流す (下の取り決め)。`jobs` 表と `GET/DELETE /v1/jobs/:id` は消す (走行中のジョブはメモリの表だけ) | 成果物を後で取りに来る形は、成果物を持つことと同じ |
| J4 | 長いジョブの 4 つの答え: ①無言にならない (15 秒ごとに `heartbeat`、状態が変わるたびに `progress`) ②呼び手が切れたらジョブを取り消し、作業ファイルを消す ③AI-Router が途中で再起動したら流れが切れ、呼び手はそのジョブを失敗 (`router_restarted`) として扱う (自動でやり直さない。利用者がやり直せる) ④成果物は part ごとに流すので、呼び手は part の本文をそのままディスクに書く (メモリに全部を置かない。512 MiB の曲・256 MiB のメッシュ) | 調査の障害 1〜3 |
| J5 | **memo (文字起こし・OCR の結果の JSON) は残す。** ファイルでなく結果の文字で、中身の SHA-256 が鍵。利用者に確かめる点として報告に書く | 「ファイルを保持」の外。消すと同じ音声の文字起こしをやり直す |
| J6 | トークンの方針の `files_bytes`・`files_ttl_seconds` を消し、門の役目を `jobs: bool` (ジョブを頼めるか) と `memo: bool` (結果を覚えるか) に分ける。既定の `index` トークンは両方 false、`app` は両方 true | 今は `files_bytes=0` がジョブと memo の門を兼ねている (調査 6) |
| J7 | **待ちの状態は今の opt-in のヘッダ `X-AI-Wait-Events: 1` を広げる。** 付けない要求の流れはバイト単位で今のまま (OpenAI 互換を保つ) | 互換を壊さない |
| J8 | 音声のストリーミングは AI-Router の口は出来ている (調査 A)。足りないのは `ai-router-client` の関数と呼び手。ここでは client に足し、呼び手 (再生・部分結果の表示) は RAG-System の方針で行う。`docs/backends/tts-wrapper.md` の「/tts/stream は呼ばない」(16・110 行目) を今の動きに直す | 調査 A |
| J9 | 互換のコード (古い `file_id` のジョブを受ける道・旧名) は書かない。取る側 (RAG-System) を先に新しい版へ替えてから ai-router-dev を入れ替える | 配布前・互換なし |

## 取り決め (RAG-System の側が並行して書くため先に固定する)

### ジョブ `POST /v1/jobs`

要求: `multipart/form-data`。
- part `spec` (`application/json`): `{ "kind": "separation"|"cover"|"upscale"|"mesh"|"video"|"music"|"image", "model"?: string, ...今の種類ごとの引数 (file_id を除く) }`
- 入力ファイルの part: 名前は今の `file_id` を取っていた引数の名前 (例 `input`・`reference_audio`・`image`)。`filename` と `Content-Type` を付ける。上限は今の 1 件の上限と spool の上限。

応答: `200`、`Content-Type: multipart/mixed; boundary=…`、流れ続ける。part は順に次のどれか。
- 出来事 (`Content-Type: application/json`):
  - `{"type":"progress","state":"queued"|"loading"|"running","stage"?:string,"progress"?:number(0..1),"ahead"?:number}`
  - `{"type":"heartbeat"}` (15 秒ごと)
- 成果物 (`Content-Type: <中身の型>`、`Content-Disposition: attachment; name="<出力の名前>"; filename="<名前>"`、ヘッダ `X-AI-Output-Meta: <JSON、今の outputs の 1 行から file_id を除いたもの>`)
- 最後に 1 つ: `{"type":"done"}` か `{"type":"failed","error":{"code":string,"message":string}}`

要求の前の検査で断るもの (トークンの `jobs` が false・種類が無い・大きすぎる) は今のエラーの形で 4xx。呼び手が切れたらジョブを取り消す。

### 待ちの出来事 (`X-AI-Wait-Events: 1` を付けた `stream:true` の Chat Completions)

SSE の `event: ai_router_wait`、`data: {"stage":"slot"|"queue"|"loading","ahead"?:number,"done":boolean}`。
- `slot`: LLM の行のスロット待ち (今のもの)
- `queue`: GPU グループの順番待ち (`take_model` の待ち)
- `loading`: モデルの読み込み (`take_model` の読み込み)
- 状態が変わるたびに出す。ツールの呼び出しをまたぐ 2 回目以降のステップでも、待てば出す (今は最初のステップだけ。理由を調べて直す)
- 待ちが終われば `done:true` を 1 回。

同期の音・画像の API (`engage_row` の道) は、本文が音・画像なので出来事を流さない (読み込みの間はヘッダが返らない)。呼び手は要求を出した時点で「待ち」の表示にする。

### 音声のストリーミング (`ai-router-client`)

- `speech_stream(req) -> (content_type, impl Stream<Item=Result<Bytes>>)`: `POST /v1/audio/speech` に `stream:true`。
- `transcribe_stream(req) -> impl Stream<Item=Result<TranscriptEvent>>`: `TranscriptEvent::Delta(String)` と `TranscriptEvent::Done(Transcript)`。`stream=true` の SSE (`transcript.text.delta`/`transcript.text.done`) を読む。
- ジョブ: `job(spec, inputs: Vec<JobInput{name, filename, content_type, body: 流せる本文}>) -> impl Stream<Item=Result<JobEvent>>`、`JobEvent::Progress{state,stage,progress,ahead}`・`Heartbeat`・`Output{name, filename, content_type, meta, body: 流れ}`・`Done`・`Failed{code,message}`。`Output` の本文は呼び手が読み切るまで次の出来事を出さない。

## 段と進捗

1 件直して検証が通るごとに ✅ を付ける (先書きしない)。

| 段 | 中身 | 状態 |
| --- | --- | --- |
| F1 | ジョブを 1 本の要求に (上の取り決め)。`jobs` 表・`GET/DELETE /v1/jobs/:id` を消し、走行中はメモリ。切断で取り消し。heartbeat。`ai-router-client` の `job` を流れにする。試験: 切断で取り消し・作業ファイルが消える・成果物の part | ✅ ([jobs-in-one-request-2026-11-20.md](../../prs/jobs-in-one-request-2026-11-20.md)) |
| F2 | `/v1/files`・`files` 表・`blobs/`・`response_format:"url"`・設定 `[files]` のうち預ける分のキー・方針 `files_bytes`/`files_ttl_seconds` を消し、`jobs`/`memo` の方針に替える。`/v1/capabilities` の `token` も合わせる。管理画面の方針の欄・`locales`・文書 (`docs/api/reference.md` ほか) も。試験 J1 (要求の後に何も残らない) | ✅ ([no-file-store-2026-11-20.md](../../prs/no-file-store-2026-11-20.md)。文書は D1 で) |
| W1 | 待ちの出来事を `queue`・`loading` に広げ、2 回目以降のステップでも出す。ジョブの `progress.state` にも同じ `queued`/`loading`。試験 (ヘッダ無しの流れが変わらない・ヘッダありで 3 種が出る) | ✅ ([wait-stages-2026-11-20.md](../../prs/wait-stages-2026-11-20.md)) |
| S1 | `ai-router-client` に `speech_stream`・`transcribe_stream`。`docs/backends/tts-wrapper.md` を今の動きに直す | ✅ ([audio-streaming-client-2026-11-20.md](../../prs/audio-streaming-client-2026-11-20.md)) |
| D1 | `docs/` (API の文書・`ai-router.md`・quickstart) と管理画面の `/admin/docs` の文書を今の API に | ✅ ([docs-for-no-files-2026-11-20.md](../../prs/docs-for-no-files-2026-11-20.md)) |
| R1 | Release v0.6.0 (`ai-router-release-v0-6-0-2026-11-15.md` の判断に沿う。束を 1 つのモデルにした `3d8cf62` も含む)。**利用者に知らせてから作る** | ✅ ([release-v0-6-0-2026-11-20.md](../../prs/release-v0-6-0-2026-11-20.md)) |
| R2 | RAG-System が v0.6.0 を取り込んだあとで ai-router-dev を入れ替える | ✅ ([ai-router-dev-v0-6-0-2026-11-21.md](../../prs/ai-router-dev-v0-6-0-2026-11-21.md)) |

## 見られないこと (✅ の条件にしない)

- VOICEVOX (tts-wrapper) の実機のストリーミング: dev に tts-wrapper の行が無い。
- Whisper の窓ごとの逐次は 16 kHz mono PCM WAV で 15 秒を超えるときだけ (それ以外は終わってから `delta` が続けて出る)。

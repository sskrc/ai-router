# チャットのマイクとカメラ (2026-10-24、段 V0・G1・H1)

方針は [chat-features-2026-10-22.md](../plan/open/chat-features-2026-10-22.md) の V0・G・H。V0 はマイクとカメラの入口、G1 は押している間の音声入力、H1 は静止画のカメラ。

## 何を変えたか

| 何 | どこ |
| --- | --- |
| Caddy の `Permissions-Policy` を `camera=(self), microphone=(self), geolocation=()` に。自分のオリジンだけが取れ、別のオリジンのフレームには渡らない | `setup/container/80-caddy.sh` |
| マイクとカメラが使えるかの判断を 1 か所に。安全な文脈でない (平文の HTTP) か、`getUserMedia`・`MediaRecorder` が無ければ、理由を返す。ボタンは出したまま無効にし、理由を `title` に出すための `useMediaAvailability(device)` | `src/hooks/mediaDevices.ts` (純粋)・`useMediaAvailability.ts`・locales の `media.blocked` |
| モバイルアプリ: iOS に `NSMicrophoneUsageDescription` (カメラの文言は元からある)、Android に `CAMERA`・`RECORD_AUDIO`・`MODIFY_AUDIO_SETTINGS` (カメラとマイクの `uses-feature` は必須にしない) | `Info.plist`・`AndroidManifest.xml` |
| WebView の `onPermissionRequest`: **サーバーと同じオリジンのページにだけ**、マイクとカメラだけを許す。別のオリジン・画面・MIDI などが混ざる要求は全部断る。Android はアプリの実行時の許可を先に求める。iOS は WebKit が自分で聞く。`allowsInlineMediaPlayback` でカメラの映像をページの中に出す | `lib/services/media_permission.dart` (純粋な判断)・`server_web_screen.dart` |

## 決めたこと

- 平文の HTTP でマイクとカメラを使えるようにする道は作らない (10-23 の回答)。
- 判断の関数は純粋にして、ブラウザなしで試験する。

## 試験

- vitest: `mediaDevices.test.ts` (安全でない・APIが無い・MediaRecorder はマイクだけ)。
- flutter: `media_permission_test.dart` (同じオリジンだけ・scheme とポートも見る・混ざった要求と空の要求は断る)。`flutter analyze` は問題なし、`flutter test` は 71 件が通った。

## 実機で確かめていないこと

- HTTPS の前に立つものがある環境で、Caddy の見出しが届き、ブラウザがマイクとカメラを聞くこと。
- iOS・Android の実機で、WebView が許可を求め、サーバー以外のオリジンが断られること。

## G1: 音声入力 (押している間)

G0 の測定 ([voice-input-whisper-group-2026-10-24.md](../research/open/voice-input-whisper-group-2026-10-24.md)) で道を決めた。今のチャットの道 (グループを空けるために LLM を下ろし、文字にして Whisper を下ろす) は、音声入力 1 回ごとに次の答えが 7〜30 秒遅れる。dev では LLM と Whisper が同時に GPU に載るので、**LLM を下ろさず、Whisper も載せたままにする**。

| 何 | どこ |
| --- | --- |
| `POST /api/fs/ai/chat/transcribe` (multipart の `audio`)。読むのは 5 MiB まで (チャンクごとに数える。本体の上限も同じ大きさ)。ブラウザの入れ物 (webm・ogg・mp4) を読むのは ffmpeg だけで、先頭の 62 秒を 16 kHz のモノラル FLAC にして Whisper へ渡す。ブラウザの録音は見出しに長さが無いので、長さは出来た FLAC で測り、60.5 秒を超えたら 422。音声はどこにも残さない (作業ファイルは終わりでも失敗でも消える)。利用者ごとに同時 1 本 (429)。グループを別の仕事が長く持っているときは 503。文字起こしの結果は `{text, language}` | `src/ai_chat/voice.rs`・`api/ai_chat.rs`・`api/error.rs` (`VoiceRefusal` の状態の割り当て) |
| 優先度: `InteractiveLease::for_tool(group, "voice-input-<uid>", 20 秒)` で、同じグループのインデックスは止まる。モデルは下ろさない。Whisper が GPU を離れるのは、別の仕事がグループを取るとき (`gpu_group`) | 同上 |
| `AiService::transcribe_bytes`: ファイルのパスでなくメモリのバイト列を同じ経路 (`/api/ai/transcribe`) へ。`/api/ai/` のパスは `ai_service_client` の外に書かない番人のまま | `core/src/ai_service_client/mod.rs` |
| `/ai/status` の `voice_input`: 設定が入っていて、エンドポイントの表に whisper の行があり、巡回が「止まっている」と見ていないとき真 (まだ調べていない行は真)。安全な文脈かどうかはブラウザでしか分からないので、フロントの `useMediaAvailability` が見る | `status_payload.rs`・`api.generated.ts` |
| 画面: 入力欄の「+」の横にマイクのボタン (`ComposerMicButton`)。ポインタを押している間、またはフォーカスして Space・Enter を押している間だけ録音する。録音中は危険色の丸と秒数が出る (開いているマイクの見える印)。離すと文字にして入力欄の末尾に足す (送らない)。60 秒で自動で止まる。短すぎる押し (0.3 秒未満) は捨てる。コンポーネントが消えると録音も要求も捨ててマイクを放す。使えないときはボタンを無効にして理由を `title` に出す (平文の HTTP・録音できないブラウザ・サーバーが使えない) | `AIChat/ComposerMicButton.tsx`・`useVoiceInput.ts`・`voiceRecording.ts` (純粋な関数)・`chatSessionsApi.transcribeVoice`。殻 (`AIChat.tsx`) に足したのは `voiceInput`・`onNotice` の 2 行 |

### 試験 (G1)

- cargo: `voice.rs` の 3 本 (webm 2 秒が文字になり作業ファイルが残らない・空・大きすぎる・音声でない・65 秒・同じ利用者の同時 2 本目が 429 で別の利用者は通る・whisper の行が無い/設定が切れていると使えない)。`mutable_statics`・`layering`・API の契約・`/api/ai/` の番人・ts-rs の差分は通った。
- vitest: `voiceRecording.test.ts` (録音の型の選び方・時計・入力欄への足し方・ファイル名)。`controlNames`・`clickables`・`modalDialogs`・`theme` の番人は通った。
- 画面: e2e の模擬の `/ai/status` に `voice_input: true` を足し、入力欄にマイクのボタンが出る所を撮って確かめた (ダーク)。**e2e の `ch-guide`・`ch-thread` の「準備できた」の条件は、10-19 の「開くときは新しい会話にする」の修正のあとから、会話が開かず通らない** (この変更の前からの食い違いで、台本の側の直しは別)。

### 決めたこと (G1)

- 音声入力のために LLM を下ろさない。Whisper は載せたままにする。VRAM が足りない GPU (Whisper の約 2 GB と LLM が一緒に入らないもの) では、Whisper の読み込みが失敗するか Ollama が一部を CPU に置く。G0 は 12 GB の dev でしか測っていない。そのような GPU では、Whisper を別のグループに置くか、行を CPU にする (今の仕組みのまま)。専用の設定は足していない。
- Kokoro が入ったときの同じグループでの挙動は、F1 のあとに G0 を測り直す。

## H1: カメラの静止画

入力欄のマイクの隣にカメラのボタン (`ComposerCameraButton`)。押すと映像と「撮影」のボタンのダイアログ (`CameraCaptureDialog`、`useModalLayer`、初めて開くときに読み込む) が出て、撮った 1 枚が、ファイルを選んだときと同じ道 (`useChatComposer` の `attachFiles` → `readAttachmentFiles`) で添付になる。枚数・大きさの上限もその道のまま。

| 何 | どこ |
| --- | --- |
| 撮った絵を長辺 1536 px (解析に使う静止画と同じ大きさ) に縮め、拡大はしない。JPEG の品質 0.9。ファイル名は `camera-<日時>.jpg`。縮める計算は純粋な関数 | `AIChat/cameraCapture.ts` |
| ストリームはダイアログが出ている間だけ開き、閉じる・カメラを切り替える・壊れるとすぐ止める (カメラの灯りが点くのは見せている間だけ)。背面を先に開き、ボタンで前面と切り替える。撮った画像はメモリの中のファイルで、添付以外には残らない | `CameraCaptureDialog.tsx` |
| **ボタンを出す条件**: 使っているモデルが画像を受けない (`/ai/status` の行の `images: false`、T2 で入ったサーバーの答え) **かつ** キャプションの行が 1 つも無いときだけ出さない。画像を受けない行にも、バックエンドがキャプションの行で文字にしてから渡すので、それだけでは出さない理由にならない。まだ調べていない行 (`null`) でも出す。使えない環境 (平文の HTTP・API が無いブラウザ) では V0 の `useMediaAvailability` で、ボタンは出したまま無効にして理由を `title` に出す | `chatImagePolicy.ts` の `cameraOffered`・`useChatAgentSettings.ts` |
| 殻 (`AIChat.tsx`) に足したのは `cameraOffered` の 1 行 | |

### 試験 (H1)

- vitest: `cameraCapture.test.ts` (縮め方・拡大しない・不正な寸法・ファイル名・`cameraOffered` の 4 つの場合)。`controlNames`・`modalDialogs`・`clickables`・`styleConventions` の番人は通った (番人は、`.ui-primary-action` が既に言っている `display`・`gap` をモジュールに重ねて書いたのを見つけた。消した)。
- 実画面 (CDP) でカメラのダイアログを開くことは、dev が平文の HTTP なので、この環境では確かめていない。

## H2 (会話の中のカメラのフレーム)

G2 (ターン制の音声会話) のあとに回す。方針の H2 は「G の会話の中で『画面を見せる』を ON にしたとき」の機能で、G2 が前提なため。G2 は F の読み上げ (Kokoro) が入ってから。

## 実機で確かめていないこと (G1・H1 を足して)

- HTTPS の前に立つものがある環境と、スマホで、マイクの許可・録音・文字になること、カメラの許可・撮影・添付になること。
- Whisper と LLM が GPU に同時に載らない機械での音声入力 (G0 は 12 GB の dev だけ)。

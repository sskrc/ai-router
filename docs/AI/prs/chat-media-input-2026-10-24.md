# チャットのマイクとカメラ (2026-10-24、段 V0・G1・H1・G2・H2)

方針は [chat-features-2026-10-22.md](../plan/done/chat-features-2026-10-22.md) の V0・G・H。V0 はマイクとカメラの入口、G1 は押している間の音声入力、H1 は静止画のカメラ。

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

G0 の測定 ([voice-input-whisper-group-2026-10-24.md](../research/done/voice-input-whisper-group-2026-10-24.md)) で道を決めた。今のチャットの道 (グループを空けるために LLM を下ろし、文字にして Whisper を下ろす) は、音声入力 1 回ごとに次の答えが 7〜30 秒遅れる。dev では LLM と Whisper が同時に GPU に載るので、**LLM を下ろさず、Whisper も載せたままにする**。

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

## H2: 会話の中のカメラのフレーム

音声会話が入っている間だけ、「画面を見せる」のスイッチ (`ComposerCameraShare`) が出る。入れると、カメラが開き、2 秒ごとに 1 枚 (長辺 1536 px に縮めた JPEG、品質 0.7) だけが手元に残り (前の 1 枚は捨てる)、次に話しかけて送るメッセージに、その最新の 1 枚が付く。フレームは会話の行に保存しない。

| 何 | どこ |
| --- | --- |
| カメラのフレームを持つのは `useCameraShare` の中の 1 枚だけ。2 秒 (`SHARE_FRAME_INTERVAL_MS`) ごとに取り替え、10 秒より古いものは付けない。スイッチを切る・音声会話が終わる・ページを離れると、カメラを止めてフレームを捨てる | `AIChat/useCameraShare.ts` |
| **見えている印**: カメラが開いている間、入力欄の上にプレビュー (96×72) と、点滅する赤い点と「カメラの映像を送信中」を常に出す (録画中の灯りと同じ)。スイッチも危険色になる。カメラが使えない環境 (平文の HTTP・API が無い) では V0 の `useMediaAvailability('camera')` でスイッチを無効にして理由を `title` に出す | `ComposerCameraShare.tsx`・`ComposerCameraShare.module.css` |
| 要求に付ける形は H1 の画像の添付と同じ (`kind: 'image'`、`data` に data URL) に `live: true` を足しただけ。画面の吹き出しには、画像でなく「カメラの画像 (保存なし)」の印を出す (サーバーが記録する印と同じ形) | `chatAttachments.ts`・`chatTypes.ts`・`MessageAttachments.tsx`・`cameraCapture.ts` |
| サーバー: `ChatAttachment.live`。要求の中の最初の 1 枚だけを取り (2 枚目以降と、画像でないものは捨てる)、3 MiB を超えるものは捨て、画像として読む (画像を受けないモデルにはキャプションの行を通す)。モデルが読むのは「カメラの映像 (いま共有されている 1 枚。保存されません)」と、見えたものの文 (600 字まで)。**画像の元のバイトは、ファイルにもデータベースにも書かない。** 会話の行に残るのは、サイズ 0・本文なし・ファイルなしの印の行 (MIME `application/x-camera-frame`) だけ。編集で呼び戻しても、印は添付として戻らない | `ai_chat/attachments.rs`・`persistence.rs` (`record_attachments`)・`mod.rs` |

### 決めたこと (H2)

- **見えたものの文は、そのターンの文の一部として残る** (履歴の `model_content` に入る。画像でなく文)。モデルは次のターンでも「さっきカメラに見えていたもの」を知っていられる。1 枚 600 字まで。履歴に文も残したくなければ、ここを外す。(2026-10-30: 文を吹き出しに出し、利用者が消せるようにした。[chat-camera-text-2026-10-30.md](chat-camera-text-2026-10-30.md)。長さは 512 字)
- スイッチは音声会話の間だけ。文字で打つ送信 (入力欄の送信ボタン) には付けない (カメラを見せたまま打つ使い方は、この段では作らない)。
- 間隔は 2 秒で、設定にはしていない (`SHARE_FRAME_INTERVAL_MS` 1 か所)。

### 試験 (H2)

- cargo: `camera_frame_tests` 2 本。(1) 共有のフレーム 2 枚と普通の写真 1 枚を載せた要求を記録すると、会話の行にはサイズ 0 の印 1 つと写真だけが並び、セッションの添付のディレクトリには写真のファイル 1 つだけがあって、どのファイルにもフレームのバイトが含まれない。(2) 画像でない `live` は何も記録されない。`cargo clippy --workspace --all-targets -- -D warnings` と `ai_chat` の 294 本が通った。
- vitest: `cameraFrame.test.ts` (要求に `live: true` が付くのはフレームだけ・吹き出しには印だけでバイトを持たない・印は編集で戻らない)。tsc・ESLint・番人は通った。
- 実画面でカメラを開くことは、dev が平文の HTTP なので確かめていない。

## 実機で確かめていないこと (G1・H1・H2 を足して)

- HTTPS の前に立つものがある環境と、スマホで、マイクの許可・録音・文字になること、カメラの許可・撮影・添付になること。
- Whisper と LLM が GPU に同時に載らない機械での音声入力 (G0 は 12 GB の dev だけ)。

## G2: ターン制の音声会話

入力欄に「音声会話」のスイッチ (`ComposerVoiceConversationButton`)。入れると、マイクが開いたままになり、話し終えると文字になって送られ、答えが書き終わると F2 の 1 つのプレイヤー (`speechPlayer`) で読み上げられる。答えの読み上げ中に話しかけると、読み上げと答えの途中のターンが止まって、新しい話を聞く。

| 何 | どこ |
| --- | --- |
| **無音検出** (純粋): フレームごとの音の大きさ (RMS) から、話し始めと話し終わりを返す。始まりと続きで別のしきい値 (ヒステリシス。語尾の小さい声を切らない)・床の適応 (静かなフレームに追従)・最初の 400 ms は部屋の音を覚えるだけで何も呼ばない (うるさい部屋を話者と間違えない)・200 ms 未満の音 (クリック・咳) は話ではない・0.9 秒の静けさで終わり・55 秒で強制的に切る (サーバーの上限は 60 秒) | `AIChat/voiceActivity.ts`・試験 9 本 |
| **状態機械** (純粋): 聞いている → 話を聞いている → 文字にしている → 答えを考えている → 読み上げている。イベントと状態から次の状態とやること (マイクを開く・再生を止める・ターンを止める・録音を送る・メッセージを送る…) を返す。場面に合わないイベントは何も変えない。閉じるときは再生・ターン・録音・マイクを全部片付ける | `AIChat/voiceConversation.ts`・試験 10 本 |
| マイクの扱い (ブラウザ側): 30 ms ごとに音の大きさを読み、録音を 1 本回し続けて、話し終わりでその録音 (話の前の静けさを含む) を渡して次を始める。誰も話していない間は 4 秒ごとに録音を捨てて始め直す。0.35 秒未満は捨てる。`close` でデバイスを放す。読み取りは `setInterval` なので、裏のタブでも聞き続ける | `AIChat/voiceMicrophone.ts` |
| フック: 状態機械のやることを実行し、起きたことを返す。文字起こしは G1 の API (`transcribeVoice`)。送信は入力欄と同じ `thread.send`。答えが書き終わる (`loading` も `isStreaming` も下りる) と読み上げを始める。読み上げ中は検出の大きさに 0.5 を掛け、スピーカーの音で話し始めたと誤認しにくくする (エコーキャンセルは getUserMedia の設定) | `AIChat/useVoiceConversation.ts` |
| 画面: スイッチは入っている間ずっと、危険色・脈打つ輪・今の状態の文字 (聞いています・話を聞いています…) を出す。常時マイクの見える印。使えない理由 (平文の HTTP・サーバーが文字にできない・読み上げが無い) は `title` | `ComposerVoiceConversationButton.tsx`。殻 (`AIChat.tsx`) は `useVoiceConversation` の呼び出しと `voiceConversation` を渡す行 |
| 音声会話の間、入力欄の「答えを自動で読む」(`useAutoSpeak`) は読まない (二重に読まない) | `useAutoSpeak(messages, suspended)` |

### 決めたこと (G2)

- **答えは書き終わってから読む。** プレイヤーは読む単位を先に受け取る作りで、書いている途中の答えを足せない。文ごとに作って鳴らすので、答えが長くても最初の 1 文の合成だけで鳴り始めるが、答えが書き終わるまでの時間は待つ。書きながら読むのは、プレイヤーに「続きを足す」口を足してから (G2 の次)。
- 話しかけたときは、読み上げの途中のターンも止める (ストップボタンと同じ)。
- 検出は音の大きさだけ (機械学習の検出は使わない)。騒がしい場所やスピーカーの音の大きい環境では誤検出がありうる。しきい値は `DEFAULT_VAD` の 1 か所。

### 試験 (G2)

- vitest: `voiceActivity.test.ts`・`voiceConversation.test.ts`。ブラウザの部分 (`voiceMicrophone.ts`・フック) はデバイスが要るので試験していない。`controlNames`・`clickables`・`modalDialogs`・`styleConventions`・`translationKeys` の番人と tsc・ESLint は通った。
- 実機 (HTTPS・スマホ・実際の話し声) は device-verification-pending に書いた。

## e2e の台本の直し

`ch-*` の 11 場面は、10-19 の「開くときは新しい会話にする」(空の会話は再利用する) から、会話が開かず「準備できた」にならなかった。場面の会話を、一覧では空の会話として載せる (`message_count: 0`) ようにし、詳細で本当の中身を返す。11 場面とも通る。`checks/chat.mjs` の `chat not ready` は、別の担当の直しに任せた。
- 音声会話の間にカメラを見せ、答えがカメラの様子に触れること。フレームが会話の行・ディスクに残らないこと (実機の dev のデータで `ai-chat-attachments` を見る)。

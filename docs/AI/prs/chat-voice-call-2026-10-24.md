# チャットの読み上げを音声会話だけにし、音声会話を通話の画面にした (2026-10-24)

方針は [chat-voice-call-2026-10-24.md](../plan/done/chat-voice-call-2026-10-24.md)。

ユーザーの指示 (10-24): 「自動で読む」・読み上げの声 (キャラ) の設定・答えの左下の再生ボタンは要らない。
音声会話のボタンをやめ、空の入力欄の送信ボタンを音声会話の入口にする。音声会話の間は入力欄を消してビデオ通話のような画面にし、
思考は既定で無し (利用者が変えられる)。

## 何を変えたか

| 変更 | 場所 |
| --- | --- |
| 「自動で読む」と声の選択を消した。保存していた `speech.voice.<uid>`・`speech.autoRead.<uid>` は読まない。声は画面の言語の最初の声 (`pickVoice(voices, language)`) | `ComposerSpeechControls.tsx`・`useAutoSpeak.ts`・`lib/speech/speechSettings.ts` を削除・`hooks/useSpeech.ts`・`DubControl.tsx` |
| 答えの読み上げボタンを消した。`SpeakButton` は音声プロジェクトのプレビューが使うので残す | `ChatMessage.tsx` |
| 送信ボタンを 3 つの顔にした: 答えている間は停止、文字か添付があれば送信、空なら音声会話を始める。使えないとき (平文 HTTP・文字起こし無し・読み上げ無し) は押せず、理由が `title` | `ComposerSendButton.tsx` (新)・`ChatComposer.tsx`・`ComposerVoiceConversationButton.*` を削除 |
| 音声会話の間は、会話の枠 (スレッドと入力欄) の代わりに通話の画面。状態で動く円と状態の文、最後の行の字幕 (答えは読み上げる文、`speakable`)、隅にカメラの自分の映像、下に丸いボタン (画面を見せる・思考・終了) | `VoiceCallView.tsx`・`VoiceCallView.module.css` (新)・`AIChat.tsx`・`ComposerCameraShare.*` を削除 |
| 音声会話の思考は会話の間だけの選択。入るたびに「無し」から始まり (切り替えられる行のとき)、通話の画面のスライダーで変えられる。保存しない。終わると入力欄の選択 (保存したもの) に戻る | `useChatAgentSettings.ts` (`spokenConversation`・`setSpokenConversation`) |
| 文言: `chat.voiceChat` に `title`・`start`・`end`・`thinking`、`toggle` を削除。`speech.voice`・`speech.auto` を削除 | `locales/{ja,en}/translation.json` |

## 決めたこと

- **思考の「会話の間だけ」は `useChatAgentSettings` の中に持つ。** 要求に載せる値は `current()` の 1 か所で決まるので、
  音声会話から送る要求も入力欄から送る要求も同じ道を通る。会話の開閉は `AIChat` がレンダー中に
  `voiceConversation.phase` から合わせる (カメラを閉じるのと同じ形)。
- **通話の画面はメディアの地 (`--media-ground`) に描く。** 両テーマで暗い。思考のスライダーだけはクロームのカードに載せ、
  モデルのメニューと同じ見え方にする。
- **通話の間はスレッドを外す。** 終えるとスレッドに会話がそのまま残っている。

## 試験

- `useChatAgentSettings`: 入ると「無し」・会話の中の選択は保存されない・リセット・終えると入力欄の選択に戻る・入り直すとまた「無し」・切り替えられない行は送らない。
- `ComposerSendButton`: 空なら音声会話・中身があれば送信・答えている間は停止・使えないときの理由。
- `pickVoice`: 言語の最初の声 (旧 `speechSettings.test.ts` から移した)。
- e2e `voice-call` (`checks/chat.mjs`): 空の送信ボタンから入る・入力欄とスレッドが消える・「思考: 無し」・スライダーで「高」・カメラの映像・「終了」で入力欄に戻る・入力欄の思考の保存に触れない・答えに読み上げボタンが無い。幅 1440 と 390 で撮って見た。
- tsc・eslint (変えたファイルにエラー無し)・vitest 全部 (239 ファイル・2072 件)・e2e `checks/chat.mjs` 全部。
  `long-opens-and-follows-at-the-bottom` だけ落ちるが、HEAD (この変更の前) のビルドでも同じく落ちる (`followed: false`)。

## 確かめていないこと

- 実物のマイク・Whisper・Kokoro で、通話の画面の状態の移り変わりと、最初の 1 往復が思考なしで送られること
  (e2e は Chrome の偽のマイクで「聞いています」までを見た)。[device-verification-pending-2026-10-13.md](../research/done/device-verification-pending-2026-10-13.md) の G2 に足した。

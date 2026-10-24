# チャットのマイクとカメラの入口 (2026-10-24、段 V0)

方針は [chat-features-2026-10-22.md](../plan/open/chat-features-2026-10-22.md) の V0。音声入力 (G) とカメラ (H) の前提を入れた。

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

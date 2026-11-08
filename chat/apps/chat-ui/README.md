# @sskrc/chat-ui

AI のチャットの画面。会話の一覧・スレッド・入力欄・承認のカード・音声の会話までを描く。
どのサーバーにもアプリのファイルにも触らない。サーバーとの通信は `ChatTransport`、アプリの部品は
`ChatHost` として、組み込む側が渡す (ai-router-2026-11-01.md §7)。

組み込み方は 2 つ。

| 組み込み先 | 使うもの |
| --- | --- |
| React のアプリ | `@sskrc/chat-ui/AIChat` を `ChatHostContext`・`ChatTransportContext` の中に置く (RAG-System の `RagSystemChat/` がその例) |
| React を使わないページ | カスタム要素 `<ai-chat>` (下) |

## 素の HTML のページに置く

```html
<link rel="stylesheet" href="chat-ui.css" />   <!-- ソースを読むバンドラなら要らない (下の「CSS」) -->
<script type="module" src="main.js"></script>
...
<ai-chat id="chat" locale="ja" theme="dark"></ai-chat>
```

```js
// main.js
import '@sskrc/chat-ui/register';          // <ai-chat> を登録する (import 1 つ)
const chat = document.getElementById('chat');
chat.transport = myTransport();                  // 通信は必ず渡す。渡すまで何も描かない
```

名前や登録の時期を選びたいときは `import { defineAiChatElement } from '@sskrc/chat-ui/element'` を呼ぶ
(`defineAiChatElement('my-chat')`。同じ名前なら何度呼んでもよい。別のものが使っている名前なら名指しで落ちる)。

動く最小の例が `examples/plain-html/` にある。サーバーの代わりに台本で答える `ChatTransport`
(`scriptedTransport.js`) で、メッセージを送る・応答が流れる・承認のカードが出る、まで通る。
`pnpm check:example` がこの例をビルドして headless Chrome で動かし、上のことと下の約束を確かめる
(Node 22 と `google-chrome` が要る)。

### 属性 (文字列)

| 属性 | 値 |
| --- | --- |
| `theme` | `dark` か `light`。要素に `data-theme` として付く。無ければ、要素より上の `data-theme`、それも無ければ `dark` |
| `locale` | `ja` か `en`。無ければページの `lang`、それも無ければ `en` |
| `embedded` | 真偽。エディタの横の細い面板としての描き方 |
| `autofocus` | 真偽。入力欄に焦点を置く |
| `selected-file-uuid` | 利用者が開いているファイルの id (ファイルを持つアプリのため。ターンの要求に載る) |

### プロパティ (オブジェクト)

| プロパティ | 型 | 役目 |
| --- | --- | --- |
| `transport` | `ChatTransport` | サーバーとの通信 (`chatTransport.ts`)。会話の保存・ターンと流れ・承認の実行・添付・設定。**必須**。差し替えると、新しいサーバーに会話の一覧から聞き直す |
| `host` | `Partial<ChatHost>` | アプリが持つ部品 (`chatHost.ts`)。渡さなかったものは `standaloneChatHost` |
| `colors` | `Record<string, string>` | `--chat-*` の変数。`chatTheme.skin.css` が一覧。ほかの名前は警告して捨てる。スタイルシートで `ai-chat { --chat-… }` と書くのと同じ |

同じ task の中で続けて代入すれば、描くのは 1 回。要素が定義される前に代入したものも、定義されたときに引き継ぐ。

### 通信 (`ChatTransport`)

20 を超える呼び出しがある。使わないものは `unsupportedTransport(overrides)` に任せるとよい: 全部が
`ChatTransportError` で断る transport に、アプリが答えられる呼び出しだけを上書きする。断られた呼び出しは、
その操作の失敗として画面に出る。読み上げが無いアプリは `noSpeech` (既定)。
「できること」の画面は、パネルを開いたときに `fetchCapabilities` (チャットサーバーの `GET /v1/capabilities`) を読んで組み立てる (`capabilityGuide.ts`)。読めないとき・呼び出しが無いときは、「使える機能は接続しているアプリによって変わります」の 1 文と、アプリのツールと添付だけになる。

アプリのサーバーの側は、サーバー用の SDK `@sskrc/chat-sdk` (`chat/apps/chat-sdk-ts`) で書ける。`ChatBackend` がチャットサーバーの
ターンをこの transport が読む出来事にして返し、`fetchStatus` は `chatStatus(await backend.capabilities(user))`、`fetchCapabilities`
は `backend.capabilities(user)` (利用者の短いトークンでの `/v1/capabilities`) で答えられる。最小の例 `apps/example-minimal-chat/` は、
この 2 つをこの形で答える (例はチャットのファイルを画面に返す道を持たない)。`attachmentUrl` の道でチャットのファイルを返すアプリは、
`backend.fileContent` の答え (SDK の `fileResponse` を通したもの) をそのまま返すか、Node の `http` なら `proxyFile` で書く。本文と型だけを
写すと、道具が作ったページがアプリのオリジンで動く。

### ホストの部品 (`ChatHost`)

値の 4 つ (`user`・`fullAccessEnabled`・`cardKinds`・`tools`) は、どのアプリも持つ (渡さなければ `standaloneChatHost`)。
残りはアプリの部品で、**どれも任意**。渡さなければ、チャットはその部品が要る操作を出さない (`chatHost.ts`)。
ファイルを持たないアプリは 1 つも渡さなくてよい。部品のうち `FilePreview`・`FileThumbnail`・`ThumbnailSync`・`PlacePicker`・`BackLayer` は
React の部品なので、渡すのは React を使うアプリ。`jobs` (値と関数) と `showInApp` (関数) は、React の無いページからも渡せる。

| `host` の項目 | 渡さなければ | 渡すと |
| --- | --- | --- |
| `user` | 誰もサインインしていない | アバターの見た目と、選択の保存先の鍵 (`id` はアプリの利用者の id。文字列) |
| `fullAccessEnabled` | `true` | `false` で「全部を許可」を出さない |
| `cardKinds` | 空 (どのカードも汎用で描く) | カードの `kind` ごとの描き方 (React の部品) |
| `tools` | 空 | アプリのツールの表示名 (`labels`)・「できること」の説明 (`descriptions`)・種類 |
| `words` | 「保存」「アプリで開く」の一般の文 | 保存のボタンと保存先の選びの題 (`save`・`saveTitle`、`{{name}}` はファイル名)・`showInApp` のボタンの名前を、言語ごとにアプリの言葉で (「フォルダに保存」など) |
| `jobs` | 仕事を追わない。道具の結果の仕事の行は描かない | アプリのツールが始めた仕事の進み (`list`・`track`・`look`) |
| `FilePreview` | 答えが指したアプリのファイルは、名前・種類・大きさだけ。押しても何も開かない | ファイルのカードがボタンになり、アプリのビューアで開く (前後のファイルへ送れる) |
| `FileThumbnail` | 種類のアイコン。画像と動画も行で並ぶ | アプリの縮小画像。画像と動画はタイルで並ぶ |
| `ThumbnailSync` | 縮小画像は最初に描いたまま | スレッドのアプリのファイルの id (フォルダは除く) を受け、後からできた縮小画像に描き替えさせる |
| `showInApp` | ボタンを出さない | ファイルのカードに「アプリの一覧で開く」ボタン |
| `PlacePicker` | 会話のファイルをアプリへ保存する操作を出さない。場所を尋ねる質問 (`ask_user` の `pick`) は文字で答える | 保存のボタン (保存は transport の `saveAttachment(id, place)`) と、質問の場所を選ぶボタン |
| `BackLayer` | 重ねたもの (ビューア・楽譜) は自分の閉じるボタンで閉じる | アプリの「戻る」で閉じる層に入れる |
| `simulationPage` | **無い** | シミュレーションを動かすページの場所 (下) |

アプリのファイルは、アプリのツールが `presented_files` (ダウンロードの `uploaded` も) の行で名指す: `{ id, name, kind?, size?, mime?, place?, note? }`
(`AppFile`)。`id` はアプリが決める id で、チャットは行をそのまま (アプリが足したほかの欄も) アプリの部品に返す。
`kind` は `folder`・`image`・`audio`・`video`・`text`・`document`。`place` は置き場所のアプリの言い方で、全部が同じなら見出しに 1 回だけ出る。

楽譜 (`.abc`) は、チャットが自分で描く (`ScoreViewer`。abcjs、版は固定)。楽譜は transport の `attachmentUrl` (会話のファイル)
か `fileUrl` (アプリの仕事の出力) から `readUrl` で読む。大きさの分かる会話のファイルは、1 MiB を超えれば取りに行かない。
仕事の出力は大きさを持たずに来るので、`readUrl` が全部を読み、1 MiB を超えていればそこで断る (`readUrl` は全体を返す取り決めで、
途中で打ち切れない)。描くのは、行の中の空白の並びを 1 つに畳んで 16,000 文字までで、`(` (スラー・連符) が 1,000 個までのもの。
それを超えるもの・空白だけのもの・abcjs が曲を見つけないものは描かずに、文字で出して理由を言う。abcjs は空白の並びと入れ子の `(` を
長さの 2 乗の時間で読むので、上限はページを止めない長さにしてある (`scoreLimits.ts`)。楽譜は描くときの 1 回だけ読む。
abcjs は描く間にインラインのスタイルと `<style>` を作るので、描く間だけ `setAttribute('style', …)` を CSSOM に替え、
`<style>` はページに入れる前に外す (`scoreDrawing.ts`)。`style-src 'self'` のページでも断られない。

## バンドラの無いページ: 1 ファイルの束

React・ui-kit・型・`<ai-chat>` の登録まで入った自己完結の ES モジュール 1 つと、CSS 1 つ。`pnpm build:bundle` が `dist/` に書く
(`vite.bundle.config.ts`。`pnpm build` の出力と同じ `dist/` に並ぶ)。

| ファイル (`exports` の行) | 中身 |
| --- | --- |
| `@sskrc/chat-ui/bundle` (`dist/ai-chat.bundle.js`) | 読み込むと `<ai-chat>` が登録される。ページのスクリプトに要るもの (`defineAiChatElement`・`ChatTransportError`・`unsupportedTransport`・`noSpeech`) をここから export する |
| `@sskrc/chat-ui/bundle.css` (`dist/ai-chat.bundle.css`) | ui-kit の基本の CSS・チャットの CSS Modules・スキン。数式の字体は `data:` の URL で入っている (ページの `font-src` に `data:` を許す) |

```html
<link rel="stylesheet" href="/chat-ui/ai-chat.bundle.css" />
<script type="module" src="/main.js"></script>   <!-- main.js: import './chat-ui/ai-chat.bundle.js' -->
...
<ai-chat id="chat" locale="en" theme="dark"></ai-chat>
```

`<script type="module">` 1 本と `<link>` 1 本が、ページに足すものの全部です。インラインのスクリプト・スタイルは足しません (`script-src 'self'`・
`style-src 'self'` のページで動く)。ダイアログの読み込み (`import()`) は 1 ファイルに折り込んであります。配るのは組み込む側の仕事で、
`apps/example-minimal-chat/` は、パッケージの `exports` 越しに 2 ファイルを見つけて自分のサーバーから返す形です。

## 訳

要素は自分の i18next の実体を持つ (`i18next.createInstance()`)。ui-kit の束とチャットの束 (`elementLocales.ts`) で始めて、
`locale` 属性で切り替わる。理由は 2 つ: ホストのページに i18next が無くても動く、ページが自分の i18next を持っていても
その言語や訳を変えない (グローバルの実体に触らない)。ページの言葉は要素の束に入らない
(アプリ自身の種類のカードが言葉を持つなら、そのカードがアプリの言葉で書く)。

React のアプリは、要素を使わずに ui-kit の束 (`@sskrc/ui-kit/locales`) とチャットの束
(`@sskrc/chat-ui/locales` の `resources`) を、自分の i18next に `addResourceBundle` で足す
(RAG-System の `i18n.ts`)。

## CSS

要素は **light DOM** に描く (shadow DOM は使わない)。CSS Modules の名前は hash なのでページと衝突せず、
ダイアログは `<body>` に出るので shadow の外に届く。見た目は `--chat-*` の変数で渡す。

- **ソースを読むバンドラ** (RAG-System の frontend-web がそう。`exports` はソースの TS を指す): `@sskrc/chat-ui/element`
  (か `register`) を import すれば、チャットの CSS と ui-kit の基本の CSS (`@layer global`) が付いてくる。
  ページの層なしの CSS が勝つ。
- **`dist/` を読むバンドラ** (`examples/plain-html`): `pnpm build` が書く `dist/chat-ui.css` (ui-kit の基本の CSS・チャットの
  CSS Modules・スキンを 1 つにしたもの) を `<link>` で読む。インラインの `<style>` は足さない。`dist/` の JS は ui-kit・
  chat-types・react を外の依存として import するので、これも束ねるバンドラが要る。バンドラの無いページは、依存まで束ねた
  1 ファイルを読む (次の「バンドラの無いページ」)。
- 要素は `display: block; height: 100%` (層の中)。大きさはページが決める (`ai-chat { height: 600px }`)。

light DOM の代償として、次のことをページが受け入れる。

- ui-kit の基本の CSS は `*` の `margin`・`padding` を 0 にし、`body` の字体と色を決める。
- ダイアログが開いている間に後ろを `inert` にするのは、`<body>` の直下の `#root` だけ。ページの本体を `#root` に入れると効く。
- 数式 (KaTeX) の出力は `style` 属性を持つので、`style-src` に `'unsafe-inline'` を許さないページでは数式の寸法が崩れる。
  チャット自身は `style` 属性を字句で書かず、色は CSSOM (`style.setProperty`) で付けるので、`style-src 'self'` だけでも動く
  (`examples/plain-html/index.html` の方針で確かめている)。

## 要素が守ること

- インラインのスクリプト・`<style>` を足さない。
- 要素が `<body>` から外れたら、React の root・ダイアログ・キーボードの listener・観察を全部片づける。
  文書の中での移動 (`appendChild`) では片づけない。
- 複数の `<ai-chat>` は互いに独立 (サーバー・言語・テーマ・会話がそれぞれ別)。

## シミュレーションのページと CSP

モデルが書いたページを動かす「シミュレーション」のカードは、**パッケージが配る 2 つのページ**で動かす。

| ファイル (`exports` の行) | 役目 |
| --- | --- |
| `@sskrc/chat-ui/assets/simulation-host.html` と `simulation-host.js` | カードが `<iframe>` で開くページ。枠 (`simulation-frame.html`) を持つだけで、動かすのはモデルのページではない |
| `@sskrc/chat-ui/assets/simulation-frame.html` | モデルのページが動く枠 (取得・XHR・WebSocket・画像・スクリプトの外への道は閉じてあります。WebRTC だけは、`webrtc 'block'` を実装したブラウザでしか閉じません) |

3 つのファイルは**同じ場所**に置く (互いを相対の名前で呼ぶ)。

**既定の場所は無い。** 組み込む側が、配った `simulation-host.html` の URL を `host.simulationPage` で渡す。渡さなければ
シミュレーションのカードは「このアプリでは使えません」と言い、ソースの表示だけが残る (動かす釦は出ない)。

**初めて見るシミュレーションは、コードを開いた状態で「動かす」を出す。** 動かすのは、押したときだけで、押したあとは (そのタブの間) 同じシミュレーションのコードは閉じて出る。枠は、アプリのデータ・保存先・ログインに届かず、取得・XHR・WebSocket・画像・スクリプトでの外への道も閉じてあるが、**WebRTC だけは、`webrtc 'block'` を実装していないブラウザ (2026-11 の Chrome を含む) では閉じない** (枠の中のページが、知っていることを UDP で外へ出せる)。それで、読んだコードだけを動かしてもらう。この確認は、ツールの「常に許可」の仕組みとは別で、混ぜない。

組み込む側は、この 2 ページを配り、**方針を満たす**。方針はアプリの持ち物で、パッケージは決めない。RAG-System の値は
`deploy/content-security-policies.env` にある。

| ページ | 方針 (`deploy/content-security-policies.env` の変数) | 付けるヘッダー |
| --- | --- | --- |
| `simulation-host.html` | `SIMULATION_HOST_CONTENT_SECURITY_POLICY` (sandbox・`frame-src 'self'`・`script-src 'self'`・`frame-ancestors 'self'`) | `X-DNS-Prefetch-Control: off`・`Referrer-Policy: no-referrer` |
| `simulation-frame.html` | `SIMULATION_FRAME_CONTENT_SECURITY_POLICY` (sandbox・`default-src 'none'`・インラインだけ許す) | 同じ 2 つ。**`X-Frame-Options` を付けない** (枠を開くのは、不透明な origin の sandbox のホストページ) |

- 方針は、ページの `<meta>` にも同じものが入っている (ヘッダーが無いときの保険)。ヘッダーで送る方が強い。
- `simulation-host.html` を開くページ (アプリ本体) の `frame-src` を絞っているなら、ホストページの場所を許す。
- RAG-System の組み立て方: `apps/frontend-web/vite.config.ts` の `chatSimulationPagesPlugin` が、3 つのファイルを
  パッケージの `exports` 越しに読み、ビルドでは束に入れ、dev ではサーバーが返す。リポジトリには写しを置かない。
  方針は Caddy が送る (`setup/container/80-caddy.sh`)。試験 `simulationFrame.test.ts`・`caddyFrontendPolicy.test.ts` が、
  ページ・方針・配る側を突き合わせる。

## 試験の道具

- `@sskrc/chat-ui/testing/fakeChatHost`・`WithChatHost` は、アプリの試験が使う。
- `examples/check.mjs` は、`chat/apps/e2e-kit/chrome.mjs` (AI-Router の `apps/e2e-kit/chrome.mjs` の写し。Chrome を DevTools で動かす道具。最小の例の確認も同じものを使う) で Chrome を動かす。
  2 つの写しがずれないように、同じ指紋を `src/__tests__/e2eKitCopy.test.ts` が見る。

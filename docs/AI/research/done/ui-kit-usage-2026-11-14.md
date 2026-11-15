# ui-kit の中身と、3 つの製品での使われ方 (2026-11-14)

調べたことの記録で、**事実だけ**を書く。直し方・推奨は書かない (方針は `plan/open/ui-kit-dissolution-2026-11-14.md`)。

背景: 2026-11-14 に利用者が「共通化したかったのは AI-Chat の UI と通信の仕組みだけ。ほかの UI の共通化は考えていない。AI-Chat・AI-Router は RAG-System とは完全に別のもの。ui-kit は解体する」と決めた。その段取りに要る事実を、ui-kit の実物と、`@sskrc/ui-kit` を読む 3 つのリポジトリの実物から集めた。

## 0. 調べたもの

| リポジトリ | 手元 | 見たコミット | `@sskrc/ui-kit` の版 (取り込み) |
| --- | --- | --- | --- |
| ui-kit (`sskrc/ui-kit`) | `~/Desktop/ui-kit` | `6cc5875` (package 0.3.0。タグ `v0.1.0`・`v0.2.0`) | - |
| ai-chat (`sskrc/ai-chat`) | `~/Desktop/ai-chat` | `1a67852` | 0.3.0 (`ui-kit-assets.manifest.json`: Release `v0.2.0`・`sskrc-ui-kit-0.3.0.tgz`・156,978 バイト) |
| AI-Router (`sskrc/ai-router`) | `~/Desktop/ai-router` | `1e5de53` | **0.2.0** (Release `v0.1.0`・`sskrc-ui-kit-0.2.0.tgz`・152,392 バイト)。0.3.0 の `container` は取り込んでいない |
| RAG-System | `~/Desktop/RAG-System-2` | `607614c9` (作業ツリーに他の子の未コミットの変更がある。`apps/frontend-web` には無い) | 0.3.0 (ai-chat と同じ tarball) |

数え方: 行数は `wc -l`。import は `@sskrc/ui-kit` を名指す文を、試験と設定 (`vite.config.ts`・`eslint.config.js`・`package.json`) を分けて数えた。「閉包」は、実際の `import` と CSS の `@import` を相対パスで辿って得たファイルの集合 (道具は調査の間だけ使った使い捨て)。AI-Router の `chat/` は ai-chat への分離のあとの凍結した写しで、A1 で消す予定のため ([chat-product-split-2026-11-07.md](../../plan/done/chat-product-split-2026-11-07.md))、数に入れない (参考に 71 参照・44 ファイルが同じ形で ui-kit を読んでいる)。

## 1. ui-kit の全部の中身

### 1.1 規模

`src/` と `assets/` の非試験 77 ファイル・10,606 行、試験 29 ファイル・3,099 行。ほかに `eslint-rules.js` (38 行)・`scripts/` (293 行)・`docs/AI/`。

| 区分 | 非試験 (ファイル / 行) | 試験 (ファイル / 行) | 中身 |
| --- | --- | --- | --- |
| `components/` | 13 / 1,169 | 1 / 240 | `ConfirmDialog`(+CSS Module)・`DrawerMenuButton`・`MediaLightbox`・`OverlayScrollbar`・`PlaybackToggleButton`(+CSS Module)・`readerScroll`・`ScriptedPreviewFrame`・`SelectMenu`・`ServiceUnavailableNotice`・`StatusPane`・`ZoomableImage` |
| `hooks/` | 7 / 752 | 3 / 486 | `useEventCallback`・`useIsCompact`・`useIsMobile`・`useModalLayer`・`useOwnedAudioContext`・`usePortalTarget`・`useStagePanZoom` |
| `markdown/` | 16 / 2,795 | 9 / 782 | `GrowiMarkdownPreview`(811)・`growiRemarkPlugins`・`remarkPipeline`・`mathDelimiters`・`imagePolicy`・`markdownClasses`・`markdownSanitizeSchema`・`mermaidSvg`・`mermaidFrameClient`・`mermaidFrame/{entry,frame,protocol,render}`・`plantUmlServer`・`plantuml-encoder.d.ts`・`markdown.css`(1,059) |
| `shortcuts/` | 12 / 1,076 | 4 / 404 | `registry`・`keys`・`dispatch`・`context`・`ShortcutProvider`・`ShortcutModalScope`・`ShortcutHelp`(+CSS Module)・`KeyChip`(+CSS Module)・`editableTarget`・`index` |
| `speech/` | 6 / 353 | 2 / 187 | `audioPlayer`・`speechEngine`・`speechError`・`speechSource`・`speechText`・`useSpeech` |
| `styles/` | 5 / 2,663 | 0 | `tokens.css`(597)・`base.css`(2,019)・`shell.css`(30)・`index.css`(9)・`global.css`(8) |
| `theme/` | 5 / 392 | 2 / 312 | `theme`(195)・`ThemeContext`・`ThemeProvider`・`breakpoints`(97)・`index` |
| `utils/` | 8 / 1,214 | 6 / 556 | `clipboard`・`fileExtensions`(370)・`fileUtils`(303)・`ime`・`previewZoomMath`(188)・`randomId`・`svgSanitize`(166)・`utaformatixFormats` |
| `locales/` | 3 / 138 | 1 / 56 | `index.ts`・`ja.json`・`en.json` (各 61 行・37 キー) |
| `vendor/` | 1 / 2 | 0 | `katex.css` (`katex/dist/katex.min.css` を `@layer global` へ) |
| `assets/` | 1 / 52 | 0 | `theme-init.js` |
| `src/` 直下 | 0 | 1 / 76 | `exports.test.ts` |

`package.json` の `exports` は 53 行 (`./package.json` を含む)。`files` は `assets`・`src`・`eslint-rules.js`・`eslint.config.js`・`tsconfig.json`・`vitest.config.ts` で、組む手順 (`build`) は無い (ソースのまま配り、使う側のバンドラが組む)。tarball は 156,978 バイト (0.3.0)。

### 1.2 `exports` の全行と、各製品の import

数字は、その製品のそのファイルを import する**ファイル数** (非試験)。`(+試験・設定 n)` は試験・`vite.config`・`eslint.config` などの数。chat-ui の「推移」は、chat-ui が名指さないが、名指した部品の import の連鎖で入る (2.1 の閉包)。表の chat-ui は `~/Desktop/ai-chat/apps/chat-ui`、chat-admin は `apps/chat-admin`。

| exports の行 | ファイル | 行 | chat-ui (ファイル数) | chat-admin | AI-Router 管理画面 | RAG-System |
| --- | --- | ---: | --- | --- | --- | --- |
| `package.json` | `package.json` | 124 | - (+試験・設定 2) | - | - | - |
| `assets/theme-init.js` | `assets/theme-init.js` | 52 | - | - (+試験・設定 2) | - (+試験・設定 2) | - (+試験・設定 2) |
| `components/ConfirmDialog` | `src/components/ConfirmDialog.tsx` | 164 | 1 | - | - | 5 |
| `components/DrawerMenuButton` | `src/components/DrawerMenuButton.tsx` | 31 | 1 | - | - | 5 |
| `components/OverlayScrollbar` | `src/components/OverlayScrollbar.tsx` | 223 | 2 | - | - | 7 |
| `components/PlaybackToggleButton` | `src/components/PlaybackToggleButton.tsx` | 45 | 1 | - | - | 3 |
| `components/ScriptedPreviewFrame` | `src/components/ScriptedPreviewFrame.tsx` | 76 | 1 | - | - | 2 |
| `components/SelectMenu` | `src/components/SelectMenu.tsx` | 243 | 1 (+試験・設定 1) | - | 9 | 5 |
| `components/ServiceUnavailableNotice` | `src/components/ServiceUnavailableNotice.tsx` | 46 | 推移 | - | - | 1 |
| `components/StatusPane` | `src/components/StatusPane.tsx` | 98 | 1 | - | - | 63 |
| `components/ZoomableImage` | `src/components/ZoomableImage.tsx` | 70 | 2 | - | - | - |
| `components/readerScroll` | `src/components/readerScroll.ts` | 7 | 1 | - | - | - |
| `eslint-rules` | `eslint-rules.js` | 38 | - (+試験・設定 1) | - | - | - (+試験・設定 1) |
| `hooks/useEventCallback` | `src/hooks/useEventCallback.ts` | 26 | 14 | - | - | 38 |
| `hooks/useIsCompact` | `src/hooks/useIsCompact.ts` | 39 | 1 | - | - | 1 |
| `hooks/useIsMobile` | `src/hooks/useIsMobile.ts` | 32 | 1 | - | - | 7 |
| `hooks/useModalLayer` | `src/hooks/useModalLayer.ts` | 184 | 5 | 1 | 1 | 21 |
| `hooks/useOwnedAudioContext` | `src/hooks/useOwnedAudioContext.ts` | 71 | 1 | - | - | 1 |
| `hooks/useStagePanZoom` | `src/hooks/useStagePanZoom.ts` | 351 | 推移 | - | - | 2 |
| `locales` | `src/locales/index.ts` | 16 | 1 (+試験・設定 1) | 1 | 1 | 1 (+試験・設定 2) |
| `markdown/GrowiMarkdownPreview` | `src/markdown/GrowiMarkdownPreview.tsx` | 811 | 3 | - | - | 2 (+試験・設定 3) |
| `markdown/imagePolicy` | `src/markdown/imagePolicy.ts` | 75 | 推移 | - | - | - (+試験・設定 2) |
| `markdown/markdown.css` | `src/markdown/markdown.css` | 1059 | - | - | - | - |
| `markdown/markdownClasses` | `src/markdown/markdownClasses.ts` | 43 | 推移 | - | - | - (+試験・設定 1) |
| `markdown/markdownSanitizeSchema` | `src/markdown/markdownSanitizeSchema.ts` | 71 | 推移 | - | - | - (+試験・設定 1) |
| `markdown/mermaidFrame/entry` | `src/markdown/mermaidFrame/entry.ts` | 13 | - | - | - | - |
| `markdown/mermaidFrame/protocol` | `src/markdown/mermaidFrame/protocol.ts` | 60 | 推移 | - | - | - (+試験・設定 1) |
| `markdown/mermaidFrameClient` | `src/markdown/mermaidFrameClient.ts` | 160 | 推移 | - | - | - (+試験・設定 1) |
| `markdown/plantUmlServer` | `src/markdown/plantUmlServer.ts` | 18 | 推移 | - | - | 1 |
| `shortcuts` | `src/shortcuts/index.ts` | 35 | 2 | 1 | 1 | 18 (+試験・設定 3) |
| `shortcuts/editableTarget` | `src/shortcuts/editableTarget.ts` | 68 | 推移 | - | - | 2 |
| `speech/audioPlayer` | `src/speech/audioPlayer.ts` | 143 | 1 | - | - | 1 |
| `speech/speechEngine` | `src/speech/speechEngine.ts` | 36 | 推移 | - | - | - |
| `speech/speechError` | `src/speech/speechError.ts` | 9 | 推移 | - | - | 2 (+試験・設定 1) |
| `speech/speechSource` | `src/speech/speechSource.ts` | 12 | 2 | - | - | 1 |
| `speech/speechText` | `src/speech/speechText.ts` | 81 | 2 | - | - | 1 |
| `speech/useSpeech` | `src/speech/useSpeech.ts` | 72 | 1 | - | - | 2 (+試験・設定 1) |
| `styles/global.css` | `src/styles/global.css` | 8 | - | 1 | 1 | - |
| `styles/index.css` | `src/styles/index.css` | 9 | 1 | - | - | 1 (+試験・設定 1) |
| `styles/shell.css` | `src/styles/shell.css` | 30 | - | - | - | 1 |
| `theme` | `src/theme/index.ts` | 21 | - | 1 | 1 | 4 |
| `theme/ThemeContext` | `src/theme/ThemeContext.ts` | 28 | 1 | - | - | 1 |
| `theme/breakpoints` | `src/theme/breakpoints.ts` | 97 | 推移 | - | - | 10 (+試験・設定 1) |
| `theme/theme` | `src/theme/theme.ts` | 195 | 1 | - | - | 1 (+試験・設定 3) |
| `utils/clipboard` | `src/utils/clipboard.ts` | 53 | 1 | - | - | 9 |
| `utils/fileExtensions` | `src/utils/fileExtensions.ts` | 370 | 推移 | - | - | 6 (+試験・設定 4) |
| `utils/fileUtils` | `src/utils/fileUtils.ts` | 303 | 2 | - | - | 33 (+試験・設定 4) |
| `utils/ime` | `src/utils/ime.ts` | 25 | 2 | - | - | 5 |
| `utils/previewZoomMath` | `src/utils/previewZoomMath.ts` | 188 | 推移 | - | - | 2 |
| `utils/randomId` | `src/utils/randomId.ts` | 44 | 3 | - | 2 | 4 |
| `utils/svgSanitize` | `src/utils/svgSanitize.ts` | 166 | 推移 | - | - | 2 |
| `utils/utaformatixFormats` | `src/utils/utaformatixFormats.ts` | 65 | 推移 | - | - | 3 |
| `vendor/katex.css` | `src/vendor/katex.css` | 2 | 推移 | - | - | 1 |

表の読み方の注:

- `theme` (barrel `theme/index.ts`) と `shortcuts` (barrel `shortcuts/index.ts`) は、chat-ui は直には名指さないが、`GrowiMarkdownPreview` が `../theme` から `useTheme`・`schemeOfTheme` を、`SelectMenu` と `useModalLayer` が `../shortcuts` から `ShortcutModalScope`・`useShortcutScope`・`useShortcuts` を読む。chat-ui は `theme/ThemeContext`・`theme/theme`・`shortcuts` を直に名指す。
- RAG-System の「`styles/index.css` 1 + `styles/shell.css` 1」は `src/index.css` の `@import`。`markdown/markdown.css` と `styles/tokens.css`・`base.css` は `styles/index.css` から入るので、どの製品も名指さない。
- `markdown/mermaidFrame/entry` は RAG-System の `vite.config.ts` の `mermaidFramePlugin` が、`assets/theme-init.js` の位置から ui-kit のルートを割り出して直に読む (`exports` の行は使わない)。
- `ZoomableImage` は RAG-System では誰も import しない (`MediaLightbox` は `GrowiMarkdownPreview` の中から)。RAG-System が名指さない `exports` の行は 6 つ: `components/ZoomableImage`・`components/readerScroll`・`markdown/markdown.css`・`markdown/mermaidFrame/entry`・`speech/speechEngine`・`styles/global.css` (最後の 1 つは管理画面用)。そのほかの行は RAG-System が使う。
- `MediaLightbox.tsx` (122 行) は `exports` に行が無い。`ZoomableImage` と `GrowiMarkdownPreview` の中から使われる (`exports.test.ts` は「全ファイルが行か、行から届く」ことだけを見る)。ui-kit の README は `MediaLightbox` の `container` 引数を表にしている。

### 1.3 部品ごとの要点

| 区分 | 何をするか (ソースの冒頭の注から) |
| --- | --- |
| `useModalLayer` | ダイアログの層: 後ろを `inert`・焦点の出し入れ・Escape。**モジュールの状態**として `inertCounts`・`layerRoots`・`layerDialogs` を持つ (層の重なりを DOM から読む)。`../shortcuts` (`useShortcutScope`・`useShortcuts`) に依存 |
| `shortcuts/` | キーボードの 1 本のディスパッチャ。`ShortcutRegistryContext` (Provider が無いと `registry` は `null` で、スコープは登録されず `isBlocked` は常に false)・`registry.ts` の表 (キー・スコープの優先度。アプリは `registerShortcuts` で足す。RAG-System は `src/shortcuts/appShortcuts.ts`)・`ShortcutHelp` (一覧のシート) |
| `theme/` | `THEMES` の表 (`dark`・`light`)・`ThemeContext`・`ThemeProvider`・`breakpoints` (幅の境)。保存の鍵は `THEME_STORAGE_KEY = 'rag-theme'` |
| `markdown/` | 答え・ファイルの Markdown の表示: react-markdown + remark/rehype (数式 KaTeX・CJK・directive・絵文字・GFM)・コードの色づけ (highlight.js を動的 import)・PlantUML (アプリが `PlantUmlServerContext` で server を渡す)・Mermaid (**アプリのページ `/mermaid-frame.html` に sandbox の iframe を作り、SVG の文字だけを受ける**。`mermaidFrame/entry.ts` が iframe の中のコード)・画像の方針 (`imagePolicy`)・サニタイズの表 |
| `speech/` | 読み上げの再生 (`audioPlayer`)・音源の取り決め (`speechSource`・`speechEngine`・`speechError`)・`useSpeech`・文の分け (`speechText`) |
| `styles/` | `tokens.css` (265 行が custom property。162 名。`:root`・`[data-theme='dark']`・`[data-theme='light']`・幅の `@media`)・`base.css` (124 のクラス名: `.ui-*`・`.modal-*`・`.glass`・`.status-pane`・`.ui-select*`・`.ui-oscroll*`・焦点の輪・ユーティリティ)・`shell.css` (固定の全画面の `html`/`body`/`#root`) |
| `components/` | ダイアログ・選択メニュー・スクロールの棒のつまみ・ライトボックス・状態の枠・再生ボタン・ドロワーのボタン・外のサービスが使えない旨の枠・スクリプトを動かすプレビューの iframe (`ScriptedPreviewFrame`) |
| `utils/` | クリップボード (secure context でないときの退避つき)・拡張子の表 (1.5)・IME・パンとズームの計算・乱数 (`randomUUID` の退避)・SVG のサニタイズ・utaformatix の形式 |
| `eslint-rules.js` | 使う側の ESLint も読む 3 つ: `keyboardListenerRule` (window/document の key の listener 禁止)・`historySelector` (履歴は router のもの)・`clipboardRule` (`navigator.clipboard` 禁止)。RAG-System の `eslint.config.js` と ai-chat の `chat-ui/eslint.config.js` が読む |
| `assets/theme-init.js` | 最初の描画の前にテーマを `<html data-theme>` に付ける古典的なスクリプト (52 行)。`THEMES` の表と鍵の**写し** (`src/theme/__tests__/themeInit.test.ts` が原本と揃える)。3 つの製品の Vite の設定が `exports` の行から読んで配る (RAG-System の `themeInitPlugin`・chat-admin と AI-Router 管理画面の `themeInitPlugin`) |

### 1.4 CSS と訳

- 全体の CSS: `styles/index.css` が `markdown/markdown.css` (1,059)・`tokens.css` (597)・`base.css` (2,019) を入れる。`global.css` はそれに `shell.css` を足して `@layer global` に置く (CSS Modules は層の外で勝つ)。`tokens.css` の色は明暗の 2 組、寸法 (`--space-*`・`--text-*`・`--radius-*`・`--weight-*`・`--leading-*`・`--duration-*`・`--z-*`) は 1 組。ファイルビューア向けの名前が入っている: `--viewer-canvas`・`--viewer-bar`・`--viewer-backdrop`・`--z-viewer`・`--z-over-viewer*`。`base.css` には `.file-context-menu-item*`・`.vw-stage--gesture`・`.vw-stage-content` などビューア・ファイル一覧の名前のクラスがある。
- 訳 (`locales/`): ja・en とも 37 キー (`preview` 22・`shortcuts` 5・`common` 5・`externalServices` 4・`jobs` 1)。`common.close`・`common.openMenu`・`common.delete`・`common.cancel`・`common.save`・`jobs.cancelled`・`preview.*` (Markdown の図・拡大・コピー・ズーム・再生・ミュート・楽譜の読み込み・シークの位置)・`shortcuts.*` (一覧のシートと 2 つのキー名)・`externalServices.*` (PlantUML が使えない旨)。ui-kit のソースの `t()` が引くのは 30 キー。残り 7 キー (`common.save`・`jobs.cancelled`・`preview.mute`・`preview.unmute`・`preview.audio.seekPosition`・`preview.abcScore.loading`・`preview.abcScore.loadFailed`) は、ui-kit の中では引かれず、chat-ui が引く。使い方は製品ごとに違う (2 章)。

### 1.5 拡張子の表 (`utils/fileExtensions.ts`・`fileUtils.ts`)

- `FILE_KIND_EXTENSIONS`: **98 の種類 (kind)**・704 の行 (重ならない拡張子 593)。種類の名前に RAG-System のファイルビューアの語が入っている (`vensimModel`・`scratch`・`kicad`・`gds`・`xschem`・`molecule`・`bioSequence`・`nifti`・`touchstone`・`pcap`・`edf`・`office`・`potentiallyRom`・`trackerAudio` ほか)。複合の接尾辞 (`nii.gz`・`tar.gz`) と、名前で決まる種類 `FILE_NAME_KINDS` (`pytorch_model.bin` など)。
- `SERVER_THUMBNAIL_EXTENSIONS`: RAG-System のバックエンド (`core/src/media_types.rs`) の「サーバーが縮小画像を作る」行の写し。ソースの注に「ui-kit は RAG-System の Rust を読まない」とあり、一致は RAG-System 側の `serverThumbnailExtensions.test.ts` が見る。`exifRotatable` の行も同じバックエンドの行の写し。
- `fileUtils.ts`: `isImageFile` などの述語 (表の上の 1 行ずつ)・`formatSize`・`formatMediaTime`・`ROM_SYSTEMS` (17 行: 拡張子 → Libretro のコア名。RAG-System の `emulatorParams.test.ts` がエミュレータの一覧と揃える)・`isRomFile`・`getRomSystem`。
- `utaformatixFormats.ts`: utaformatix が読む 16 の形式とアイコン。RAG-System のビューアのため。
- 使い手: RAG-System は `fileUtils` を 33 ファイル、`fileExtensions` を 6 ファイル (+試験 4)、`utaformatixFormats` を 3 ファイルが読む。chat-ui が読むのは `fileUtils` の `isImageFile`・`isVideoFile`・`formatSize` の 3 つだけ (`chatMessages.ts`・`ChatMessage.tsx`) で、それが `fileExtensions` (370 行) と `utaformatixFormats` (65 行) を連れてくる。

### 1.6 依存パッケージ

`package.json` の `dependencies`: `dompurify`・`framer-motion`・`highlight.js`・`katex`・`lucide-react`・`mermaid`・`plantuml-encoder`・`react-markdown`・`rehype-katex`・`rehype-raw`・`rehype-sanitize`・`remark-cjk-friendly`・`remark-cjk-friendly-gfm-strikethrough`・`remark-directive`・`remark-emoji`・`remark-gfm`・`remark-math`。`peerDependencies`: `i18next`・`react`・`react-dom`・`react-i18next`。

| パッケージ | ui-kit の中で import する所 | 入れたときの大きさ (ui-kit の node_modules の実物) |
| --- | --- | --- |
| `mermaid` | `markdown/mermaidFrame/entry.ts` だけ (別の iframe 用の束。`GrowiMarkdownPreview` は import しない) | 約 85.8 MB |
| `lucide-react` | components・`MediaLightbox`・`ShortcutHelp` など | 約 45.4 MB (束に入るのは使うアイコンだけ) |
| `highlight.js` | `GrowiMarkdownPreview` (`import('highlight.js/lib/common')` の動的 import) | 約 9.4 MB |
| `framer-motion` | `ConfirmDialog` だけ | 約 5.8 MB |
| `katex` | `GrowiMarkdownPreview`・`vendor/katex.css` | 約 4.4 MB |
| `dompurify` | `mermaidSvg.ts` | 約 1.6 MB |
| `plantuml-encoder` | `GrowiMarkdownPreview` | 約 0.35 MB |
| `react-markdown`・`remark-*`・`rehype-*` (13 個) | `GrowiMarkdownPreview`・`remarkPipeline.ts`・`growiRemarkPlugins.ts`・`markdownSanitizeSchema.ts` | それぞれ 30〜90 KB |

### 1.7 試験 (29 ファイル・3,099 行)

`components/__tests__/portalContainer` (240)・`hooks/__tests__/{useModalLayer 331, useOwnedAudioContext 76, useStagePanZoom 79}`・`locales/__tests__/locales` (56)・`markdown/__tests__/{cjkEmphasis, imagePolicy, mathDelimiters, mermaidFrameAnswer, mermaidFrameClient, mermaidResources, mermaidSvg, svgResourcePolicy}` と `markdown/mermaidFrame/__tests__/mermaidFrame` (214)・`shortcuts/__tests__/{dispatch, keys, registry, testRows}`・`speech/__tests__/{pickVoice, speech}`・`theme/__tests__/{theme 247, themeInit 65}`・`utils/__tests__/{fileExtensions 160, ime, previewZoomMath 168, randomId, svgSanitize 119, utaformatixFormats}`・`src/exports.test.ts` (76: `exports` の行とファイルの両方向の一致・`files` で tarball に入ること)。

### 1.8 リポジトリのその他

- `scripts/`: `pack.sh` (tarball と `SHA256SUMS`)・`release.sh` (タグの写しの上の Release。既にあるものを上書きしない)・`check-doc-links.py`・`check-code-doc-refs.py`・`check-shell.sh`。`.github/workflows/ci.yml` (1 つ。typecheck・lint・test・文書の検査)。
- `docs/AI/`: `prs/` に 10 件 (RAG-System から分けたもの 8 件・`ui-kit-repo-2026-11-07.md`・`ui-kit-container-v0.2.0-2026-11-12.md`)・`plan/open/security-leftovers-fixes-2026-10-30.md` (RAG-System から写した、開いたままの方針)。
- 履歴: ui-kit のソースは、RAG-System の `383d36fe` (2026-11-01, F6b) が `apps/frontend-web/src/{components/common, components/Markdown, hooks, shortcuts, theme, lib/speech, utils, mermaidFrame, vendor, markdown.css}` から `apps/ui-kit/src/` へ動かしたのが始まり (`apps/ui-kit/src/` へ改名で動いたのは 87 件で、うち 77 件は内容が同じ。新しく足したファイルが 9 件。ほかに 17 件の試験が `frontend-web/src/__tests__/{style,markdown}/` へ動き、RAG-System に残った)。その後 AI-Router の `apps/ui-kit` を経て、2026-11-07 に独立のリポジトリ (`1f0dcf1`) になり、0.2.0 → 0.3.0 で `container` が足された。RAG-System の作業ツリーに空の `apps/ui-kit/` (`src/` の空のディレクトリと `assets/`・`node_modules/`) が残っている (追跡外・`package.json` なし)。

## 2. 製品ごとの使い方

### 2.1 chat-ui (`~/Desktop/ai-chat/apps/chat-ui`)

chat-ui は `src` 186 ファイル・24,031 行 (非試験の TS 12,368 行・試験 6,815 行・CSS Modules と skin 3,908 行・訳 `ja.json`/`en.json` 各 422 行)。

**直接の import (非試験): 38 ファイル・58 文。**

| chat-ui のファイル | 読む ui-kit の行 |
| --- | --- |
| `AIChat.tsx` | `hooks/useEventCallback`・`hooks/useIsCompact`・`utils/clipboard` |
| `aiChatElement.tsx` | `shortcuts` (`ShortcutProvider`)・`theme/ThemeContext`・`theme/theme` (`DEFAULT_THEME`・`isResolvedTheme`) |
| `aiChatElement.css` | `styles/index.css` (`@import ... layer(global)`) |
| `elementLocales.ts`・`locales/index.ts` の注 | `locales` (`resources`) |
| `CameraCaptureDialog.tsx`・`ChatInstructionsDialog.tsx` | `hooks/useModalLayer` |
| `CapabilityGuide.tsx`・`ChatThreadView.tsx` | `components/OverlayScrollbar` (`ChatThreadView` は `useEventCallback` も) |
| `CardBlocks.tsx` | `markdown/GrowiMarkdownPreview` (`zoomableMedia` を付けない) |
| `ChatComposer.tsx`・`QuestionCard.tsx` | `utils/ime` |
| `ChatHeader.tsx` | `components/DrawerMenuButton` |
| `ChatMessage.tsx` | `markdown/GrowiMarkdownPreview`・`utils/fileUtils` (`formatSize`) |
| `ChatModelMenu.tsx` | `shortcuts` (`ShortcutModalScope`) |
| `ChatScoreDialog.tsx` | `components/StatusPane`・`hooks/useModalLayer` |
| `ChatSessionList.tsx` | `components/ConfirmDialog`・`hooks/useIsMobile`・`hooks/useModalLayer` |
| `MessageAttachments.tsx` | `components/ZoomableImage` |
| `MiniAudioPlayer.tsx` | `components/PlaybackToggleButton`・`hooks/useOwnedAudioContext` |
| `SimulationCard.tsx` | `components/ScriptedPreviewFrame`・`hooks/useModalLayer` |
| `ToolTraceView.tsx` | `components/ZoomableImage`・`markdown/GrowiMarkdownPreview` |
| `VoiceCallView.tsx` | `components/SelectMenu`・`speech/speechText` (`speakable`) |
| `chatAttachments.ts`・`useChatThread.ts`・`useLiveShare.ts` | `utils/randomId` (`randomUUID`) |
| `chatMessages.ts` | `utils/fileUtils` (`isImageFile`・`isVideoFile`) |
| `chatTransport.ts`・`unsupportedTransport.ts` | `speech/speechSource` (型)・`speech/audioPlayer` (`AudioPlayer`・`browserOpen`) |
| `useVoiceConversation.ts` | `speech/useSpeech` (`pickVoice`・`useSpeech`)・`speech/speechText` (`speechSegments`)・`hooks/useEventCallback` |
| `useStickToBottom.ts` | `components/readerScroll` (`READER_SCROLL_EVENT`)・`hooks/useEventCallback` |
| `useEventCallback` だけ | `useChatAgentSettings`・`useChatComposer`・`useChatFilePreview`・`useChatJobs`・`useFrameBatchedState`・`useOperationApprovals`・`useTimedNotice`・`useVoiceInput` (14 ファイルがこの行を読む) |
| `eslint.config.js` | `eslint-rules` |
| 試験・道具 | `__tests__/chatThemeContract.test.ts` (`package.json` の位置から `src/styles/tokens.css` を読む)・`__tests__/packageBoundary.test.ts`・`sourceGraph.ts` (ui-kit を「入れたパッケージ」としてその `exports` で辿る)・`chatWorkspaceBoundary.test.ts`・`locales/__tests__/locales.test.ts` (`resources`)・`chatContainerGuard.test.ts`・`chatContainer.test.tsx`・`examples/check.mjs`・`examples/themeProbe.mjs` (ui-kit の色が残らないことを測る) |

**推移の閉包 (部品が別の部品を import する連鎖)。** 上の直接の import から、`import` を辿って届く ui-kit のファイルは、

- 59 ファイル・6,369 行 (TS 4,123・TSX 2,078・CSS Modules 46・JSON 122)。barrel の `shortcuts/index.ts`・`theme/index.ts` は、必要な分 (`context`・`ShortcutModalScope`・`ShortcutProvider`・`ThemeContext`・`theme`) で置き換えて数えた (barrel を丸ごと辿ると、`ShortcutHelp`・`KeyChip`・`ThemeProvider` の 243 + 51 行が加わり 66 ファイル・6,717 行)。
- 主な連鎖: `GrowiMarkdownPreview` → `MediaLightbox`・`ZoomableImage`・`ServiceUnavailableNotice`・`imagePolicy` (→ `svgSanitize`)・`mermaidFrameClient` (→ `mermaidFrame/protocol`)・`mermaidSvg`・`plantUmlServer`・`remarkPipeline` (→ `growiRemarkPlugins`)・`mathDelimiters`・`markdownClasses`・`markdownSanitizeSchema`・`utils/clipboard`・`theme` (`useTheme`)。`MediaLightbox` → `useStagePanZoom` (→ `previewZoomMath`)・`useModalLayer`・`usePortalTarget`。`ConfirmDialog` → `useModalLayer`・`usePortalTarget`・CSS Module。`OverlayScrollbar` → `usePortalTarget`・`readerScroll`。`SelectMenu`・`useModalLayer` → `shortcuts`。`useIsCompact`・`useIsMobile` → `theme/breakpoints`。`utils/fileUtils` → `fileExtensions`・`utaformatixFormats`。`speech/useSpeech` → `audioPlayer`・`speechSource`・`speechText`・`speechEngine`。
- ファイルの内訳 (行): components 1,153 (`MediaLightbox`・`ServiceUnavailableNotice`・`ZoomableImage`・`StatusPane` ほか 11) / hooks 752 / markdown 1,736 (`GrowiMarkdownPreview` 811) / shortcuts の必要な分 / speech 353 / theme 3 ファイル 約 320 / utils 1,214 のうち `previewZoomMath`・`svgSanitize`・`fileUtils`・`fileExtensions`・`utaformatixFormats`・`clipboard`・`ime`・`randomId` / locales 138 / `vendor/katex.css`。
- **閉包の外 (chat-ui が要らない ui-kit の部分)**: `markdown/mermaidFrame/{entry,frame,render}` (131 行・`mermaid` 依存。chat-ui の束にも tarball にも iframe のページは無い)・`styles/global.css`・`styles/shell.css`・`theme/ThemeProvider`・`theme/index`・`shortcuts/ShortcutHelp`・`shortcuts/KeyChip` (CSS Module を含め 243 行)・`assets/theme-init.js`・`eslint-rules.js` (ESLint が使う)。
- **ファイルの中で使わない部分**: `fileUtils.ts` (303 行) は 3 つの関数だけが使われ、`fileExtensions.ts` の 98 種類・`ROM_SYSTEMS`・`utaformatixFormats.ts` は連れてこられる。`useStagePanZoom` は `MediaLightbox` のため。
- 外のパッケージ (閉包が import する): `react`・`react-dom`・`react-i18next`・`framer-motion` (`ConfirmDialog`)・`lucide-react`・`dompurify` (`mermaidSvg`)・`highlight.js` (動的)・`katex`・`plantuml-encoder`・`react-markdown`・`rehype-katex`・`rehype-raw`・`rehype-sanitize`・`remark-cjk-friendly`・`remark-cjk-friendly-gfm-strikethrough`・`remark-directive`・`remark-emoji`・`remark-gfm`・`remark-math`。`mermaid` は入らない。chat-ui の `package.json` の `dependencies` は `@sskrc/chat-types`・`@sskrc/ui-kit`・`abcjs`・`framer-motion`・`lucide-react` だけで、ui-kit の推移の依存 (react-markdown 系・katex・highlight.js・dompurify・plantuml-encoder) は **chat-ui の `package.json` には出てこない** (ui-kit の `dependencies` として入る)。
- **CSS**: chat-ui の `aiChatElement.css` が `styles/index.css` (= `markdown.css` 1,059 + `tokens.css` 597 + `base.css` 2,019) を丸ごと取り込む。chat-ui の TS・CSS が名指す `base.css` のクラスは 30 (`.glass`・`.glass-input`・`.modal-backdrop`・`.modal-sheet`・`.ui-icon-button*`・`.ui-primary-action`・`.ui-secondary-action`・`.ui-quiet-action`・`.ui-plain-button`・`.ui-field-label`・`.ui-field-hint`・`.ui-drawer-button`・`.ui-oscroll`・`.ui-zoom-trigger*`・`.ui-text-ellipsis`・`.animate-fade`・`.animate-spin`・`.slider`・`.switch`・`.round`・`.flex`・`.is-active`・`.is-open`・`.gradient-text`・`.file-context-menu-item`・`.markdown-content` ほか)。閉包の部品が名指すクラスは 65。合わせて 77 (`base.css` の 124 のうち)。これらの規則に触る行は、概算で `base.css` の約 1,360 行。chat-ui の TS・CSS が読む `tokens.css` の名前は 86、閉包の部品が読むのは 61 (寸法の `--space-*`・`--text-*`・`--radius-*`・`--weight-*`・`--leading-*`・`--duration-*`・`--ease-standard`・`--z-drawer`・`--z-drawer-backdrop`・`--z-overlay`・`--font-mono`・`--shadow-sm|lg|card`・`--app-viewport-height` と、色)。
- **訳**: chat-ui の閉包と chat-ui 自身のソースは ui-kit の 37 キーのうち 36 を引く (`shortcuts.subtitle` は `ShortcutHelp` だけ)。うち 7 キーは chat-ui 自身が引く。
- **試験**: 閉包の 59 ファイルを覆う ui-kit の試験は 26 ファイル・約 2,744 行 (`mermaidFrame.test`・`themeInit.test`・`exports.test` 以外の全部)。

**ui-kit に合わせて作ったもの (chat-ui の中)。**

- **橋 `.chat-scope`** (`chatTheme.skin.css` 218 行): 前半は 48 の `--chat-*` の既定 (`:root` と `[data-theme]` に、ui-kit の同じ役目の変数への参照 `--chat-text-primary: var(--text-primary)` ほか)、後半 (105〜218 行) が `.chat-scope` で、ui-kit の色の名前を全部 (影を除く 88) `--chat-*` で置き直す (48 は同じ名前、残りは近い役目か `color-mix`)。`.chat-scope ::placeholder` もここ。
- `chatColors.ts` の `CHAT_COLORS` (48 名)・`docs/chat-ui-theming.md` (変数の表と、「ui-kit の変数 (方針)」「ui-kit から読む寸法」)。
- `chatLayer.ts`: `ChatLayerContext`・`SCOPE_CLASS = 'chat-scope chat-layer'`・`useChatContainer()`・`ChatPortal`。`<ai-chat>` は `<body>` に自分の層 (`data-ai-chat-layer`) と、その中の `.chat-scope.chat-layer` を持つ。`ChatPortal`・`chatLayer`・`useChatContainer` を名指すファイルは 17 (うち試験 3)。
- ui-kit の `container` / `lightboxContainer` を渡す所は 9 か所・6 ファイル: `ChatSessionList` (`ConfirmDialog`)・`ChatThreadView`・`CapabilityGuide` (`OverlayScrollbar`)・`MessageAttachments`・`ToolTraceView` ×2 (`ZoomableImage`)・`ChatMessage`・`ToolTraceView` ×2 (`GrowiMarkdownPreview`)。
- `aiChatElement.tsx` が自分の i18next と `ThemeContext` の値と `ShortcutProvider` を組み、`elementLocales.ts` が ui-kit の訳と chat-ui の訳を `merged(kit, chat)` する。
- 試験・道具の番人: `chatThemeContract.test.ts` (416 行。表・`CHAT_COLORS`・既定・CSS の 4 つを揃え、橋が ui-kit の `tokens.css` の色を全部置き直していることを見る)・`chatContainerGuard.test.ts` (84 行。5 つの部品の使い所の全部に `container` が渡ること)・`chatContainer.test.tsx` (138)・`packageBoundary.test.ts` (241)・`sourceGraph.ts` (158。`sourceGraphCopy.test.ts` が RAG-System の `sourceImports.ts` の写しと揃える)・`chatWorkspaceBoundary.test.ts` (153。`REPOSITORY_PACKAGES = ['@sskrc/ui-kit']`・`vendor/ui-kit/sskrc-ui-kit-<版>.tgz` を名指す)・`examples/check.mjs` (466 行) と `themeProbe.mjs` (3 つの配色で ui-kit の色が残らないことを実画面で測る)。
- **束 `@sskrc/chat-ui/bundle`**: `dist/ai-chat.bundle.js` (3,342,145 バイト) と `dist/ai-chat.bundle.css` (1,571,463 バイト、うち約 1.44 MB が KaTeX の字体の `data:` URL)。React・ui-kit のソース・chat-ui・型・要素の登録が 1 つの ES モジュールに入る。ui-kit のソースは tarball から `node_modules` の下で読むため、`vite.bundle.config.ts` は `esbuild: { jsx: 'automatic' }` を指定している (`OverlayScrollbar` が `React` を import しない。`chat-product-split-ui-kit-container-2026-11-12.md`)。手元の `dist/` は 2026-11-12 のビルド。
- chat-ui の Release の `sskrc-chat-ui-0.1.0.tgz` (2,094,035 バイト) は、`package.json` で `"@sskrc/ui-kit": "0.3.0"` を依存に書く。取る側は ui-kit の tarball も別に持つ (RAG-System の `pnpm.overrides`)。

### 2.2 chat-admin (`~/Desktop/ai-chat/apps/chat-admin`)

`src` 3,834 行 (非試験の TS 2,068・CSS Modules 704・訳 690)。ui-kit は 4 ファイル・5 文。

| ファイル | 読む行 |
| --- | --- |
| `src/App.tsx` | `shortcuts` (`ShortcutProvider`)・`theme` (`ThemeProvider`・`useTheme`) |
| `src/components/Dialog.tsx` | `hooks/useModalLayer` |
| `src/i18n.ts` | `locales` (`resources`。`uiKit.ja` と自分の訳を展開して 1 つにする) |
| `src/main.tsx` | `styles/global.css` |
| `vite.config.ts`・`src/shared.test.ts` | `assets/theme-init.js` (`themeInitPlugin` が `/ui/theme-init.js` として配る。`script-src 'self'` のため外のファイル) |

- 閉包 (`ShortcutProvider`・`ThemeProvider`・`ThemeContext`・`theme`・`useModalLayer`・`locales`): **15 ファイル・1,421 行**・外のパッケージは `react` だけ (SelectMenu を読まない)。
- 引く訳のキーは `common.close` の 1 つ。
- 名指す CSS のクラス 18 (`.glass`・`.glass-input`・`.modal-backdrop`・`.modal-sheet`・`.ui-icon-button*`・`.ui-primary-action`・`.ui-secondary-action`・`.ui-danger-solid`・`.ui-field-label`・`.ui-field-hint`・`.ui-loading-note`・`.ui-tab-btn`・`.ui-text-ellipsis`・`.switch`・`.round`・`.flex`・`.is-active`)。読む `tokens.css` の名前は 42 (寸法と色)。`global.css` は `markdown.css` (1,059 行) も `base.css` (2,019 行) も `tokens.css` (597 行) も丸ごと入れるが、管理画面は Markdown を描かない。
- `vite.config.ts` に `esbuild: { jsx: 'automatic' }` と `resolve.dedupe` (`react`・`react-dom`・`react-i18next`・`i18next`・`lucide-react`)。
- 保存の鍵: テーマは `rag-theme` (`THEME_STORAGE_KEY`)、言語は `ai-chat-admin-language`。

### 2.3 AI-Router の管理画面 (`~/Desktop/ai-router/apps/ai-router-admin`)

`src` 5,340 行 (CSS Modules 1,099 行)。ui-kit は 14 ファイル・22 文。版は 0.2.0。

| ファイル | 読む行 |
| --- | --- |
| `src/App.tsx` | `shortcuts` (`ShortcutProvider`)・`theme` (`ThemeProvider`・`useTheme`) |
| `src/components/Dialog.tsx` | `hooks/useModalLayer` |
| `src/i18n.ts` | `locales` |
| `src/main.tsx` | `styles/global.css` |
| `screens/bundles/BundlesScreen.tsx`・`screens/endpoints/EndpointsScreen.tsx`・`endpoints/editor/{BackendRowCard, ConnectionFields, GroupPicker, LlmFields, OperationFields, rowEditor}.tsx/ts`・`screens/tokens/PolicyFields.tsx` | `components/SelectMenu` (9 ファイル・15 文: 値の型 `SelectMenuOption` も) |
| `BundlesScreen.tsx`・`endpoints/editor/endpointRows.ts` | `utils/randomId` (`randomUUID`) |
| `vite.config.ts`・`src/shared.test.ts` | `assets/theme-init.js` |

- 閉包 (上に `SelectMenu`・`randomId` を足す): **17 ファイル・1,708 行**・外のパッケージは `react`・`lucide-react`。
- 名指す CSS のクラス 20 (chat-admin の 18 に `.ui-outline-action`・`.ui-plain-button`)。読む `tokens.css` の名前は 54。訳のキーは `common.close` の 1 つ。
- AI-Router の `chat/` (凍結) は同じ形で ui-kit 0.2.0 を読む (71 参照・44 ファイル。`chat/package.json` の `pnpm.overrides` は `file:../vendor/ui-kit/sskrc-ui-kit-0.2.0.tgz`)。

### 2.4 RAG-System (`apps/frontend-web`)

**ui-kit のほぼ全部を使う。** 非試験の TS/TSX/CSS 754 ファイルのうち、`@sskrc/ui-kit` を import するのは **207 ファイル・300 文** (うち試験 20 ファイル)。`exports` の 53 行のうち使わないのは 6 行 (1.2 の注)。

- 文の多い行: `components/StatusPane` 63 ファイル・`hooks/useEventCallback` 38・`utils/fileUtils` 37 (試験を含む)・`hooks/useModalLayer` 21・`shortcuts` 21・`theme/breakpoints` 11・`utils/fileExtensions` 10・`utils/clipboard` 9・`hooks/useIsMobile` 7・`components/OverlayScrollbar` 7・`components/SelectMenu` 5・`ConfirmDialog`・`DrawerMenuButton` 5・`utils/ime` 5。`src/components/` の下では `FileExplorer/Viewers/Specialized` 40・`Viewers/Code` 21・`FileExplorer/utils` 16・`Photos` 12・`FileExplorer/Preview` 12 などが多い。
- CSS・変数: `src/index.css` が `styles/index.css` と `styles/shell.css` を `@import`。**ui-kit の変数 (`tokens.css` の名前) を `var()` で読むのは 217 ファイル** (非試験) で、162 のうち **147 の名前**。ui-kit のクラス名 (`.ui-*`・`.glass*`・`.modal-*`・`.status-pane*`・`.animate-*`・`.slider`・`.switch`・`.round`・`.file-context-menu-item*` ほか) は、概算で 80 を超える名前を使う (`.ui-text-ellipsis` 54・`.animate-spin` 43・`.glass` 40・`.status-pane` 40・`.ui-secondary-action` 33・`.ui-primary-action` 28・`.ui-icon-button` 23 ファイルなど)。
- RAG-System は `--chat-*` を 1 つも書かない (ui-kit の `tokens.css` の変数がそのまま `--chat-*` の既定になる)。`App.tsx` が `ThemeProvider` と `ShortcutProvider` (+`ShortcutHelp`) を置き、`src/shortcuts/appShortcuts.ts` が `registerShortcuts` で自分の表を足す。チャットは `components/RagSystemChat/RagSystemChat.tsx` が `AIChat` を React の部品として置く (`<ai-chat>` ではない)。
- `src/i18n.ts` が ui-kit の訳 (`uiKitResources`) を自分の i18next に `addResourceBundle` する。
- 設定: `package.json` に `"@sskrc/ui-kit": "0.3.0"`・直下の `package.json` の `pnpm.overrides` に `file:vendor/ui-kit/sskrc-ui-kit-0.3.0.tgz` (chat-ui の依存の ui-kit も同じ tarball になる)。`eslint.config.js` が `@sskrc/ui-kit/eslint-rules` から 3 規則を読む。`vite.config.ts` の ui-kit に触る所は 5 つ (3 章・5 章)。
- 試験・番人で ui-kit を読むもの (計 29 ファイル): **`src/__tests__/sourceRoots.ts` を使う 24 ファイル** (`kitDir` = `packageRoot('@sskrc/ui-kit', 'assets/theme-init.js')` の `src`。`sourceRoots = [kitDir, chatDir, appDir]`、`relOf` が `ui-kit/…` の名で出す。`pageCss()` は `tokens.css`・`base.css`・自分の `index.css` を順に連ねる): `unusedExports`・`typePackages`・`devPrebundle` (`owned = { '@sskrc/chat-ui': 'assets/simulation-frame.html', '@sskrc/ui-kit': 'assets/theme-init.js' }`)・`simulationFrame`・`chatMount`・`clickables`・`controlNames`・`modalDialogs`・`jsxTextComments`・`cssModuleClasses` (`[kitDir, '.']`)・`markdown/{markdownClasses, markdownSanitizeSchema}`・`style/{breakpoints, contrast, cssLayers, cssModules, dimensionScale, focusVisible, hoverFeedback, important, motionAndElevation, styleConventions, tokens, viewerColors}` (`important` は `ui-kit/styles/…` の `!important` を数える)。ほかに ui-kit を直に import か resolve する試験 5: `locales/__tests__/translationKeys` (ui-kit・chat-ui・自分の 3 つの訳の木で `t()` のキーを見る)・`markdown/{mermaidFramePage, mermaidRenderIsolation}`・`shortcutTable` (`@sskrc/ui-kit/shortcuts`)・`style/themeBootstrap` (`theme-init.js`)。`clickables`・`viewerColors` は `ui-kit/markdown/GrowiMarkdownPreview.tsx` を例外の名簿に載せる。`utils/__tests__/{emulatorParams, serverThumbnailExtensions, editorLanguages, webPublishable}`・`fileIconRules.test`・`archiveRoute.test` などは `utils/fileUtils`・`fileExtensions` を import する。RAG-System の `README.md` の `__tests__/` の行にも「入れたパッケージ `@sskrc/ui-kit`・`@sskrc/chat-ui` の `src/` を歩いて決まりを確かめる番人」とある。
- **RAG-System に ui-kit の元のソースは無い**: `src/theme/`・`src/shortcuts/` (`appShortcuts.ts` だけ)・`src/mermaidFrame/` は空のディレクトリか `__tests__/` だけ。`src/locales/{en,ja}` は RAG-System 自身の訳。

### 2.5 ほかのもの

- `ai-chat/apps/example-minimal-chat`・`chat-sdk-ts`・`chat-sdk-py`・`chat-types`・`backend-rs` は ui-kit を import しない (`backend-rs/harness/src/guards.rs` の注に名前が出るだけ)。`chat-ui/examples/plain-html` は `@sskrc/chat-ui` の束・CSS を使い、ui-kit を直には読まない。
- ui-kit のソースの `eslint.config.js` は `fetch`・`axios` を止める (ui-kit は要求を出さない)。

## 3. ui-kit にあるアプリ固有の知識

| 所 | 内容 |
| --- | --- |
| `utils/fileExtensions.ts` | 98 種類・704 行の拡張子の表。種類は RAG-System のファイルビューアの語。`SERVER_THUMBNAIL_EXTENSIONS`・`exifRotatableImage` は RAG-System のバックエンドの表 (`core/src/media_types.rs`) の写し (一致の試験は RAG-System の `serverThumbnailExtensions.test.ts`)。viewer-registry の競合を検出する前提の表 (`architecture-review-viewer-extensions-2026-10-18.md`) |
| `utils/fileUtils.ts` | `isXxxFile` の述語 40 余り・`ROM_SYSTEMS` (RAG-System のエミュレータのコア名。`emulatorParams.test.ts` が RAG-System 側にある)・`isUtaformatixSupported`・`isGeoMapFile`・`isWebmAudioOnly` |
| `utils/utaformatixFormats.ts` | utaformatix のビューア用の形式とアイコン |
| `utils/previewZoomMath.ts`・`hooks/useStagePanZoom.ts` | ファイルプレビュー (PSD/XCF の層つき画像など) と、チャットの図の拡大 |
| `theme/theme.ts`・`assets/theme-init.js` | `THEME_STORAGE_KEY = 'rag-theme'` (RAG-System の名前)。chat-admin と AI-Router の管理画面もこの鍵で保存する |
| `styles/tokens.css`・`base.css` | ビューア用の変数 (`--viewer-canvas`・`--viewer-bar`・`--viewer-backdrop`・`--z-viewer`・`--z-over-viewer*`)・`.file-context-menu-item*`・`.vw-stage*`・`.status-pane*` (ビューアの状態の枠) |
| `markdown/mermaidFrameClient.ts`・`mermaidFrame/protocol.ts` | アプリのページの名前 `/mermaid-frame.html` (`MERMAID_FRAME_PATH`) を決め打ちで持つ |
| `components/ScriptedPreviewFrame.tsx` | 注に「`/simulation-frame.html` は chat のシミュレーション用の閉じたもの」(RAG-System の `preview-frame.html` と chat-ui の `simulation-frame.html` の 2 つに使う) |
| `hooks/usePortalTarget.ts` | `<body>` の chat の層の属性 `data-ai-chat-layer` を名指す (ai-chat の知識) |
| `locales/{ja,en}.json` | `preview.*` (ファイルプレビューの語)・`jobs.cancelled` (RAG-System のジョブ)・`externalServices.services.plantuml` |
| ソースの注 | `speech/speechEngine.ts`・`speechSource.ts` (「RAG-System の `ragSpeech`」)・`shortcuts/registry.ts` (「RAG-System の `appShortcuts.ts`」)・`markdown/plantUmlServer.ts` (「RAG-System の管理者が決める」)・`styles/global.css`・`utils/fileExtensions.ts` が RAG-System・chat を名指す。ほか `markdown/*`・`components/MediaLightbox.tsx`・`ServiceUnavailableNotice.tsx` に chat の語 |
| 名前・API | サーバーの API・URL・アプリの名前を持つコードは無い (`fetch` は禁止)。読み上げの音源・PlantUML の server は prop か context で受ける |

## 4. 配るときの仕組み

| 項目 | ai-chat | AI-Router | RAG-System |
| --- | --- | --- | --- |
| 資産の表 | `ui-kit-assets.manifest.json` (`sskrc/ui-kit` v0.2.0 / 0.3.0) | 同名 (v0.1.0 / 0.2.0) | 同名 (v0.2.0 / 0.3.0) |
| 置く所 | `vendor/ui-kit/` (`.gitignore`) | 同じ | 同じ (`.gitignore` 56 行が 3 つの表の名を書く) |
| `pnpm.overrides` | 直下: `file:vendor/ui-kit/sskrc-ui-kit-0.3.0.tgz` | 直下と `chat/package.json` (`file:../vendor/…`): 0.2.0 | 直下: 0.3.0 |
| 依存の版 | chat-ui と chat-admin の `"@sskrc/ui-kit": "0.3.0"` | ai-router-admin の `"0.2.0"` | frontend-web の `"0.3.0"` |
| `scripts/vendor-packages.py` | `write`・`check` (表の `files` から `sskrc-<名>-<版>.tgz` を拾い、`package.json` を揃える。tarball の中の `package.json` が名指す他のパッケージの版も見る) | 同じ | 同じ。表は 5 パッケージ (`ai-router-types`・`chat-sdk`・`chat-types`・`chat-ui`・`ui-kit`)。`scripts/tests/test_vendor_packages.py` が ui-kit の名前を使う行を 20 余り持つ |
| `scripts/assets-dist.py` | `ensure`・`pin`・`unpack` (3 つとも同じ道具の写し。docstring が ui-kit を名指す) | 同じ | 同じ。`scripts/tests/test_assets_dist.py` が `ui-kit-assets.manifest.json` の形を固定 |
| CI の秘密 `UI_KIT_ASSETS_TOKEN` | `ci.yml` の 3 つの job (76〜80・133・230 行) | `ci.yml` の 2 か所 (84〜88・146〜149 行。ほかに `chat/` の workspace の step がある) | `ci.yml` 125〜129 行 (frontend の job) |
| インストーラ | `setup/host/50-payload.sh` の `ASSET_MANIFESTS` (ai-router と ui-kit)・`setup/container/20-tree-and-data.sh` 81 行・`40-builds.sh` 67〜116 行 (chat-admin の組みに `vendor/ui-kit` を送る) | `setup/host/50-payload.sh` の `UI_KIT_MANIFEST`・`setup/container/20-tree-and-data.sh` 106 行・`60-builds.sh` 56〜101 行 (管理画面の組み) | `setup/lib/assets.sh` は `*.manifest.json` を全部拾う (ui-kit を名指さない) |
| 文書 | `README.md`・`CLAUDE.md` (配布の節)・`docs/setup.md`・`docs/chat-ui-theming.md` | `README.md`・`CLAUDE.md` | `apps/frontend-web/README.md` (`components/`・`hooks/`・`__tests__/` の行と共通の部品の段落)・`.github/workflows/ci.yml` の冒頭の注 |
| chat-ui の tarball | `scripts/pack-packages.sh` の注が「ui-kit は自分のリポジトリが出す」と書く | (`chat/` が同じ道具を持つ) | - |

ui-kit の側: `scripts/pack.sh` が `dist-packages/sskrc-ui-kit-<版>.tgz` と `SHA256SUMS` を作り、`scripts/release.sh` がタグの上の Release に載せる。取る側が 3 つの manifest の行 (`path`・`asset`) を新しい名前にし、`assets-dist.py pin` で大きさと sha256 を書き、`vendor-packages.py write` と `pnpm install` でロックの sha512 を更新する (README の「使う側に届ける」)。

## 5. 解体したときに影響を受けるもの (どこに何が書いてあるか)

- **ビルドの設定 (Vite)**
  - RAG-System `vite.config.ts`: `mermaidFramePlugin` (273〜 行。ui-kit のルートを `assets/theme-init.js` の位置から割り出し、`src/markdown/mermaidFrame/entry.ts` を入れ子のビルドで 1 つの IIFE にして `/libs/mermaid-frame/mermaid-frame.js` で配る。mermaid の `package.json` も ui-kit の隣から探す)・`themeInitPlugin` (433〜 行)・`optimizeDeps.exclude` の `'@sskrc/ui-kit'` と `'@sskrc/chat-ui'` (**FX3**: 外のパッケージとして prebundle すると、サブパスごとに別のコピーができ、chat-ui の `chatHost` が 2 つになって `useChatHost must be used within a ChatHostContext.Provider` になる。`ai-chat-s4-fixes-2026-11-14.md`)・`optimizeDeps.include` の `@sskrc/ui-kit > <package>` 12 行 (react-markdown 系・highlight.js・plantuml-encoder。ui-kit のソースが読む CommonJS が dev で壊れた直し。`a > b` の形)。
  - chat-ui `vite.config.ts` と `vite.bundle.config.ts`: `esbuild.jsx: 'automatic'` (ui-kit のソースが tarball の中から読まれるため)。
  - chat-admin・AI-Router 管理画面 `vite.config.ts`: `themeInitPlugin`・`esbuild.jsx: 'automatic'`・`resolve.dedupe`。
  - 各製品の `tsconfig` は ui-kit のソースを型検査の対象にしない (`node_modules` の下)。
- **CSP**: 本番は `script-src 'self'` (RAG-System の `deploy/content-security-policies.env`・chat-admin のサーバーの方針)。`theme-init.js` が外のファイルなのはこのため。Mermaid の iframe のページ `public/mermaid-frame.html` は自分の CSP (`default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; img-src data: blob:`) を持つ。`ScriptedPreviewFrame` の先は RAG-System の `/preview-frame.html`・chat-ui の `assets/simulation-frame.html` (chat-ui の `simulationPage` で、アプリが配る)。chat-ui の束・`examples/plain-html` には `/mermaid-frame.html` のページが無い。
- **Markdown の iframe**: ui-kit の `mermaidFrameClient` が `/mermaid-frame.html` の iframe を作り、`protocol.ts` の取り決めで SVG の文字だけを受ける。ページと中の束 (`mermaid` を丸ごと入れた IIFE) は使う側が用意する。RAG-System は `public/mermaid-frame.html` と vite プラグイン。
- **テーマの初期化**: 3 つの製品の `index.html` が `theme-init.js` (RAG-System は `/theme-init.js`、管理画面 2 つは `/ui/theme-init.js`) を `<head>` に置く。ui-kit の `THEMES` の表との一致は `themeInit.test.ts` (ui-kit) と RAG-System の `style/themeBootstrap.test.ts` が見る。
- **共通の訳 (ja・en) の置き場**: ui-kit の `locales/` (37 キー)。RAG-System は `i18n.ts` で `addResourceBundle`、chat-admin と AI-Router 管理画面は `i18n.ts` で `uiKit.ja`・`uiKit.en` を展開、`<ai-chat>` は `elementLocales.ts` の `merged(kit, chat)`、React で置く側は chat-ui の `locales/index.ts` の注のとおり ui-kit の訳のあとに足す。chat-ui の `locales/__tests__/locales.test.ts` と RAG-System の `translationKeys.test.ts` が引くキーを見る。
- **ESLint**: RAG-System と chat-ui の `eslint.config.js` が `@sskrc/ui-kit/eslint-rules` を読む (キーボード・履歴・クリップボード)。chat-ui のソースは `window` に key の listener を付けられない・`navigator.clipboard` を直に呼べない。
- **ドキュメントの参照**: ui-kit の訳・ソースの注は `chat-features-2026-10-22.md`・`ai-router-2026-11-01.md` などの文書名を名指す (ファイル名のみ)。ai-chat の `docs/chat-ui-theming.md`・prs 9 件・AI-Router の prs 7 件・plan 3 件が ui-kit を名指す。

## 6. 解体の難所の事実

1. **chat-ui の React での組み込みは、ui-kit の 1 つのモジュールの実体を前提にしている。** RAG-System の `App.tsx` が置く `ShortcutProvider` (ui-kit) と `ThemeProvider` (ui-kit) に、chat-ui の `useModalLayer` (`useShortcutScope`) と `GrowiMarkdownPreview` (`useTheme`) が、同じ npm パッケージの同じモジュールとして届く (`ShortcutRegistryContext`・`ThemeContext` を同じ実体で読む)。`useModalLayer` の `inertCounts`・`layerRoots`・`layerDialogs` はモジュールの状態で、アプリのダイアログと chat のダイアログが 1 つの層の数え方を共有する。Provider が無いと、`useShortcutScope` は登録されず Escape は何も閉じない (`<ai-chat>` は自分で `ShortcutProvider` を包む)。chat-ui が自分のコピーを持つと、RAG-System の `ShortcutProvider`・`ThemeProvider` は chat-ui のコピーとは別の実体で、届かない。
2. **RAG-System は `--chat-*` を書かない。** chat-ui の既定 (`--chat-text-primary: var(--text-primary)` ほか 48) が ui-kit の変数を指し、RAG-System がその変数を持つので、RAG-System のテーマにチャットが従っている。`docs/chat-ui-theming.md` の「既定」の節が、この組を「`<ai-chat>` は ui-kit の CSS を一緒に持ってくるので、1 つも書かないページでも」と書く。
3. **chat-ui の見た目の大半は ui-kit のクラス名と変数で書かれている。** chat-ui の CSS Modules は ui-kit の寸法 (`--space-*`・`--text-*`・`--radius-*`・`--weight-*`・`--leading-*`・`--duration-*`・`--z-*`・`--font-mono`・`--shadow-*`) を直に読み、共有のクラス 30 を TSX で名指す。色は橋 (`.chat-scope`) が ui-kit の色の名前 88 を `--chat-*` で置き直す。ui-kit の CSS が無い状態の chat-ui を実画面で見た記録は無い (G6 の記録は、ui-kit の色が残らないことを 3 つの配色で測ったもの。`chat-product-split-g6-2026-11-09.md`)。
4. **束 (`ai-chat.bundle.js`・`.css`) に ui-kit のソースが入っている。** ui-kit の CSS は `aiChatElement.css` の `@import` で `ai-chat.bundle.css` に入り、`chat-ui.css` (`dist/`、111,947 バイト) にも入る。束と tarball は Release の資産で、ai-chat `v0.1.0` の `sskrc-chat-ui-0.1.0.tgz` は `"@sskrc/ui-kit": "0.3.0"` を依存に持つ。RAG-System の `ai-chat-assets.manifest.json` はこの tarball (sha256 `fd58a5c2…`) を固定している。
5. **ui-kit の `exports` を名指す import は、RAG-System に 300 文・207 ファイル。** そのほかに、ui-kit の変数を `var()` で読む CSS が 217 ファイル。ui-kit を読む番人 (RAG-System は 2.4 の 29 ファイル、ai-chat は chat-ui の 7 ファイルと chat-admin の `shared.test.ts`、それに 2 つの `examples/*.mjs`) は、入れたパッケージの `node_modules` の下のソースを歩く形 (`packageRoot`・`createRequire(...).resolve('@sskrc/ui-kit/…')`)。RAG-System の `unusedExports.test.ts` は ui-kit と chat-ui の全ファイルを根にして「使われない export」を数える。
6. **ui-kit の `exports` の表は、使う側が名指せる唯一の口で、`exports.test.ts` が表とファイルの一致を見る。** RAG-System に戻すと、このテストは対象を失う (パッケージの境界でなくなる)。ui-kit の試験 3,099 行のうち `exports.test.ts` 以外は、ファイルの隣で動く単体の試験。
7. **ui-kit のコードは RAG-System から出ている。** `383d36fe` の改名 (ui-kit へ動いた 87 件のうち、内容が同じ 77 件・少し変わった 10 件) は、現在の `frontend-web/src/` の同じ相対パスに対応する (`components/common/*`・`components/Markdown/*`・`hooks/*`・`shortcuts/*`・`theme/*`・`lib/speech/*`・`utils/*`・`mermaidFrame/*`)。現在の ui-kit は、そのあと `container`・`usePortalTarget`・`MediaLightbox` の変更などが入っており、履歴を戻すだけでは現在の内容にならない。RAG-System の `__tests__/{style,markdown}/` の試験は、そのとき RAG-System に残ったもの。
8. **AI-Router の管理画面は 0.2.0 のまま** (`container` の無い版)。凍結した `chat/` は消す予定で、同じ 0.2.0 を読む。
9. **ui-kit の読み手が揃えている写し**: `sourceGraph.ts` (ai-chat)・`sourceImports.ts` (RAG-System) は `specifiersOfText` の写しで、`sourceGraphCopy.test.ts`・`sourceImportsCopy.test.ts` が同じ事例で揃える (ui-kit の解体とは別の理由の写しだが、ui-kit を「入れたパッケージ」として辿る側が使う)。
10. **GitHub の側**: `sskrc/ui-kit` は非公開のリポジトリで、`v0.1.0`・`v0.2.0` の Release を持つ。3 つのリポジトリの CI は秘密 `UI_KIT_ASSETS_TOKEN` (`sskrc/ui-kit` を読める fine-grained のトークン) を使い、それが無いと `assets-dist.py ensure ui-kit-assets.manifest.json` が落ちる。アーカイブ (読み取り専用) にしたときの Release の読み出しへの影響は、この調査では確かめていない。

# スマホ幅でのビューア 4 件 (2026-10-05)

ユーザーの報告:

1. 「プレート」などの切り替えボタンが並ぶ帯が、幅の狭い環境で高くなる
2. PSD などのスマホ UI
3. Scratch のスマホ表示
4. AI チャットの Mermaid などをタップで拡大したい

実測は、無認証の dev (Vite) を headless Chrome で開き、`/api/*` を CDP で全部模擬して行った
(dev に書き込まない。手順は dev-app-isolated-cdp-check のメモ)。端末は 390×844 (縦) と 844×390 (横)、
タッチ有効、deviceScaleFactor 2。直し方は [mobile-viewer-ui-2026-10-05.md](../../plan/done/mobile-viewer-ui-2026-10-05.md)、修正内容は [prs/mobile-viewer-ui-2026-10-05.md](../../prs/mobile-viewer-ui-2026-10-05.md) (4 件とも 2026-10-05 に入った)。

## 1. 切り替えボタンの帯が高くなる

### 1-a. テキストエディタの帯 (編集 / プレート / 分割)

`.text-editor-layout-toolbar` ([index.css](../../../../apps/frontend-web/src/index.css) の
`@media (max-width: 1024px)`) が、幅 1024 以下で `height: 80px; flex-direction: column` になる。
帯の中身は `ViewModeTabs` 1 つだけなので、80px のうち 40px は空いている。

| 端末 | 帯の高さ |
| --- | --- |
| 390×844 | 80px (`[1,67,388,80]`) |
| 844×390 | 80px (`[81,96,682,80]`) |

規則は段 5 (d30db2f3) より前からあり、段 8 (1d6717c4) で 900 → 1024 に揃えられただけで、
中身が 2 段だった頃の名残と見られる。HTML・TSX (プレート)、Markdown・Mermaid など、
プレビューを持つ全ての形式で同じ帯を使う。

### 1-b. ビューアの `vw-bar--wrap` (13 ビューア)

[viewers.css](../../../../apps/frontend-web/src/viewers.css) の

```css
.vw-bar--wrap .vw-bar-tabs { order: 5; width: 100%; }
```

が、狭い帯ではタブを**必ず**自分の行に落とす。タイトルとボタンが 1 行に収まる幅でも 2 段になる。
`narrow` (ビューア自身の幅 < 720) で `vw-bar--wrap` を付けるのは
Ecad / IcLayout / Molecule / Nifti / Edf / Sequence / Vensim / Vcd / Scratch / Fits / Touchstone / Pcap の帯。

Scratch (エディター / プレイヤー + 保存) の帯は 390 幅で 75px になる。1 段目に保存だけ、2 段目にタブ。

## 2. PSD・XCF のスマホ UI

[PsdPreview.tsx](../../../../apps/frontend-web/src/components/FileExplorer/Viewers/Image/PsdPreview.tsx) と
[XcfPreview.tsx](../../../../apps/frontend-web/src/components/FileExplorer/Viewers/Image/XcfPreview.tsx) は
同じ形をしている (ステージ + 下の操作プレート + 右のレイヤーパネル)。

- **パネルが幅を食う**。`.vw-shell--row` の中で `.vw-panel--wide` (300px 固定) が常に出る。
  390 幅ではステージが **88px** しか残らない (`stage [1,67,88,776]`、`panel [89,67,300,776]`)。
  パネルを閉じる手段がない。
- **パン・ズームがマウスだけ**。`onMouseDown/Move/Up` と `onWheel` だけで、タッチのドラッグ・
  ピンチが効かない。指で動かせない。
- **操作プレートがはみ出す**。拡大・縮小・1:1 にファイル名が続き、88px のステージでは切れる。
  ファイル名はオーバーレイの見出しにも出ている。
- **PSDTool 互換スイッチの説明がホバーだけ** (`onMouseEnter/Leave`)。タッチでは読めない。
  説明の吹き出しはパネルの左にはみ出す位置 (`right: 64px; width: 240px`) で、パネルは
  `overflow: hidden` なので端が切れる。
- 初期の全体表示は四辺に 80px ずつ余白を取る。88px のステージでは計算上マイナスになる。
- ステージの余白 (チェッカー部分) の上を横に払うと、オーバーレイのスワイプでファイル送りになる
  (`SWIPE_IGNORED_SELECTOR` に入っているのは `canvas` だけ)。

## 3. Scratch のスマホ表示

[ScratchPreview.tsx](../../../../apps/frontend-web/src/components/FileExplorer/Viewers/Specialized/ScratchPreview.tsx) と
[editor.html](../../../../apps/frontend-web/public/libs/scratch/editor.html)。

- 幅 900 未満で開くとプレイヤーで始まる (既存)。プレイヤーは scratch-gui の全画面プレイヤーで、
  ステージは幅に合う。ただし右上に**全画面を抜けるボタン**があり、押すと全画面でない小さな
  プレイヤーになる (タブは「プレイヤー」のまま)。
- 「エディター」に切り替えると、`editor.html` の `min-width: 1024px; min-height: 640px` のまま
  iframe の中でスクロールする。390 幅では左端のブロック一覧しか見えず、ステージは画面外。
  844×390 では高さ 293px に 640px が入らず、下が切れる。
- scratch-gui 自身の最小幅も 1024 で、CSS に「この幅で釣り合わせてある」と書かれている
  (`.gui_editor-wrapper` が `flex-basis: calc(1024px - 408px - …)`・`flex-shrink: 0`)。
  iframe の中のレイアウトを狭めることはできない。
- 実測 (editor.html 単体、ステージの大きさ別):

  | 幅 | ステージ | 中身の幅 |
  | --- | --- | --- |
  | 1024 | 大 | 1024 (エディター 598 + ステージ欄 426) |
  | 900 | 小 | 900 (642 + 258) |
  | 800 | 小 | 856 で横スクロール (598 + 258) |

  ステージを小 (`scratch-gui/StageSize/SET_STAGE_SIZE`、`small`) にすると、最小幅は **856** に下がる。
  高さは 480 でも崩れない (`body` の `min-height: 640px` が縦スクロールを作っているだけ)。
- アプリの viewport は `user-scalable=no` なので、ブラウザのピンチで拡大して見ることもできない。

## 4. AI チャットの図を拡大できない

チャットの本文は [GrowiMarkdownPreview.tsx](../../../../apps/frontend-web/src/components/Markdown/GrowiMarkdownPreview.tsx)
で描く ([AIChat.tsx](../../../../apps/frontend-web/src/components/AIChat/AIChat.tsx)、
[ToolTraceView.tsx](../../../../apps/frontend-web/src/components/AIChat/ToolTraceView.tsx) の 2 か所)。

- Mermaid は `MermaidDiagram` が SVG を `.growi-md-mermaid` に入れるだけ。幅に合わせて縮むので、
  スマホでは文字が読めない。タップしても何も起きない。
- PlantUML は `<img>`、本文中の画像 (`![](…)`) も素の `<img>`。同じく拡大できない。
- `run_code` の図 (`.chat-code-figure`) は `<a target="_blank">` で、タップすると新しいタブで画像が開く。
  アプリから出てしまい、戻るのに手間がかかる。
- 拡大・パン・ピンチを持つ部品は画像プレビューの `ZoomablePreviewImage` (OCR・回転・原寸切替つき、
  1,498 行) と、canvas 描画用の `useCanvasViewport`。DOM の中身 (SVG・img) を任意に拡大する
  汎用の部品はない。
- チャットはプレビューオーバーレイ (`--z-viewer: 1000`) の中にも出る。上に重ねるものは
  `--z-over-viewer` 帯が要る。

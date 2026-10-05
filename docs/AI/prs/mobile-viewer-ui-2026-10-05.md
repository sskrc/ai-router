# スマホ幅でのビューア 4 件 — 修正 (2026-10-05)

調査: [mobile-viewer-ui-2026-10-05.md](../research/done/mobile-viewer-ui-2026-10-05.md)・
計画: [mobile-viewer-ui-2026-10-05.md](../plan/done/mobile-viewer-ui-2026-10-05.md)。

確認はすべて実画面で行った。無認証の dev (Vite) を headless Chrome で開き、`/api/*` を CDP で模擬
(dev に書き込まない)。端末は 390×844 と 844×390 (タッチ、deviceScaleFactor 2) と 1440×1000 (マウス)。
指の操作は `Input.dispatchTouchEvent` で送り、変換・箱の位置を数値で読んだ。

## 1. 切り替えボタンの帯が 2 段になる (e1193dc2)

- テキストエディタの帯 (編集 / プレート / 分割): 幅 1024 以下で `height: 80px; flex-direction: column`
  になる規則を消した。中身はタブ 1 つ。**80px → 40px** (390・844 幅とも)。
- `vw-bar--wrap`: `.vw-bar-tabs` を必ず自分の行に落としていた `order: 5; width: 100%` を消し、
  折り返す帯ではタイトルの `flex-basis` を 6em にした。行の折り返しは基準幅で決まるので、長い
  ファイル名が 1 行を取ってしまわない。Scratch の帯は **75px → 42px**。Touchstone (タブ 6 つ + ボタン 2 つ)
  は 390 幅では今も 2 段 (入らない) だが、タブはタイトルの横に来る。844 幅では 1 段になった。

## 2・3. PSD・XCF (02f8a0ac)

- `hooks/useStagePanZoom.ts`: DOM の中身を CSS の transform で動かすパン・ズーム。Pointer Events で
  1 本指 = 移動、2 本指 = ピンチ (指の中点を中心)、ホイール = カーソル位置、ダブルタップ /
  ダブルクリック = 全体 ⇄ 2 倍。変換は ref に直接書く (指の動きで React を再描画しない)。
  ユーザーが触るまでは、ステージの大きさが変わるたびに全体表示し直す。幾何は純関数
  (`fitZoomFor` / `zoomAround` / `pinchStep`) にしてテストした。
  - 罠: Chrome は拡大できないページでダブルタップに `dblclick` も出す。自前のダブルタップ判定と
    合わせて 2 回切り替わり、全体表示に戻らなかった。直前の押下がマウスでなければ `dblclick` を無視する。
- `Viewers/Image/LayeredImageShell.tsx`: PSD と XCF が別々に同じ形で書いていたステージ・操作プレート・
  レイヤーパネル・PNG 保存をまとめた。狭い幅 (ビューア自身 < 720) では、パネルは閉じて始まり、
  プレートのレイヤーボタンで開く。縦長の器では下 (新しい `.vw-panel--sheet`、高さ min(46%, 420px))、
  横長では右に、ステージと並べて出す。プレートに「全体表示」を足し、狭い幅ではファイル名を外した。
  ステージは `.vw-stage--gesture` (`touch-action: none`) と `no-preview-swipe`。
- PSDTool 互換の説明: ホバーだけだったのを、情報ボタンのタップでも開くようにした (マウスは
  `pointerType` を見てホバー)。吹き出しは見出しの下、パネルの内側に出す (前は左が切れていた)。
- 結果 (390×844): ステージ **88px → 388px**、パネルを開くとステージ 419px + パネル 357px。
  1 本指で (+60, +40) → `translate(60px, 40px)`、ピンチ 80 → 200px で 2.5 倍・指の下の点が動かない、
  ダブルタップで全体表示、チェッカー部分で左に 160px 払ってもファイル送りにならない (画像だけ動く)。
  デスクトップの配置は前と同じ (ステージ 930 + パネル 300)、ドラッグ・ホイール・ダブルクリックも同じ。

## 4. Scratch (a83eb51c)

- scratch-gui は幅 1024 (小ステージなら 856) より狭くはレイアウトできない (`.gui_editor-wrapper` が
  `flex-shrink: 0`)。狭い器でエディターに切り替えたら、初回だけ GUI を小ステージにし
  (`scratch:stage-size`)、iframe をその最小の大きさで描いて**ホスト側から** `transform: scale()` で縮める。
  倍率は `min(1, 幅 / 最小幅, 高さ / 480)` (`scratchLayout.ts`)。iframe の中の座標は縮める前と同じ。
- editor.html: ステージの大小が変わると `scratch:layout {minWidth}` を返す。高さの下限は 640 → 480
  (400 でも崩れないことを確かめた)。プレイヤーでは全画面解除ボタンを CSS で消し、Esc でも全画面から
  出ないように `isFullScreen` を戻し続け、ステージを縦の中央に置く。
- 狭い器では帯に「全画面で表示」ボタン (`document.fullscreenEnabled` の端末だけ)。保存状態の文字も
  基準幅を短くし、折り返さずに省略する。
- 結果: 390×844 で 0.45 倍 (856×1619 で描く)、844×390 で 0.52 倍、全画面で 0.73 倍。iframe の中も外も
  スクロールしない。**指でパレットのブロックを作業場に引くと、指の下に落ちる (誤差 0px、両方の向き)**。
  プレイヤーは全画面のまま、解除ボタンは `display: none`。デスクトップは等倍・大ステージ・ボタン無しのまま。

## 5. AI チャットの図 (edbbc003)

- `common/MediaLightbox.tsx`: SVG の文字列か画像の URL を全画面に出す。`useStagePanZoom` で操作、
  `--z-over-viewer` 帯 (チャットはプレビューの中にも出る)、Esc は `ShortcutModalScope`、開いたら閉じる
  ボタンに焦点を移し、閉じたら戻す。地の色はテーマに従う (Mermaid はテーマの配色で描かれる)。
- `common/ZoomableImage.tsx`: タップで開く画像。`href` を渡すとリンクのままで、普通のタップだけ拡大、
  修飾キー・中ボタンは新しいタブ。
- `GrowiMarkdownPreview` に `zoomableMedia`。チャットの 2 か所 (本文・ツールの経過) で有効。
  Mermaid は図のどこをタップしても開き (文字を選んだドラッグは除く)、角のボタンはキーボード用 (図の
  上に余白を取り、ノードに重ねない)。PlantUML と本文の画像も開く。リンクの中の画像は
  `InsideLinkContext` で見分けてリンクのまま。
- `run_code` の図・出どころの無い `video_frames` の静止画・送ったメッセージの画像の添付も開く。
- **`components` を `useMemo` にした**: 描画のたびに作り直していたため、react-markdown が型の違う
  部品と見て、親の再描画ごとに全部のコードブロックを作り直していた (Mermaid の描き直し)。
  拡大表示もそのたびに閉じる。入力欄に文字を打っても図の DOM が同じままであることを確かめた。
- 結果: 390×844 で図をタップ → 拡大表示 (全体表示 0.36 倍、ピンチで 1.08 倍)、Esc と × で閉じる、
  図のリンクを普通にタップしても新しいタブは開かない、リンクの中の画像は素のまま。
  1440×1000 ではホイールで拡大。エラーは 0。

## テスト

- 足したもの: `hooks/__tests__/useStagePanZoom.test.ts` (7)・`Specialized/__tests__/scratchLayout.test.ts` (4)。
- `pnpm vitest run` 118 ファイル 1,253 件が通る。`tsc -p tsconfig.app.json --noEmit` 0 件。触ったファイルの
  eslint は 0 エラー (警告は前からある AIChat.tsx の `no-explicit-any` 18 件と XcfPreview の 3 件だけ)。

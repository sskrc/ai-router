# 自前で描く画像の土台を ImageStage の 1 つにした (段 W7 の 1 つ目、2026-10-18)

方針: [architecture-review-2026-10-16.md](../plan/open/architecture-review-2026-10-16.md) の段 W7 (AR-89) のうち、画像の部分。three.js のビューアの土台 (`useThreeHost`) と 2D のキャンバス (`useCanvasViewport`) は、この段の残り。

自分で中身を描く画像のビューアの土台が、ばらばらだった。

- XPM・XBM・Netpbm の 3 つは、同じ枠 (ドラッグとホイールのパン・ズーム、合わせるボタン、背景の切り替え、寸法の札) を手で写していた。合わせる倍率の計算 (`computeAutoZoom`) も 3 回あり、XBM だけホイールが無かった。
- DDS と TGA にはズームが無かった。DDS はサーバーのサムネイルを `<img>` で出すだけで、文書 (frontend-preview.md) の「ブラウザでデコード」と食い違っていた。
- XPM の背景の切り替えのボタンの説明は、英語の直書きだった。

## 変えたこと

- **`Image/ImageStage.tsx`**: 自分で描いた画像 (原寸のキャンバス) か、サーバーが描いた画像を受け、`useStagePanZoom` で動かす (ホイール・ピンチ・ドラッグ・ダブルクリック)。拡大・縮小・合わせる・原寸のボタン、市松と白の背景、寸法と倍率の札を持つ。
- **`useStagePanZoom`** に 2 つ足した。
  - `wholeSteps`: ドット絵は整数倍だけで拡大して合わせる (`fitZoomFor`)。前の `computeAutoZoom` と同じ考え方で、12 倍まで。
  - `onZoom`: 倍率が変わったら知らせる (札の表示のため)。
- 5 つのビューアは、読み取りと原寸のキャンバスへの描画だけになった。
  - XPM・XBM・Netpbm: ドット絵として出す。手書きの枠・パン・ズームと、3 つの CSS Modules を消した。
  - TGA: ブラウザでデコードしたキャンバスを、その土台に載せる。デコードできなければ、前と同じくサーバーのサムネイル。
  - DDS: サーバーが描いた画像を、大きさを読んでから土台に載せる。文書は「TGA はブラウザでデコード、DDS はサーバーが描いた画像」に直した。
- 背景の切り替えのボタンに、訳した名前と `aria-pressed` を付けた。
- XPM・XBM・Netpbm は `any` が無くなったので、`any` の基準から外した。白い背景の生の色の許可は、`ImageStage` に移した。

## 確かめたこと

- tsc・eslint・vitest (200 ファイル・1,831 件) が通った。足した試験: ドット絵は整数倍で拡大し、縮小は自由。
- 画面の比較 (e2e): 5 場面を前の版と比べた。差は意図したもの (DDS・TGA にズームの板と札が付いた、XBM・Netpbm の枠が共通の土台になった、XPM の札とボタンの名前)。XBM と DDS の画面を目で見て、絵と倍率が正しいことを確かめた。
- TGA の場面は、読み込みの終わりを `<img>` でなくキャンバスで待つようにした。

## three.js の土台 (続き)

- `Common/threeHost.ts` の `createThreeHost(container, { camera, controls })` を置いた。レンダラ (画素の比は 2 倍まで)・キャンバス・ResizeObserver による大きさの追従 (透視と平行投影のカメラ)・軌道の操作・描画のループ (`onFrame`)・失われた WebGL のコンテキストの回復・`disposeThreeScene` による後片付けを 1 か所で持つ。
- 8 つのビューアを全部これに移した: ボクセル・G-code・STEP・分子・IC のレイアウト・ベクトルのプロット・MMD・3D。
  - 土台に 2 つ足した。`renderOnDemand` と `invalidate()` (分子は、カメラが動いたか中身が変わったときだけ描く。前の電池の節約をそのまま保つ)、`setCamera()` (IC のレイアウトは透視と平行投影を切り替える。操作はビューアのもので `controls: false`、毎フレームの更新は `onFrame`)。
  - ベクトルのプロットと MMD は window の resize しか見ていなかったので、パネルの開閉で大きさが追従しなかった。どちらも要素の大きさを見るようになった。画素の比の上限が無かった 3 つ (ボクセル・ベクトルのプロット・MMD) も 2 倍までになった。
  - STEP と 3D は軌道の操作を遅れて読み込んでいたが、土台が始めから持つ。STEP は自前の後片付けで WebGL のコンテキストを返していなかったが、`disposeThreeScene` を通るようになった。STEP は `any` が無くなったので、`any` の基準から外した。
  - 番人: `WebGLRenderer` を作るのは `threeHost.ts` だけ (`threeHost.test.ts`)。
- 画面の比較 (e2e): 3D の 10 場面 (IC の 3D・分子 2・ベクトル・MMD・G-code・STEP・STL・OBJ・ボクセル) で前の版と差 0。描き方を変えた分子と IC の 3D は、画像も目で確かめた。
- 残りは 2D のキャンバス (`useCanvasViewport` を入力の層と変換の層に分け、自前でホイールとポインタを扱う DXF・Gerber・VCD・EDF・NIfTI・地図を載せる)。

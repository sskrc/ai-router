# キーボードで届かない操作要素 (2026-10-14)

名前の無いボタンとダイアログを直したとき (`unnamed-icon-buttons-2026-10-14.md`、`unnamed-icon-buttons-remaining-2026-10-14.md`) に見つけ、扱わなかったもの。まだ直していない。

## 1. クリックだけで動く素の要素 (61 個)

`src/` の TSX を構文木で読み、`onClick` を持つ素の要素 (`div`・`span`・`tr`・`g` など。`button`・`a`・`input` などは除く) のうち、`role` も `tabIndex` も持たないものを数えた。押すと閉じる背景の幕 (32 個、Escape や閉じるボタンでも閉じられる) と、`stopPropagation` だけのもの (2 個) を除くと 61 個ある。どれも Tab で焦点が届かず、読み上げでは操作できるものと分からない。

| 場所 | 個数 | 要素 |
| --- | --- | --- |
| エクスプローラ | 6 | 一覧の行と格子のカード (エクスプローラのキー操作では動く)、並べ替えの見出し、パンくず、移動先のフォルダの木 (2) |
| ダッシュボード | 2 | 容量の図のパンくずと区画 |
| ジョブの一覧 | 1 | 開閉 |
| Markdown | 1 | 図の拡大 (横の拡大ボタンでも開ける) |
| ECAD | 8 | 層・ネット・部品・シート・シンボル・パッケージの一覧の行 |
| Vensim | 10 | 変数の切り替え・式の参照・表の行 |
| MIDI | 5 | テンポの入力、トラックの一覧と全部の切り替え、軽量表示の切り替え |
| Unity | 4 | 木の行と開閉 |
| IC レイアウト | 4 | セル・層の一覧、層の重ねの切り替え |
| EDF・VCD | 4 | チャンネルの切り替え・注釈への移動、信号の木と行 |
| PSD の層 | 2 | 層の行、表示の切り替え |
| アーカイブ・HAR | 3 | 一覧の行 (上へ、フォルダへ、要求の開閉) |
| そのほかのビューア | 10 | VOCALOID のトラックの行、plist とテキストエディタの折りたたみ、漫画のページの領域、メールの一覧、Gerber の層、pcap の 16 進、プレイリストの行、配列の特徴 (SVG の `g`)、UI の木 |
| 使われていない部品 | 1 | `SidebarPreview` (一度も描かれていない) |

行・木・切り替え・図など形がさまざまで、要素ごとにキーボードでの動かし方 (Tab で 1 つずつか、矢印で動く 1 つの焦点か) を決める必要がある。

## 2. 幕を持つ引き出しがダイアログとして扱われていない

スマホ幅で、画面を幕で覆って横から出る面がある。どれも `role="dialog"`・`aria-modal`・`inert` が無く、開いている間も後ろに Tab の焦点が届く。

- 左のナビゲーションの引き出し (`Sidebar.tsx`)
- チャットの会話の一覧 (`ChatSessionList.tsx` の `chat-sessions-scrim`)
- ビューアの横の面 (`vw-scrim`): ECAD・EDF・FITS・IC レイアウト・分子・NIfTI・配列・Touchstone・VCD・Vensim・xschem の 11 個

共有のフック `useModalLayer` は、要素がダイアログとして描かれれば使える。

## 済んだこと

2026-10-14 に全部直した。計画は [keyboard-unreachable-controls-2026-10-14.md](../../plan/done/keyboard-unreachable-controls-2026-10-14.md)、記録は [prs/keyboard-unreachable-controls-2026-10-14.md](../../prs/keyboard-unreachable-controls-2026-10-14.md)。

- 1: 操作する要素は button にし (状態は aria-pressed・aria-expanded・aria-current・role="switch")、行の中に別の操作がある行は器にして操作を並べた。エクスプローラと pcap の一覧は、器が焦点を持つ listbox と option にした。同じことがキーボードでできる補助のクリックは `pointer-only:` の注釈で残した。番人 `clickables.test.ts` は、この表に無かった 6 か所 (プレビューの器、Vensim と配列のグラフ、VOCALOID のクリップの図、pcap の行) も拾い、直した。VOCALOID には再生位置のシークバーを足した。使われていない `SidebarPreview` は消した。
- 2: ビューアの横の面は共有の `ViewerPanel` にまとめ、狭い幅では覆う中身だけを外すダイアログにした (ツールバーと見出しは使えるまま)。ナビゲーションとチャットの会話の一覧は、開いている間はモーダルのダイアログ、閉じている間は inert にした。

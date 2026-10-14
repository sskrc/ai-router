# 名前の無いアイコンボタン: 残り (2026-10-14)

[unnamed-icon-buttons-2026-10-14.md](unnamed-icon-buttons-2026-10-14.md) の調査の途中で見た、名前とは別の操作要素の問題。名前の無いボタンは全部直したので、元の文書は done へ移し、扱わなかったこの 2 つを分けた。

## 1. プレビューの器が、後ろの画面を操作の外に出していない

`FullPreviewOverlay.tsx` の器は `role="dialog"`・`aria-modal`・`inert` のどれも持たない。

- プレビューを開いている間も、後ろのエクスプローラのボタン (戻る・一覧と格子の切り替えなど) は DOM に残り、画面に見えるものとして数えられる。dev の実画面で、名前の無いボタンを数えたときに、プレビューの場面にもエクスプローラのボタンが入っていた。
- 読み上げでは、プレビューの中と後ろの区別が付かない。Tab で後ろのボタンに焦点が移るかは確かめていない。

## 2. クリックだけで動く `div` の切り替え

UtaFormatix のダイアログの節の切り替え (`UtaformatixModal.tsx` の `SectionToggle`、「日本語歌詞の変換」「歌詞の置換」など) は、`onClick` を持つ `div` で、`role`・`tabindex`・キーの処理が無い。キーボードでは開け閉めできず、読み上げではスイッチと分からない。

見たのはこの 1 か所だけで、クリックで動く `div` がほかにいくつあるかは数えていない。

## 追加の調査 (2026-10-14)

### ダイアログ全体

1 を直すにあたり、ほかのダイアログも見た。後ろの画面を `inert` にしているダイアログは 1 つも無い。`aria-modal="true"` は支援技術に「外を読まない」と伝えるだけで、Tab の焦点もポインタも外へ出られる。

- `role="dialog"` と `aria-modal` を持つもの: 共有の `NestedModalShell` と `ConfirmDialog` (これを使う 11 のダイアログを含む)、`MediaLightbox`、`MediaInfoSheet` の顔の操作とシート、写真の `AlbumShareModal`・アルバムへの追加・人物のグループとその削除の確認、設定の写真のインデックス、コードエディタのショートカットの一覧と言語の選択、アプリのショートカットの一覧。
  - `NestedModalShell` と `ConfirmDialog` は題名を描くが、ダイアログと結び付けていない (`aria-labelledby` が無い)。読み上げではダイアログの名前が無い。
- どちらも持たないもの (1 のプレビューの器を除く): ACL の編集、保存して閉じるかの確認 (`CloseConfirmModal`)、名前の衝突 (`ConflictModal`)、メディア変換、高解像度化、UtaFormatix、写真の重複削除、人物の統合、地図の範囲選択。
- 動画の音量のポップオーバーは `role="dialog"` だが `aria-modal` の無い非モーダルで、後ろを操作できる作りが正しい。
- 自前のスクロールバー (`OverlayScrollbar`) は `#root` の中に portal で描く。使うのはページの部品 (写真・ダッシュボード・設定・操作ログ・チャット・一覧) だけで、ダイアログの中には無い。

### クリックだけで動く素の要素

`src/` の TSX を構文木で読み、`onClick` を持つ素の要素 (`div`・`span`・`tr`・`g` など。`button`・`a`・`input` などは除く) のうち、`role` も `tabIndex` も持たないものを数えた。102 個あった。

- 押すと閉じる背景の幕: 33 個。どれも Escape や閉じるボタンでも閉じられるので、キーボードの操作は欠けていない。
- `stopPropagation` だけのもの: 6 個。操作ではない。
- それ以外: 63 個。2 の UtaFormatix の 2 つ (節の切り替えと出力形式のカード) のほか:
  - エクスプローラ: 一覧の行と格子のカード (エクスプローラのキー操作で動く)、並べ替えの見出し、パンくず、移動先のフォルダの木
  - ビューア: 層・トラック・信号・チャンネルの一覧の行と切り替え (ECAD・Gerber・IC レイアウト・EDF・VCD・Vensim・MIDI・VOCALOID・PSD の層・Unity・UI の木・plist・HAR・アーカイブ・メール・pcap・プレイリスト)、漫画のページの領域、テキストエディタの折りたたみ
  - ほか: ダッシュボードの容量の図、ジョブの一覧の開閉、Markdown の図の拡大、使われていない `SidebarPreview`

## 済んだこと

2026-10-14 に、1・2 とダイアログ全体を直した。計画は [dev-check-followups-2026-10-14.md](../../plan/done/dev-check-followups-2026-10-14.md)、記録は [prs/dev-check-followups-2026-10-14.md](../../prs/dev-check-followups-2026-10-14.md)。

- 1 とダイアログ全体: 共有のフック `useModalLayer` で、モーダルのダイアログが開いている間は後ろを `inert` にし、焦点を出し入れする。役割と名前の無かったダイアログには付けた。
- 2: 節の切り替えは `role="switch"` の button、出力形式のカードは `aria-pressed` の button にした。

扱わなかったもの (残りのクリックだけで動く要素 61 個と、スマホ幅の引き出し) は [keyboard-unreachable-controls-2026-10-14.md](../open/keyboard-unreachable-controls-2026-10-14.md) に分けた。

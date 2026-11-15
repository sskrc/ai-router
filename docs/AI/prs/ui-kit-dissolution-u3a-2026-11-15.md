# ui-kit の解体 U3a: 管理画面が `@sskrc/ui-kit` を読まなくなった

方針は `ui-kit-dissolution-2026-11-14.md` の U3a と O2-3、調査は `ui-kit-usage-2026-11-14.md` の 2.3。
ai-chat の chat-ui の自立 (`chat-ui-standalone-u1c2-2026-11-14.md` ほか) の前例に沿った。

## 何を変えたか

`apps/ai-router-admin/` だけ。管理画面が ui-kit から使っていたものを、自分のソースに持った。

| 前 (ui-kit) | 後 (管理画面の自分のもの) |
| --- | --- |
| `components/SelectMenu` | `src/components/SelectMenu.tsx` (201 行) |
| `hooks/useModalLayer` | `src/components/modalLayer.ts` (106 行)・`ime.ts` |
| `theme` (`ThemeProvider`・`useTheme`) | `src/theme/{theme.ts, ThemeContext.ts, ThemeProvider.tsx}` |
| `assets/theme-init.js` | `assets/theme-init.js`。`vite.config.ts` の `themeInitPlugin` が `/ui/theme-init.js` で配る (`script-src 'self'` のまま外部ファイル) |
| `utils/randomId` | `src/utils/randomId.ts` |
| `shortcuts` (`ShortcutProvider`) | 持たない。`App.tsx` から外した (Escape は要素の `onKeyDown`) |
| `locales` の `common.close` | `admin.common.close` (ja・en) |
| `styles/global.css` (markdown 込みの 2,663 行) | `src/styles/{tokens, base, shell, global}.css` (591 行)。使っているクラス 20 と、それが読む変数 (閉包 76 名) だけ |

- CSS はコピー元から機械で抜いた (使うクラスだけの規則と、`var()` の閉包の変数)。層 (`@layer global`) と、`:root`・dark・light・`@media`・`@supports` の分け方は元のまま。コメントは書き直した。markdown・スクロールバーの `.ui-oscroll`・使わないクラスは持ってきていない。
- `package.json` の依存・`vendor/ui-kit/`・manifest・CI は **消していない** (U3z)。`vite.config.ts` の `resolve.dedupe` と `tsconfig.app.json` の `paths` (kit の tsx が二重の React を読まないため) は、kit を読まなくなったので外した。

## `SelectMenu` の決め (O2-3)

15 か所の使い方を読んだ。載せているもの: `id`・`value`・`options` (`value`・`label`・`meta` 〔2 行目〕・`icon`)・`disabled`・`placeholder`・`ariaLabel`・`icon` (閉じた欄の)・`multiple` (束のメンバー、1 か所)。値の型は `SelectMenuOption<T>` の狭め (`Thinking`・`Level` など)。**`compact`・選択肢ごとの `disabled` (鍵の印)・上に開く指定は使っていない** (上に開くのは付ける指定でなく、窓の下の空きで決まる自動の反転)。

ネイティブの `<select>` (C) では足りない (`meta` の 2 行目・アイコン・`multiple` の複数選択・反転)。登録簿の `ShortcutModalScope` に頼る A は重い。**B にした**: ui-kit の `SelectMenu` の見た目と動き (矢印・Home・End・Tab・外のクリック・現在値にフォーカス・下の空きが足りなければ上へ) を写し、Escape は `onKeyDown` で取って `stopPropagation` する (ダイアログの中の一覧で Escape が一覧だけを閉じる)。`compact`・選択肢の `disabled` は落とした。

## テーマの鍵

`rag-theme` をやめ、`ai-router-admin-theme` にした (言語の鍵 `ai-router-admin-language` と揃う)。**古い鍵を読む互換は書いていない**。`assets/theme-init.js` と `theme.ts` の表・鍵・フォールバックを突き合わせる試験を `src/theme/themeInit.test.ts` に置いた (ui-kit の同名の試験の写し)。

## ダイアログの動き (`modalLayer.ts`)

ui-kit のものから、登録簿とのつながりを外した小さい版。開いている間は `#root` と先に開いたダイアログを `inert` (数えて、最後の 1 つが閉じたら外す)・焦点をダイアログへ入れ、閉じたら元の所へ戻す・Escape で閉じる (IME 変換中と押しっぱなしの繰り返しは除く)・鍵はダイアログより上へ出さない。焦点が `<body>` に落ちたとき (最後の部品のあとの Tab・中身が消えたとき) は、最上段のダイアログへ戻す (`focusout` と `MutationObserver`)。ページのスクロール固定と、ほかのドキュメントの層の数え方は持たない (管理画面は 1 ページ)。

## 検証

- `tsc -p tsconfig.app.json`・`eslint .`・`vitest run` (11 ファイル・57 件)・`vite build` が通る。
- `shared.test.ts` を直した: kit を読まずに自分の `assets/theme-init.js` を配ること・`src/` の非試験に `@sskrc/ui-kit` が無いこと・`var(--x)` (代わりの値の無いもの) が全部 `tokens.css` に定義されていること。
- 管理画面の e2e (`e2e/checks.mjs`・使い捨ての AI-Router・本物の headless Chrome・dev のコンテナは使わない) の全部の段が通る (select でのサービスの追加・束のメンバーの複数選択・ダイアログ・暗い/明るい・狭い幅)。
- 追加の実ブラウザの確認 (使い捨て・リポジトリには入れていない): ダイアログで `#root` が `inert`・焦点がダイアログの中・select が開いて現在値/選択肢に焦点・ArrowDown で移る・Escape で一覧だけ閉じて焦点が欄に戻る (ダイアログは残る)・キーボードでの選択・クリックでの選択・外のクリックで閉じる・Tab が外へ出ない・Escape でダイアログが閉じ `#root` が戻り焦点が開いた所へ戻る・テーマの切り替えが `ai-router-admin-theme` に残り再読み込みで保たれる。
- `rg '@sskrc/ui-kit' apps/ai-router-admin` は、`package.json` の依存・`shared.test.ts` の検査の文字列だけになった。

## 見ていないこと

- 細かい見た目の比べ (利用者があとで指示する)。e2e の撮影 (暗い・明るい・狭い) は目で見て、崩れが無いことだけ確かめた。
- 実機のスマホ・タッチでの select。
- ダイアログが重なる (ダイアログの上にダイアログ) 場面。いまの画面には無く、`inert` の数えは書いたが試していない。
- スクリーンリーダー。

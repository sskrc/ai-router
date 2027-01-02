# 管理画面: http で開いたときもトークンのコピーボタンを効かせる (2027-01-02)

## 何が起きていたか

- 新しいトークンのダイアログ (`SecretDialog`) のコピーボタンは、`navigator.clipboard` だけを使っていた。
- `navigator.clipboard` は secure context (https か localhost) にしか無い。別の機械から http で開くと無いので、コピーされず、ボタンの表示も変わらなかった (入力欄が選択されるだけ)。
- API ドキュメントのコピーボタンは、無いときの代わり (`textarea` と `execCommand('copy')`) を持っていたので動いていた。

## 変えたこと

- 代わりを持つ `copy.ts` を `screens/docs/` から `components/` に移し、`SecretDialog` も `useCopy` を使う。
- どちらの方法も効かないときは「コピーに失敗しました」と出し、トークンの欄にフォーカスを移して選択したままにする (Ctrl+C で写せる)。
- 「コピーしました」は API ドキュメントのボタンと同じく 2.2 秒で戻る。
- ESLint: `navigator.clipboard` を `components/copy.ts` の外で使うと落ちる (落ちることを確かめた)。

## 確かめたこと

- `copy.test.ts` (4 件): API があるとき・無いとき・断られたとき・どちらも効かないとき。
- `e2e/copy.mjs` (新): headless Chrome で、localhost でない名前の http から開いてボタンを押し、実際に貼り付けた中身を見る。直す前のビルドではトークンの 2 項目が落ち、直したビルドでは全部通る。API ドキュメントの「URL をコピー」は前後とも通る。コピーできないときにトークンが選択されることも見る。
- 管理画面の `typecheck`・`lint`・`test`・`build`。

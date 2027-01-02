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

## dev に入れたこと (2027-01-02)

- コミット `6e17a27` (v0.16.1)。管理画面はビルド用の利用者の写しで作り、`publish_ai_router_admin` と同じ手順で出した。`ai_router`・`ai_router_image` と core の bin (`embedding_service`・`whisper_service`・`ai_convert_run`) も作り直した。
- 20:51 (JST) に `ai-router`・`ai-embedding`・`ai-whisper` を再起動した。3 つとも `active`。`/healthz` は `{"status":"ok","version":"0.16.1"}`。journal に warning・error・panic は無い。
- 出した管理画面を取り出して `e2e/copy.mjs` を流し、全部通った。
- Release: [release-v0-16-1-2027-01-02.md](release-v0-16-1-2027-01-02.md)。

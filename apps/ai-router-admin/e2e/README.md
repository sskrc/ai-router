# 管理画面の台本 (e2e)

本物の AI-Router を一時のデータ置き場で起動し、ビルドした管理画面を本物のブラウザ (headless Chrome) で動かして確かめる道具。
`apps/e2e-kit/chrome.mjs` の Chrome の操作を借りる。要るのは Node 22 と `google-chrome`、ビルドした `ai_router` と `dist/`。
模擬の API は使わない。管理 API の答えを、画面が正しく描き、正しく送ることを見る。

```sh
cd apps/backend-rs && cargo build -p ai-router            # target/debug/ai_router
cd apps/ai-router-admin && pnpm build                       # dist/ (node_modules はコンテナのものなので、コンテナの中で流す)
node e2e/checks.mjs ../backend-rs/target/debug/ai_router [outDir]
```

- 模擬の llama-server (OpenAI 互換・鍵 `test-key`・`/models` と `/v1/models` と `/models/unload`) を台本が node で起こす。discover・unload は本物の router がこれに向かう。
- 使い捨ての `ai_router` は、台本が一時のデータ置き場 (`TMPDIR` の下) と空きポートで起こし、終わりに自分の PID だけを止める。バイナリは写して渡してもよい (他の人のビルドで入れ替わらない)。
- **`TMPDIR` を長いパス (スクラッチ領域の深い所など) にして流さない**: Chrome が起動できず (`chrome did not start`、30 秒 × 3 回待つ)、台本が落ちる。`TMPDIR` は既定のままにする (`outDir` は長くてよい)。
- 台本: サインイン (違うトークン・管理でないトークンは断る・入ると最初にダッシュボード) → トークンを作る・秘密を 1 度だけ見せる・使える・利用ルールを直す・取り消す →
  サーバー (鍵は出ない・鍵を変えずに保存すると鍵が残る・鍵を消す・種類を用途の分類から選んで足す・保存前にほかの画面へ移っても編集が残り、メニューに印が出る) → モデルのまとめ →
  サーバーの追加と編集 (模擬の llama-server で: モデルを取得・チェックして 1 モデル 1 行で足す・取得し直して見当たらないモデルの印・消す行を参照するまとめの警告・保存済みの鍵が新しい行に付かないための入れ直し・アンロード) →
  ダッシュボード (応答のないバックエンドが先頭・GPU・トークン。知らないハッシュもここ) → 使い方・API と ベンチマークの置き場 → 英語 → ダーク → 狭い幅 → サインアウト。
- 画面を開いたままにする 2 つ (バックエンド・モデルのまとめ) は、見えていないときも DOM に残る (`hidden`)。台本の選択子は `#bundle-0-id` のように id で絞る。ボタンは `byText` が見えているものだけを探す。
- 撮った画像は `outDir` (既定 `e2e/out/`、git の外) に暗い・明るい・狭い幅で書く。比べ終えたら消す。
- 落ちたら終了コード 1。

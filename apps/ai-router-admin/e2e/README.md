# 管理画面の台本 (e2e)

本物の AI-Router を一時のデータ置き場で起動し、ビルドした管理画面を本物のブラウザ (headless Chrome) で動かして確かめる道具。
`apps/frontend-web/e2e/lib.mjs` の Chrome の操作を借りる。要るのは Node 22 と `google-chrome`、ビルドした `ai_router` と `dist/`。
模擬の API は使わない。管理 API の答えを、画面が正しく描き、正しく送ることを見る。

```sh
cd apps/backend-rs && cargo build -p ai-router            # target/debug/ai_router
cd apps/ai-router-admin && XDG_CACHE_HOME=/tmp/aradmin-cache node_modules/.bin/vite build --configLoader runner
node e2e/checks.mjs ../backend-rs/target/debug/ai_router [outDir]
```

- 台本: サインイン (違うトークン・管理でないトークンは断る) → トークンを作る・秘密を 1 度だけ見せる・使える・方針を直す・取り消す →
  エンドポイントの表 (鍵は出ない・鍵を変えずに保存すると鍵が残る・鍵を消す・行を足す) → 束 → 順番待ち → 英語。
- 撮った画像は `outDir` (既定 `e2e/out/`、git の外) に暗い・明るい・狭い幅で書く。比べ終えたら消す。
- 落ちたら終了コード 1。

# 中継の経路の表を 1 つにした (AR-27、2026-10-30)

方針 [architecture-review-leftovers-2026-10-30.md](../plan/open/architecture-review-leftovers-2026-10-30.md) の AR-27。調査は [architecture-review-remaining-2026-10-26.md](../research/open/architecture-review-remaining-2026-10-26.md) の同じ節。

## 何を変えたか

- **経路の表は `deploy/proxy-routes.json` の 1 つ。** 1 行に パス・行き先 (`backend` か `collabora`)・本文の上限・WebSocket か・Vite が足すヘッダ (`forward`)・Vite が中継しないか (`dev: false` と理由)。順番にも意味がある (先に当たった行が勝つので、`/browser/dist/cool.html` は `/browser` より前)。
  - Caddy: `setup/container/80-caddy.sh` の `caddy_proxy_routes` が表を読み、`caddy_proxy_handle` が 1 行ずつ handle にする。前の `CADDY_PROXY_ROUTES` の配列は消した。束ねたインストーラは `PROXY_ROUTES_MANIFEST` を木の `deploy/` から読む (`setup/bundle-container.sh`。`ai-services.json` と同じ作り)。
  - Vite: `apps/frontend-web/vite.proxy.ts` の `buildProxy` が同じ表から `server.proxy` を作る。`vite.config.ts` には経路が 1 つも残っていない。ヘッダを足す処理は `forward` の値ごとに 1 つずつ (前の書き方と同じ挙動)。
  - 経路ごとの Caddy だけの扱い (初回セットアップはサーバーの上からだけ・共有のアップロードだけ本文の上限の外・`cool.html` は Caddy の転送ヘッダのまま) は `caddy_proxy_handle` の case に残した。表の外の `/share` は本番だけ (表の `$comment` に書いた)。
- **Vite の既定のバックエンドの口が `FS_API_PORT` に従う。** `INTERNAL_BACKEND_URL` が無ければ `http://127.0.0.1:${FS_API_PORT || 3000}`。dev の `rag-frontend-dev.service` に `Environment=FS_API_PORT=…` を足した (`setup/container/95-units.sh`)。
- **`scripts/check-proxy-routes.sh` は、2 つの表の突き合わせが要らなくなったので、その部分を消し、残りを `scripts/check-collabora-gate.sh` にした。** 残りは Collabora の許可表・外す表・coolwsd の `net.post_allow`/`lok_allow`・Collabora のネットワークの出口の検査で、これは経路の突き合わせとは別の約束。Collabora の経路の一覧は表から読む。CI の段と README を合わせた。

## 番人

- Rust `setup_script::tests::caddy_proxies_the_rows_of_the_one_route_table`: 描いた Caddyfile (本番と dev) が、表の全部の行を、書いた順で、行の本文の上限つきで持つ。セットアップに `CADDY_PROXY_ROUTES` が戻ったら落ちる。
- 同 `the_dev_frontend_does_not_run_the_tree_as_root` に `FS_API_PORT` の行を足した。
- vitest `src/lib/api/__tests__/proxyRoutes.contract.test.ts`: 行のパスが重ならず、前の行に隠れない・`dev: false` に理由がある・Vite の表が表の行と同じ順で同じ行き先 (WebSocket も) になる・`vite.config.ts` に自前の経路が無い・`FS_API_PORT` を読む。
- `collabora_handles()` (本物の Caddy に通す試験の下ごしらえ) も、表から作るようにした。

## 確かめ方

- 描いた Caddyfile を前 (着手時の HEAD の `git archive`) と後で比べた: 本番も `--dev` も `diff -r` が空 (`./async-setup.sh render <dir> [--dev]`)。
- `cargo test -p rag-core --lib setup_script`: 30 件が通る。
- `vitest run --configLoader runner src/lib/api/__tests__/proxyRoutes.contract.test.ts`: 5 件が通る。`tsc -p tsconfig.app.json --noEmit`・`eslint` (vite.proxy.ts・vite.config.ts・新しい試験) は指摘なし。
- Vite の設定を実際に読み込んで (`resolveConfig`、`FS_API_PORT=3456`) 11 経路・行き先 `127.0.0.1:3456` と Collabora の 28080、`/api/wopi` が入らないことを見た。
- `scripts/check-collabora-gate.sh` が全部 OK。`bash -n` と束ねたインストーラの構文検査が通る。

## 残ったこと

- Vite は Caddy のように `X-Forwarded-*` を全部のバックエンドの経路に付けない (`google-drive` と Collabora だけ)。前と同じにした。全部に付けると dev の送信元の扱いが変わる。
- `check-shell.sh` のホストでの出力は、触っていない `ai_gateway_caddy_block` の 3 件 (SC2178 ほか) を前から出している。

# 依存の監査と版上げ・Caddy の遮断の確かめ (2026-11-24)

セキュリティの残りの関門-1 と関門-2 ([ai-router-security-fixes-remaining-2026-11-02.md](../plan/done/ai-router-security-fixes-remaining-2026-11-02.md))。事実の一覧は [open-docs-review-2026-11-24.md](../research/done/open-docs-review-2026-11-24.md)。

## 変えたもの

- `apps/backend-rs/Cargo.lock`: 同じ major の中で版を上げた (`cargo update -p`)。
  - quinn-proto 0.11.17 → 0.11.19
  - quinn-udp 0.5.14 → 0.5.16
  - rustls 0.23.45 → 0.23.46
  - rustls-webpki 0.103.15 → 0.103.17
  - url 2.5.8 → 2.5.9 (と form_urlencoded 1.2.3)
  - webpki-roots 1.0.7 → 1.0.12
  - 使われなくなった windows-sys 0.60 の系統が抜けた。
- `apps/backend-rs/router/Cargo.toml`: `rusqlite` を 0.31.0 から 0.41.0 に上げた。0.41 は、`libsqlite3-sys` が直った版 (0.39 以上) になる最小の版。
  - 同梱の SQLite は 0.39.1 の版になる。hashlink は 0.9 から 0.12 に、ahash と hashbrown 0.14 は foldhash に替わった。
  - wasm の時だけ使う `sqlite-wasm-rs`・`rsqlite-vfs` は、ロックに載るがビルドされない。
  - router のソースは変えずにビルドが通った。
  - `rusqlite` を使うのは router だけで、RAG-System へ渡す crate の tarball (contract・router/client・llm-wire) には入らない。呼び手の取り込みは変わらない。

## 残したもの

- `pnpm audit --prod` の moderate 1 件: i18next 25.10.10 (deepExtend の DoS。管理画面 `apps/ai-router-admin` が読む)。
  - 関門の `--audit-level high` の下で、直すには 26.x への major の版上げが要る。
  - 今の画面を変えないために残した。
- `cargo audit` の警告 (脆弱性ではない): `users` (unmaintained・unsound)・`anyhow` と `tokio` の unsound・`chrono`・`spin` (yanked)。
  - `apps/backend-rs/.cargo/audit.toml` の許可を含む 6 件 (`allowed warnings`)。

## Caddy (関門-2・絞り-1)

- **遮断**: dev (`ai-router-dev`・Caddy 2.11.9) は `AI_ROUTER_ADMIN_PUBLIC=true` の形で、Caddyfile に遮断が無い。
  - そこで `80-caddy.sh` と同じ照合 (`@admin path /ui /ui/* /admin /admin/*` → 404) の仮の口を `:28999` に立てた。
  - パスの崩し 13 通り (`//`・`..`・`/./`・`%61dmin`・`%75i`・`%2F`・大文字) が全部 404 で、`/v1/models` は 200。
  - 仮の口と設定は消した。
- **`request_body` の 2 GB**: 描いた Caddyfile にあることを見た。2 GB は送っていない。
- **`read_header`**: 頭を途中まで送って黙る接続は、60.0 秒で切られた (Caddy の既定)。書き足さない。

## 確かめたこと

- `cargo audit`: 脆弱性 14 件から 0 件。
- `cargo test --workspace --locked`: 16 の試験の束で 1047 件が通った。失敗は 0。
- `scripts/check-pack-crates.sh`: OK。
  - `/tmp` (tmpfs) が利用者の容量の上限に当たったため、`TMPDIR` をホームの下に替えて流した。
- dev へは入れていない (ロックの版上げだけ)。次に dev を入れ替えるときに入る。

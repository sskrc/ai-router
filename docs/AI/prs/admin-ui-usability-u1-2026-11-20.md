# 管理画面の作り直し U1: ベータを消す・ナビ・言葉 (2026-11-20)

方針: [admin-ui-usability-2026-11-20.md](../plan/done/admin-ui-usability-2026-11-20.md) の段 U1 (J1・J2・J8)。

## 変えたこと

- **ベータを消した (J1)。** `apps/ai-router-admin-beta` を削除。Rust は `admin_ui_beta_dir` (設定・検査・試験用の既定値) と `/beta/` の配信 (`admin_ui::beta_routes`・その試験・`server.rs` のつなぎ) だけを消した。Caddy の `@admin` から `/beta` を外し、`pnpm-lock.yaml` からベータの項を消した。`admin_ui_beta_dir` を書いた設定は、`deny_unknown_fields` のため読み込みで断られる (どの設定にも書かれていないことを確かめた)。
- **ナビ (J2)。** 主 3 つ (いまの様子・モデル・アクセストークン) と、下に小さく道具 (ベンチマーク・API の使い方)。タブの名前は `status`・`models`・`tokens`・`benchmark`・`docs`。旧 `#/dashboard`・`#/endpoints`・`#/bundles` は最初の画面に落ちる。「モデルのまとめ」は独立の画面をやめ、モデルの画面の下に置いた (U3 で行にする)。「記録」は U4 で足す。
- **言葉 (J8)。** `ja.json`・`en.json` の画面の文から、バックエンド・エンジン・利用ルール・窓・許可 (バックグラウンド処理の許可)・permit・usage rules を無くし、サーバー・権限・利用の上限に揃えた。`locales.test.ts` に旧語の番人を足した。API の名前 (`window`・`/v1/windows`) はコードと用語集の API の列に残る。

## 残り

U2 以降で、画面の中身を作り直す。この段は中身 (いまの様子・サーバーの表) を替えていない。

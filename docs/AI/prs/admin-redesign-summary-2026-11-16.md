# 管理画面の作り直し・ベンチマーク・複数モデル・API 文書の全体のまとめ

2026-11-16。方針は [admin-redesign-benchmark-multimodel-2026-11-16.md](../plan/open/admin-redesign-benchmark-multimodel-2026-11-16.md)。各段の記録:

- R1 [admin-models-discover-unload-2026-11-16.md](admin-models-discover-unload-2026-11-16.md): モデル一覧の取得・アンロード・思考の欄
- R2 [benchmarks-2026-11-16.md](benchmarks-2026-11-16.md): ベンチマーク
- R3 [admin-docs-route-2026-11-16.md](admin-docs-route-2026-11-16.md): `/admin/docs`
- R4 [backend-contract-followup-2026-11-16.md](backend-contract-followup-2026-11-16.md): 自作バックエンドの調査から出た追従
- 文書 [api-docs-2026-11-16.md](api-docs-2026-11-16.md)・[backend-specs-docs-2026-11-16.md](backend-specs-docs-2026-11-16.md)
- 画面 [U1](admin-redesign-u1-2026-11-16.md)・[U2](admin-redesign-u2-2026-11-16.md)・[U3](admin-redesign-u3-2026-11-16.md)・[U4](admin-redesign-u4-2026-11-16.md)

## 自作バックエンドの PR (未マージ。各リポジトリのブランチ `ai-router-contract`)

tts-wrapper #1・HyperFlow-H3-Flash-V100 #1・QwenImage2.1-V100 #1 (`GET /api/ai/image` を追加済み)・YuE2-V100 #1。差分表は `docs/AI/research/open/*-contract-gap-2026-11-15.md`。

## 見られなかったこと

- 実機 (Strata・本物の llama-server・自作 4 つの実推論・実際のモデルでのベンチマーク) と、画面の目視 (ダーク/ライト・英語・狭い幅)。
- 見つけたこと: router は新しい id の行に保存済みの鍵を引き継がない (画面は「入れ直してください」を出して保存を止める)。音楽の `400 invalid_score` を呼び手のジョブの code にする経路が無い (持ち越し)。

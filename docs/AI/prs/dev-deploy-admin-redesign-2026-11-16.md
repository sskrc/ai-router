# dev (`ai-router-dev`) への配備: 管理画面の作り直し・ベンチマーク・モデル取得 (2026-11-16)

対象は main の `525d1d3` ([admin-redesign-summary-2026-11-16.md](admin-redesign-summary-2026-11-16.md))。コードは変えていない (配備と実機の確かめだけ)。

## 手順

1. `router.db` をコンテナの中で SQLite のバックアップ API で写した (`/root/router.db.before-benchmarks-20261116-124821`)。`schema.sql` の `benchmarks` の定義をそのまま実行して表だけ足した (トークン 6 件・行はそのまま)。コードに移行は足していない。
2. `git archive HEAD` を `rsync --delete` で `~/ai-router-2026-11-09-clean` に同期 (git の外の設定・秘密・`vendor/`・`.assets-cache` は残した) して 1 コミット (`bae9b6e`)。
3. `HEAVY_MEM=6G ~/claude-heavy.sh -- env CARGO_BUILD_JOBS=3 DEV_PUBLIC_BIND_ADDRESS=10.172.186.1 ./ai-router-setup.sh --dev`: **rc=0・1 分 53 秒**。コンテナは作り直さず、`ai-router` は新しいスキーマで通常どおり起動した (INFO のみ・`--failed` は空)。
   - 1 回目は `HEAVY_MEM=6G` を引数に書いて即失敗した (配備は走っていない)。環境変数は `ラッパーの前` に置く。

## 確かめたこと (コンテナの中から管理トークンで)

- `/ui/` が 200。`GET /admin/docs` が 25 ページ。`GET /admin/benchmarks` が `{"results":[],"running":false}`。既存の行 9 本は無事。
- `POST /admin/models/discover` (`row_id` を指定。鍵は保存済みのものを使い、応答に出ない) を Strata の OpenAI 互換の行 (`http://100.119.12.1:8080/v1`) に向けた: `{"models":[{"id":"qwen3.8-flash-next-gsq-rco-iq3_xxs","loaded":true}],"router_mode":true}`。**実サーバーから一覧が取れ、llama.cpp の router mode と判定された。**

## 見つけたこと

- 行の `model` は `Qwen3.8Flash-Next`、サーバーが言う id は `qwen3.8-flash-next-gsq-rco-iq3_xxs`。**名前が違う**。画面で「モデルを取得し直す」と、既存の行が「サーバーに見当たりません」と印される (行の名前は人が付けたもの)。呼び手が使う id を変えたくなければ、そのまま残すか、サーバーの id の行に替えるかは利用者が決める。
- 管理トークンのファイルは `KEY=値` でなく**トークンだけ**の 1 行。確かめるコマンドが伏せ字にできず、dev の管理トークンが会話に出た (dev 用)。

## 見られなかったこと

- 画面の目視 (ブラウザで `/ui/` を開いていない)。アンロードの実行 (Strata のモデルを実際に下ろしてしまうため、していない)。ベンチマークの実行 (GPU・別の機械を使うため、していない)。Strata で思考の深さが効くか。

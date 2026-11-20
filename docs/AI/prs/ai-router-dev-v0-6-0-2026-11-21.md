# ai-router-dev を v0.6.0 に入れ替えた (2026-11-21)

方針: [router-holds-no-files-2026-11-20.md](../plan/done/router-holds-no-files-2026-11-20.md) の R2、[admin-ui-usability-2026-11-20.md](../plan/done/admin-ui-usability-2026-11-20.md) の D。RAG-System が v0.6.0 を取り込んだあとの入れ替え。コードは変えていない (文書だけ)。

## したこと

- 入れ方は今までどおり、ホストの `./ai-router-setup.sh --dev` (コンテナ `ai-router-dev` を使い回し、リポジトリを `/opt/ai-router` にマウントして `ai-dev-build` がビルド)。流した木は `v0.6.0` のタグから文書だけが違う `main` (`fb2e6da`)。サーバーの版は `0.6.0`。
- `router.db` は先に止めて退避した (コンテナの `/srv/ai-data/backup-v0.5-2026-11-21/`: `router.db` の写し・古い `files/`・`model-sizes.json`)。古い `files/` と `router.db` は消し、v0.6.0 のスキーマで作り直させた (互換のコードは無い)。
- 設定 `ai-router.toml` は生成物で、もう `[files]` を持たない。直すキーは無かった (`ai-router-dev.toml` にも無い)。
- 写したもの: 前の DB の `endpoints` (行 25 本。ローカルの 7 本は同じ id なので前の本文に置き換え、`separator` の `allowed_models` と埋め込みの鍵を保つ。残りの 18 本を足した。新しい DB が足す `ollama` の行はそのまま)・`bundles` 3 本・`benchmarks` 22 行 (行が残るものだけ)。GPU グループは行の `group` に入っているので一緒に写った。`files`・`blobs`・`files_held`・`jobs` は写していない。
- トークンは作り直した (インストーラが `AI_ROUTER_APP_TOKENS` から作る): `rag-system` (app: `jobs`・`memo` とも true)・`rag-index` (index: 両方 false)・`admin`。古いトークンは DB ごと無い。
- 前の DB にあって作り直していないもの: `ai-chat-dev` (廃止予定)・`市瀬`・`FullDuplex`・`vc-scribe`・`DeepSeekハーネス`・`dev-admin-20261115`。持ち主に値を渡せないので作っていない。要るなら管理画面の「アクセストークン」で作る。
- 新しい値の置き場 (値はこの文書にも報告にも書かない): `rag-system-dev`・`rag-system-demo` の `/etc/rag-system/backend.env` の `AI_ROUTER_TOKEN` (`rag-system`)・`AI_ROUTER_WORKER_TOKEN` (`rag-index`)、`/srv/rag-data/system/system_config.db` の `settings` の同名の 2 行、ホストの `rag-dev.toml`・`rag-demo.toml` (git の外) の同じ 2 キー。DB の行が先に効くので DB も書いた。RAG-System のバックエンドとインデックスのワーカーは値をメモリに持つので、2 つのコンテナで `rag-backend`・`rag-index-worker` を再起動した (バイナリは替えていない: C13)。

## 確かめたこと

- `GET /v1/capabilities` (`rag-system` のトークン): `router.version` が `0.6.0`、`token` に `jobs: true`・`memo: true`、14 の種類・22 行がすべて `up`。
- `GET /admin/gpus`・`/admin/activity`・`/admin/tokens` が 200 (`/admin/tokens` は `last_used_at` を持つ)。再起動のあと、デモの側 (`10.172.186.161`) から `refused_token` が止まった。
- 管理画面 (`/ui/`) を headless Chrome で開いた。デスクトップ (1440px) と 390px 幅の「いまの様子」「モデル」「アクセストークン」「記録」。横にあふれない (`scrollWidth` = `clientWidth`)。確認に作った管理トークンは取り消した。

## 画面で見たこと

- 崩れは無い。VRAM が分からない GPU は「大きさと使用量は不明」と書かれ、0 にはなっていない。載っているモデルの大きさも「大きさは不明」。
- ローカルの GPU グループ `gpu1` だけが「VRAM 0 KiB / 12 GiB 使用」と棒を出す。これは設定した枠の量 (測ったものではない) に対する管理の数で、「不明」ではないが、何も載っていないので 0 は合っている。
- 管理用のトークンの行に「モデル: 0 件」が出る。管理用はモデルを呼ばないので意味は無いが、害は無い (直さない)。
- 「記録」は空 (再起動で消えるメモリの輪で、モデルの要求がまだ来ていない)。

## 見られないこと

- 取る側の実際の呼び出し: `rag-system-dev`・`rag-system-demo` のバイナリが古く (C13 で替える)、v0.6.0 と話せない呼び出しがある見込み。
- 実エンジンの音・画像・ジョブの通し。

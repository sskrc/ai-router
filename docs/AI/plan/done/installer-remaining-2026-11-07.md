# AI-Router のインストーラ: 残り (2026-11-07)

> **2026-11-24: 閉じた。I-1〜I-4・I-6 は未確認のまま、行わない。** インストーラは `--dev` で dev に繰り返し流していて (v0.6.0〜v0.7.1・11-22 の入れ替え)、本番の形・arm64・`apply-config` を試す予定は無い。I-4 は、RAG-System が Release の crate の tarball を取る形に替わり、v0.7.0 を取り込んだ (dialogue-haru-2026-11-21.md) が、`tokens --env` の値で `/v1/capabilities` を呼ぶ往復そのものの記録は無い。I-6 の画面は 11-20・11-22 に作り直し、確かめたことはそれぞれの記録が持つ。調べた事実は open-docs-review-2026-11-24.md。

[installer-2026-11-07.md](../../prs/installer-2026-11-07.md) の「確かめたこと」で**済**と書けなかったもの。✅ は、実機 (`ai-router-dev`) か試験で確かめて通ったものだけに付ける。

2026-11-15 に確かめた: I-1〜I-4 は**まだ未**。この日までの配備の記録 ([dev-redeploy-after-cleanup-2026-11-15.md](../../prs/dev-redeploy-after-cleanup-2026-11-15.md)・[interrupted-start-quiet-2026-11-15.md](../../prs/interrupted-start-quiet-2026-11-15.md) ほか) は `ai-router-setup.sh --dev` だけを流していて、本番の形・arm64 の記録は無い。`apply-config` は dev で流したかもしれないが、「読み手のユニットだけが再起動する」ことを見た記録は見つけていない。I-4 の「RAG-System 側が Release の crate の tarball を読む形に切り替えたあと」が満たされているかは、この日は確かめていない。

(元の写しの文書 [ai-router-remaining-2026-11-02.md](../done/ai-router-remaining-2026-11-02.md) の C5-実機 の行 (dev のセットアップの全体・管理画面を実ブラウザで開く) も、ここが持つ。管理画面を実ブラウザで開く確認は I-6 とした。)

| 番号 | 内容 | 状態 |
| --- | --- | --- |
| I-1 | 本番の形 (`./ai-router-setup.sh`、`--dev` なし) をコンテナ `ai-router` で通す。dev との違いは、木が `git ls-files` の tar で入ることと、ビルドが root で `/opt/ai-router` の中で走ること | 行わない (2026-11-24。冒頭の注) |
| I-2 | `apply-config` を実機で流す (設定を変えて、読み手のユニットだけが再起動する) | 行わない (2026-11-24。冒頭の注) |
| I-3 | arm64 の確かめ (qemu か実機)。束の選びは試験済みだが、インストーラは x86_64 でしか流していない | 行わない (2026-11-24。冒頭の注) |
| I-4 | RAG-System 側が Release の crate の tarball を読む形に切り替えたあと、RAG-System のコンテナから `tokens --env` の値で `/v1/capabilities` を呼ぶ往復 | 行わない (2026-11-24。冒頭の注) |
| I-5 | Docker の無い `run_code`。[turns] code_sandbox を使いたい人のために、Docker を入れる任意のスイッチ (`INSTALL_DOCKER`) を足すか決める | 決めた (11-07): run_code はチャットサーバーへ移り、ai-chat のインストーラが Docker と gVisor を入れてイメージを作る (既定で入れる)。[chat-product-split-2026-11-07.md](../done/chat-product-split-2026-11-07.md) の §5 と段 I1・K1・K2 |
| I-6 | 管理画面 (`/ui/`・`/admin/`) を dev の実ブラウザで開いて、設定・モデルの表・arbiter の画面を操作する (画面の台本 (模擬の API) は通っている。実の API・実の Caddy を通した確認は未) | 行わない (2026-11-24。冒頭の注) |

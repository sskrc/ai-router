# AI-Router のインストーラ: 残り (2026-11-07)

[installer-2026-11-07.md](../../prs/installer-2026-11-07.md) の「確かめたこと」で**済**と書けなかったもの。✅ は、実機 (`ai-router-dev`) か試験で確かめて通ったものだけに付ける。

| 番号 | 内容 | 状態 |
| --- | --- | --- |
| I-1 | 本番の形 (`./ai-router-setup.sh`、`--dev` なし) をコンテナ `ai-router` で通す。dev との違いは、木が `git ls-files` の tar で入ることと、ビルドが root で `/opt/ai-router` の中で走ること | 未 |
| I-2 | `apply-config` を実機で流す (設定を変えて、読み手のユニットだけが再起動する) | 未 |
| I-3 | arm64 の確かめ (qemu か実機)。束の選びは試験済みだが、インストーラは x86_64 でしか流していない | 未 |
| I-4 | RAG-System 側が Release の crate の tarball を読む形に切り替えたあと、RAG-System のコンテナから `tokens --env` の値で `/v1/capabilities` を呼ぶ往復 | 未 |
| I-5 | Docker の無い `run_code`。[turns] code_sandbox を使いたい人のために、Docker を入れる任意のスイッチ (`INSTALL_DOCKER`) を足すか決める | 決めた (11-07): run_code はチャットサーバーへ移り、ai-chat のインストーラが Docker と gVisor を入れてイメージを作る (既定で入れる)。[chat-product-split-2026-11-07.md](../done/chat-product-split-2026-11-07.md) の §5 と段 I1・K1・K2 |

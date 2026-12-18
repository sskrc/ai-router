# AGENTS.md

このリポジトリで作業する AI エージェントの規約は [CLAUDE.md](CLAUDE.md) にある (Claude 以外のエージェントも同じものに従う)。規約はそちらだけに書き、ここには写さない。

**このリポジトリは公開 (public) である。** commit・push・Issue に、秘密・個人の情報・内部のアドレスやホスト名・直していない弱点の詳細を書かない (CLAUDE.md の「このリポジトリは公開 (public) である」)。

とくに次の 2 つは、指示を待たずに毎回行う:

1. 実装と試験が済んだら、`docs/AI/` の記録と一緒に commit して push する (CLAUDE.md の「コミット」)。
2. コードを変えたら、push のあと、動いている AI-Router (LXD コンテナ `ai-router-dev`) をビルドし直して再起動し、`/healthz` を確かめる (CLAUDE.md の「動いているものを最新にする」)。

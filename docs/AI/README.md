# docs/AI

AI エージェントとの作業記録。運用規約はリポジトリ直下の [CLAUDE.md](../../CLAUDE.md) にある。

| フォルダ | 中身 |
| --- | --- |
| [research/open/](research/open/) | 調査結果。まだ直していない |
| [research/done/](research/done/) | 調査結果。出た修正が全部入った (または、その話を行わないと決めた) |
| [plan/open/](plan/open/) | 修正方針。着手前または途中 |
| [plan/done/](plan/done/) | 修正方針。進捗表が全部 ✅ (または、行わないと決めた) |
| [prs/](prs/) | 修正内容。実装後に書く。移動しない |

## 元のリポジトリからの写し

2026-11-02 に RAG-System から分けたとき、このリポジトリのコードの注釈と文書が名指す記録 (`ai-router*` を全部と、注釈が指すもの) を、同じ場所に写した。一覧は [imported-from-rag-system.txt](imported-from-rag-system.txt)。

- 写しは分けた時点のもので、元のリポジトリの記録は別に変わる。**生きている残りの項目** (`plan/open/ai-router-remaining-2026-11-02.md` の D2 以外の行、`plan/open/ai-router-security-fixes-remaining-2026-11-02.md`、`research/open/ai-router-security-review-remaining-2026-11-02.md`) は、元のリポジトリの記録が正で、移すときにここへ動かす。
- 写しの中のリンクは、元のリポジトリにあって、ここには無いものを指すことがある。`scripts/check-doc-links.py` は写しを読まない。
- 分けた経緯: [repo-split-2026-11-02.md](prs/repo-split-2026-11-02.md)。

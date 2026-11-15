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

2026-11-02 に RAG-System から分けたとき、このリポジトリのコードの注釈と文書が名指す記録 (`ai-router*` を全部と、注釈が指すもの) を、同じ場所に写した。一覧は [imported-from-origin.txt](imported-from-origin.txt)。

- 写しは分けた時点のもので、元のリポジトリの記録は別に変わる。**生きている残りの項目** (`plan/open/ai-router-remaining-2026-11-02.md` の D2 以外の行、`plan/open/ai-router-security-fixes-remaining-2026-11-02.md`、`research/open/ai-router-security-review-remaining-2026-11-02.md`) は、元のリポジトリの記録が正で、移すときにここへ動かす。
- 写しの中のリンクは、元のリポジトリにあって、ここには無いものを指すことがある。`scripts/check-doc-links.py` は写しを読まない。
- 分けた経緯: [repo-split-2026-11-02.md](prs/repo-split-2026-11-02.md)。

## いま `open/` にあるもの (2026-11-15)

| 文書 | 何が残っているか |
| --- | --- |
| [plan/open/chat-product-split-remaining-2026-11-15.md](plan/open/chat-product-split-remaining-2026-11-15.md) | チャットを分ける方針の残り。V1 (両方のプロダクトの安全の最終再点検) だけ。利用者の指示で自動では実行しない。済んだ分は [plan/done/chat-product-split-2026-11-07.md](plan/done/chat-product-split-2026-11-07.md) |
| [plan/open/ai-chat-split-prompts-2026-11-07.md](plan/open/ai-chat-split-prompts-2026-11-07.md) | 上の方針の段を子に渡すプロンプトの束。T-V1 が残っているので open |
| [plan/open/ai-router-rag-remnants-remaining-2026-11-15.md](plan/open/ai-router-rag-remnants-remaining-2026-11-15.md) | AI-Router から RAG-System の名残を取る方針の残り (RN13: RN3 で残した持ち越し 12 項目)。済んだ分は [plan/done/ai-router-rag-remnants-2026-11-07.md](plan/done/ai-router-rag-remnants-2026-11-07.md)。元の調査 [research/open/rag-system-remnants-2026-11-07.md](research/open/rag-system-remnants-2026-11-07.md) も、この残りが済むまで open |
| [plan/open/installer-remaining-2026-11-07.md](plan/open/installer-remaining-2026-11-07.md) | インストーラの実機の確かめ (I-1〜I-4。本番の形・`apply-config`・arm64・RAG-System からの往復)。どれも未 |
| [plan/open/ai-router-remaining-2026-11-02.md](plan/open/ai-router-remaining-2026-11-02.md)・[plan/open/ai-router-security-fixes-remaining-2026-11-02.md](plan/open/ai-router-security-fixes-remaining-2026-11-02.md)・[research/open/ai-router-security-review-remaining-2026-11-02.md](research/open/ai-router-security-review-remaining-2026-11-02.md)・[research/open/ai-router-split-coupling-2026-11-02.md](research/open/ai-router-split-coupling-2026-11-02.md) | 元のリポジトリ (RAG-System) の同じ名前の文書の写し。生きている正は RAG-System の側 (上の「元のリポジトリからの写し」) |
| [plan/open/security-leftovers-fixes-2026-10-30.md](plan/done/security-leftovers-fixes-2026-10-30.md)・[plan/open/yue2-music-backends-2026-10-29.md](plan/open/yue2-music-backends-2026-10-29.md)・[research/open/yue2-capabilities-2026-10-29.md](research/open/yue2-capabilities-2026-10-29.md) | 同じく RAG-System の文書の写し (コードのコメントが名指すため写してある)。生きている正は RAG-System の側 |

2026-11-15 に、全部 ✅ になった次を `done/` へ移した: 方針 `ai-router-web-search-2026-11-07.md`・`embedding-not-resident-2026-11-15.md`・`new-backends-2026-11-15.md`、方針 `security-leftovers-fixes-2026-10-30.md` (RAG-System の文書の写し。RAG-System の側も同じ日に done/ へ)、調査 `web-search-for-callers-2026-11-07.md`・`embedding-not-resident-2026-11-15.md`・`new-backends-2026-11-15.md`・`code-sandbox-oss-2026-11-07.md`・`gvisor-in-lxd-2026-11-07.md`・`harness-placement-2026-11-07.md`。一部だけ済んだ `chat-product-split-2026-11-07.md` と `ai-router-rag-remnants-2026-11-07.md` は、済んだ分を元の名前のまま `done/` に、残りを `-remaining-2026-11-15.md` として `open/` に分けた。記録: [prs/docs-cleanup-v2-2026-11-15.md](prs/docs-cleanup-v2-2026-11-15.md)。

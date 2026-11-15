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

2026-11-02 に RAG-System から分けたとき、このリポジトリのコードの注釈と文書が名指す記録 (`ai-router*` を全部と、注釈が指すもの) を、同じ場所に写した。一覧は [imported-from-origin.txt](imported-from-origin.txt) (2026-11-15 に、`done/` へ移した写しのパスを直した)。

- 写しは分けた時点のもので、元のリポジトリの記録は別に変わる。**2026-11-15 に今の AI-Router の事実で見直し**、次の 3 つは AI-Router の側の写しとして `done/` に移した: 方針 `ai-router-remaining-2026-11-02.md` (D2 の AI-Router の側は済。行ごとの行き先は文書の冒頭の表)・方針 `yue2-music-backends-2026-10-29.md` (B1〜B10 が ✅。B0・B11 は `yue2-music-backends-remaining-2026-11-15.md`)・調査 `ai-router-split-coupling-2026-11-02.md`。RAG-System 側の同名の文書は別に変わるので、ここからは動かしていない。
- 写しの中のリンクは、元のリポジトリにあって、ここには無いものを指すことがある。`scripts/check-doc-links.py` は写しを読まない。
- 分けた経緯: [repo-split-2026-11-02.md](prs/repo-split-2026-11-02.md)。

## いま `open/` にあるもの (2026-11-15)

テーマごとの plan。番号の常設表は置かない。利用者の許可・指示が要るものは各文書の「利用者にしかできないこと」「決め」に書いてある。

| 文書 | 何が残っているか |
| --- | --- |
| [plan/open/chat-product-split-remaining-2026-11-15.md](plan/open/chat-product-split-remaining-2026-11-15.md) | チャットを分ける方針の残り。V1 (両方のプロダクトの安全の最終再点検。A3 の D-Bus の穴・RS5 の残り・パーサほか) だけ。**利用者の指示で自動では実行しない** (頼まれたら Opus で)。済んだ分は [plan/done/chat-product-split-2026-11-07.md](plan/done/chat-product-split-2026-11-07.md) |
| [plan/open/ai-chat-split-prompts-2026-11-07.md](plan/open/ai-chat-split-prompts-2026-11-07.md) | 上の方針の段を子に渡すプロンプトの束。T-V1 が残っているので open |
| [plan/open/ai-router-release-v0-6-0-2026-11-15.md](plan/open/ai-router-release-v0-6-0-2026-11-15.md) | v0.5.0 のあとの 43 コミットを Release にするか (RL1 は**利用者の許可**が要る)。呼び手への影響の見込みを書いた |
| [plan/open/unit-start-stop-sigterm-2026-11-15.md](plan/open/unit-start-stop-sigterm-2026-11-15.md) | 起動の直後の停止の残り 2 件 (`ExecStartPre` の `nft` が殺される・最初の数 ms の止めが 90 秒かかる)。優先度は低い |
| [plan/open/ai-router-remaining-2026-11-15.md](plan/open/ai-router-remaining-2026-11-15.md) | 実機で見られなかったこと (RM1〜RM10)・環境の事実 (dev の Ollama に `gemma4:e4b` が無い)・利用者にしかできないこと (管理トークン `dev-admin-20261115` の取り消し) |
| [plan/open/ai-router-rag-remnants-remaining-2026-11-15.md](plan/open/ai-router-rag-remnants-remaining-2026-11-15.md) | RAG-System の名残の残り (RN13 の各項目の今の状態) と、残してある死んだコード・名前の候補 (RN14)。済んだ分は [plan/done/ai-router-rag-remnants-2026-11-07.md](plan/done/ai-router-rag-remnants-2026-11-07.md)。元の調査 [research/open/rag-system-remnants-2026-11-07.md](research/open/rag-system-remnants-2026-11-07.md) も、この残りが済むまで open |
| [plan/open/installer-remaining-2026-11-07.md](plan/open/installer-remaining-2026-11-07.md) | インストーラの実機の確かめ (I-1〜I-4・I-6。本番の形・`apply-config`・arm64・RAG-System からの往復・管理画面)。どれも未 |
| [plan/open/ai-router-security-fixes-remaining-2026-11-02.md](plan/open/ai-router-security-fixes-remaining-2026-11-02.md)・[research/open/ai-router-security-review-remaining-2026-11-02.md](research/open/ai-router-security-review-remaining-2026-11-02.md) | セキュリティの見直しの直しの残り。2026-11-15 に各行を今の事実で見直し、生きているのは関門-1 (`cargo audit`)・関門-2 (実機の Caddy)・関門-4 (V1)・絞り-1 (`read_header`)。チャット・MCP・RAG-System の設定の行は閉じた。RAG-System の同名の文書の写し |
| [plan/open/yue2-music-backends-remaining-2026-11-15.md](plan/open/yue2-music-backends-remaining-2026-11-15.md)・[research/open/yue2-capabilities-2026-10-29.md](research/open/yue2-capabilities-2026-10-29.md) | 音楽生成の B0 (別 PC・利用者)・B11 (本物のエンジンでの確認)。調査はこの残りが済むまで open (RAG-System の文書の写し) |

2026-11-15 の最終の整理 ([prs/final-sweep-2026-11-15.md](prs/final-sweep-2026-11-15.md)) で、上の写しのうち `ai-router-remaining-2026-11-02.md`・`yue2-music-backends-2026-10-29.md`・`ai-router-split-coupling-2026-11-02.md` を `done/` に移し、`ai-router-remaining-2026-11-15.md`・`ai-router-release-v0-6-0-2026-11-15.md`・`unit-start-stop-sigterm-2026-11-15.md`・`yue2-music-backends-remaining-2026-11-15.md` を新しく置いた。

この日の少し前 (同じ 2026-11-15)、全部 ✅ になった次を `done/` へ移した: 方針 `ai-router-web-search-2026-11-07.md`・`embedding-not-resident-2026-11-15.md`・`new-backends-2026-11-15.md`、方針 `security-leftovers-fixes-2026-10-30.md` (RAG-System の文書の写し)、調査 `web-search-for-callers-2026-11-07.md`・`embedding-not-resident-2026-11-15.md`・`new-backends-2026-11-15.md`・`code-sandbox-oss-2026-11-07.md`・`gvisor-in-lxd-2026-11-07.md`・`harness-placement-2026-11-07.md`。一部だけ済んだ `chat-product-split-2026-11-07.md` と `ai-router-rag-remnants-2026-11-07.md` は、済んだ分を元の名前のまま `done/` に、残りを `-remaining-2026-11-15.md` として `open/` に分けた。記録: [prs/docs-cleanup-v2-2026-11-15.md](prs/docs-cleanup-v2-2026-11-15.md)。

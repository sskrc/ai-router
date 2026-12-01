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

## いま `open/` にあるもの (2026-11-30)

| 文書 | 中身 |
| --- | --- |
| [plan/open/birefnet-background-removal-2026-12-01.md](plan/open/birefnet-background-removal-2026-12-01.md) | BiRefNet (画像の背景を消す) の ai-worker のモード `birefnet` と `POST /v1/images/background-removal`。B1〜B6 は入った。B7 は、dev のルーターの表に `birefnet` の行を足して通しを確かめるのが残り |
| [plan/open/trellis2-mesh-2026-11-30.md](plan/open/trellis2-mesh-2026-11-30.md) | TRELLIS.2 の系統 `trellis2` (sskrc/ai-router#22)。T1〜T6 は入った。T7 (本物のエンジンで確かめる) が残り |
| [research/open/lxd-cdi-fresh-start-2026-11-30.md](research/open/lxd-cdi-fresh-start-2026-11-30.md) | この機械で、NVIDIA の CDI の GPU を付けたコンテナが起きない (LXC が `/var/run/nvidia-container-devices` を作れない)。セットアップの GPU 無しへの戻りも、この失敗を見分けない |

2026-11-30 に、自動の監査の残り (#16〜#19) を片付け、方針 [plan/done/issue-audit-fixes-remaining-2026-11-24.md](plan/done/issue-audit-fixes-remaining-2026-11-24.md) と調査 [research/done/issue-audit-2026-11-24.md](research/done/issue-audit-2026-11-24.md) を `done/` へ移した (#16・#17・#19 は入れ、#18 は行わない)。

### 2026-11-24 の見直し (履歴)

この日の前半に、残っていた方針 9 つと調査 3 つを全部 `done/` へ移した (利用者の指示: 今の状態を正とし、要らないもの・前の決めに反するものは閉じてよい)。各文書の冒頭に、済んだこと・行わないと決めたことと理由を書いた。項目ごとの今の事実と、記録と食い違っていたことは [research/done/open-docs-review-2026-11-24.md](research/done/open-docs-review-2026-11-24.md)、閉じた記録は [prs/open-docs-close-out-2026-11-24.md](prs/open-docs-close-out-2026-11-24.md)。

| 文書 (いまは `done/`) | 閉じ方 |
| --- | --- |
| [plan/done/admin-redesign-benchmark-multimodel-2026-11-16.md](plan/done/admin-redesign-benchmark-multimodel-2026-11-16.md) | D・M を閉じた (PR 4 本は 11-16 にマージ済み・ベンチマークは dev で実行済み。アンロードと思考の深さは未確認のまま) |
| [plan/done/chat-product-split-remaining-2026-11-15.md](plan/done/chat-product-split-remaining-2026-11-15.md)・[plan/done/ai-chat-split-prompts-2026-11-07.md](plan/done/ai-chat-split-prompts-2026-11-07.md) | V1 (安全の最終再点検) は行わない。頼まれたら新しい方針を起こす。A3 の D-Bus の穴は直していない (冒頭の注) |
| [plan/done/ai-router-security-fixes-remaining-2026-11-02.md](plan/done/ai-router-security-fixes-remaining-2026-11-02.md)・[research/done/ai-router-security-review-remaining-2026-11-02.md](research/done/ai-router-security-review-remaining-2026-11-02.md) | 関門-1 (依存の監査、[prs/deps-audit-2026-11-24.md](prs/deps-audit-2026-11-24.md))・関門-2 (Caddy の遮断) を ✅。関門-4・絞り-1 は行わない |
| [plan/done/ai-router-rag-remnants-remaining-2026-11-15.md](plan/done/ai-router-rag-remnants-remaining-2026-11-15.md)・[research/done/rag-system-remnants-2026-11-07.md](research/done/rag-system-remnants-2026-11-07.md) | RN13 の残り・RN14 は行わない |
| [plan/done/ai-router-remaining-2026-11-15.md](plan/done/ai-router-remaining-2026-11-15.md)・[plan/done/installer-remaining-2026-11-07.md](plan/done/installer-remaining-2026-11-07.md) | 実機でしか見られない確かめは、未確認のまま行わない |
| [plan/done/unit-start-stop-sigterm-2026-11-15.md](plan/done/unit-start-stop-sigterm-2026-11-15.md) | SG1・SG2 は行わない |
| [plan/done/yue2-music-backends-remaining-2026-11-15.md](plan/done/yue2-music-backends-remaining-2026-11-15.md)・[research/done/music-gen-oom-2026-11-19.md](research/done/music-gen-oom-2026-11-19.md) | B0 の単体の層は済。Turbo・B11 は行わない。音楽の OOM はエンジン側で、AI-Router の側では直さない |

### 2026-11-15 の整理 (履歴)

2026-11-15 の最終の整理 ([prs/final-sweep-2026-11-15.md](prs/final-sweep-2026-11-15.md)) で、上の写しのうち `ai-router-remaining-2026-11-02.md`・`yue2-music-backends-2026-10-29.md`・`ai-router-split-coupling-2026-11-02.md` を `done/` に移し、`ai-router-remaining-2026-11-15.md`・`ai-router-release-v0-6-0-2026-11-15.md`・`unit-start-stop-sigterm-2026-11-15.md`・`yue2-music-backends-remaining-2026-11-15.md` を新しく置いた。

この日の少し前 (同じ 2026-11-15)、全部 ✅ になった次を `done/` へ移した: 方針 `ai-router-web-search-2026-11-07.md`・`embedding-not-resident-2026-11-15.md`・`new-backends-2026-11-15.md`、方針 `security-leftovers-fixes-2026-10-30.md` (RAG-System の文書の写し)、調査 `web-search-for-callers-2026-11-07.md`・`embedding-not-resident-2026-11-15.md`・`new-backends-2026-11-15.md`・`code-sandbox-oss-2026-11-07.md`・`gvisor-in-lxd-2026-11-07.md`・`harness-placement-2026-11-07.md`。一部だけ済んだ `chat-product-split-2026-11-07.md` と `ai-router-rag-remnants-2026-11-07.md` は、済んだ分を元の名前のまま `done/` に、残りを `-remaining-2026-11-15.md` として `open/` に分けた。記録: [prs/docs-cleanup-v2-2026-11-15.md](prs/docs-cleanup-v2-2026-11-15.md)。

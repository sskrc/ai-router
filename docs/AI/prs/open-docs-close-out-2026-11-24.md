# open に残っていた方針・調査を全部閉じた (2026-11-24)

利用者の指示 (2026-11-24): 今の状態を正とする。勧める形で進め、`plan`・`research` を全部 `done` にする。要らないもの・前の決めに反するものは、そのまま `done` にしてよい。

項目ごとの事実と食い違いは [open-docs-review-2026-11-24.md](../research/done/open-docs-review-2026-11-24.md) に書いた。依存の版上げと Caddy の確かめは [deps-audit-2026-11-24.md](deps-audit-2026-11-24.md) に書いた。

## 判断の筋

- **行ったもの**: 動きを変えずに守りが上がるもの (依存の版上げ) と、確かめるだけのもの (Caddy の遮断)。
- **行わないもの**: 動き・約束・ユニット・設定の名前を変えるもの。RAG-System や ai-chat のリポジトリの変更が先に要るもの。実機の場面を作らないと見られないもの。
- **V1 の扱い**: 2026-11-15 の決め (頼まれたときだけ Opus で) は変えていない。今回は回さずに閉じた。
- **✅ の付け方**: 記録か今日の確かめで裏づけられる行だけに付けた。ほかの行は「行わない」と理由を書いた。

## 閉じた文書 (open → done)

| 文書 | 扱い |
| --- | --- |
| plan `admin-redesign-benchmark-multimodel-2026-11-16.md` | D・M を閉じた。M の「未着手」を事実 (11-16 にマージ済み) に直した |
| plan `ai-chat-split-prompts-2026-11-07.md` | T-V1 は行わない |
| plan `ai-router-rag-remnants-remaining-2026-11-15.md` | RN13 の残り (⑦ 前半・⑧・⑨・⑪・⑫)・RN14a〜e は行わない。理由は冒頭の注 |
| plan `ai-router-remaining-2026-11-15.md` | RM1〜RM8 は未確認のまま行わない。環境の事実を今のものに直した |
| plan `ai-router-security-fixes-remaining-2026-11-02.md` | 関門-1・関門-2 を ✅。関門-4・絞り-1 は行わない |
| plan `chat-product-split-remaining-2026-11-15.md` | V1 は行わない。(iii) は前提が消え、(v) の D-Bus の穴は残っている (冒頭の注) |
| plan `installer-remaining-2026-11-07.md` | I-1〜I-4・I-6 は未確認のまま行わない |
| plan `unit-start-stop-sigterm-2026-11-15.md` | SG1・SG2 は行わない |
| plan `yue2-music-backends-remaining-2026-11-15.md` | B0 の単体の層は済。Turbo・B11 は行わない |
| research `ai-router-security-review-remaining-2026-11-02.md` | 実機の確かめを書いて閉じた |
| research `rag-system-remnants-2026-11-07.md` | 直しが済むか、行わないと決まったので閉じた |
| research `music-gen-oom-2026-11-19.md` | AI-Router の側では行わない (エンジン側の VRAM)。作業木にあってコミットされていなかったので、ここで入れた |

## ほかに変えたもの

- 文書を動かして切れたリンク 63 か所を `done/` に直した (`scripts/check-doc-links.py` で 0 件)。
- `docs/AI/README.md`: 「いま open/ にあるもの」を 2026-11-24 の姿 (無い) にした。前の 11-15 の段落は履歴として残した。
- `plan/open/`・`research/open/` に `.gitkeep` を置いた。空になっても README のリンク先が消えないようにするため。
- `docs/AI/imported-from-origin.txt` の、`done/` へ動いた写し 3 つのパスを直した (うち `yue2-capabilities` は前から食い違っていた)。
- `docs/api/admin-api.md`: R1 を「計画・作業中」と書いていたのを、実装済みに直した (§0 の印・§6 の見出しと前置き・6.1・6.2 の誤りの注)。形と code は変えていない。
- コードの注が無い文書を指していたのを直した (`scripts/check-code-doc-refs.py` が通るようになった)。
  - `router/src/dialogue.rs`・`router/client/src/dialogue.rs`: `docs/backends/dialogue.md` → `docs/backends/haru-server.md`。
  - `llm-wire/src/anthropic_compat.rs`: Strata の `DETAILS.md` は、このリポジトリの文書ではないと書いた。

## 残したもの (利用者に)

- A3 の D-Bus の穴 (ルーターは root で、`/run/dbus`・`/run/systemd/private` に届く)。直すなら V1 を起こすときに。
- dev の `admin-20261121` のトークンが `live`。作った覚えがなければ取り消す。
- `apps/ai-router-admin-beta/` (追跡されていない `dist/`・`node_modules/`) は消していない。
- RAG-System の同じ名前の文書 (`yue2-music-backends` ほか) は、このリポジトリからは直していない。

## 確かめたこと

- `python3 scripts/check-doc-links.py`: 0 件。
- `python3 scripts/check-code-doc-refs.py`: OK。
- コードの変更は注だけ。注を直した後に `cargo test --workspace --locked` を流し、1047 件が通った (失敗 0)。

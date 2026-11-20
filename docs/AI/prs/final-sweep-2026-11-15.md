# 最終の整理 (2026-11-15)

利用者の指示: 「このチャットで行うべきことはすべて行った。残ったものは plan に残せ。また、すでに実行した plan や research はすべて done に移動せよ」。AI-Router の `docs/AI/` を、`plan/open/` と `research/open/` の全 11 文書を 1 つずつ今のコードと記録で見て仕分けた。文書だけの変更で、コードは触っていない。

## done/ へ移した (3 件、AI-Router の側の写し)

- 方針 `ai-router-remaining-2026-11-02.md` (RAG-System の同名の文書の写し)。D2 は AI-Router の側で済んでいる ([repo-split-2026-11-02.md](repo-split-2026-11-02.md))。生きている行は、文書の冒頭の表のとおり別の plan へ (チャット・SDK・MCP は ai-chat へ移った・`Settings` の AI の行と `StoredFile` の 2 つは済・AI ノードは廃止)。
- 方針 `yue2-music-backends-2026-10-29.md` (同、写し)。B1〜B10 が ✅。B0・B11 は分けた。
- 調査 `ai-router-split-coupling-2026-11-02.md` (同、写し)。測った事実から出た修正 (D2 の段 1〜4) は入った。

RAG-System の側の同名の文書は触っていない。`imported-from-origin.txt` の 3 行のパスを `done/` に直した (写しとして `check-doc-links.py` が読まないままにするため)。`chat-product-split-2026-11-07.md`・`chat-product-split-b1-2026-11-08.md`・`chat-product-split-l1-2026-11-07.md` の移した文書へのリンクを直した。

## 分けた (1 件)

- `yue2-music-backends-2026-10-29.md` → 済んだ B1〜B10 を元の名前で `done/`、残り (B0・B11、どちらも別 PC の実エンジン) を [yue2-music-backends-remaining-2026-11-15.md](../plan/open/yue2-music-backends-remaining-2026-11-15.md) として `open/`。

## 新しく置いた plan (4 件)

- [ai-router-remaining-2026-11-15.md](../plan/open/ai-router-remaining-2026-11-15.md): 実機で見られなかったこと (E7 の 6 項目・SDK・枠の順番・本物のエンジン)・環境の事実 (dev の Ollama に `gemma4:e4b` が無い・別の機械のエンジンの確認は計画から削除)・利用者にしかできないこと (管理トークン `dev-admin-20261115` の取り消し)。
- [ai-router-release-v0-6-0-2026-11-15.md](../plan/done/ai-router-release-v0-6-0-2026-11-15.md): v0.5.0 のあとの 43 コミットを Release にするか。契約のクレートの型の差分はコメントだけ・`ai-types` の削除された型の使い手は呼び手に無い、という見込み (`rg` と差分だけ。取り込む側の `cargo check`・`tsc -b` は流していない)。切るには利用者の許可が要る。
- [unit-start-stop-sigterm-2026-11-15.md](../plan/open/unit-start-stop-sigterm-2026-11-15.md): 起動直後の SIGTERM の残り 2 件 (`ExecStartPre` の `nft` は 9 行・`TimeoutStopSec=` の案)。
- [yue2-music-backends-remaining-2026-11-15.md](../plan/open/yue2-music-backends-remaining-2026-11-15.md): 上の分けた残り。

## 既にある文書に足した・見直した

- `chat-product-split-remaining-2026-11-15.md`: V1 の観点に A3 の D-Bus の穴・RS5 の残り・パーサ・実機でまだ見ていない封じ込めを足し、「自動では実行しない (頼まれたら Opus で)」を決めの節に。
- `ai-router-rag-remnants-remaining-2026-11-15.md`: RN13 の各項目を `rg` で見て状態を書き (⑨ は `rag-index` の文字が消えている・⑧ の router の `CONVERT_FORMATS` は無い、など)、残してある死んだコード・名前の候補を RN14 として足した。RN14f (`Offered`) は、RAG-System の `ai_router.rs` が読んでいることを確かめて ✅ にした (ほかに ✅ は付けていない)。
- `ai-router-security-fixes-remaining-2026-11-02.md`・`ai-router-security-review-remaining-2026-11-02.md`: 各行を今の事実で見直した。関門-3 (AI ノードは廃止)・検査-1 (RAG-System に設定が無い) は「行わない」、RS-5 は ai-chat で済と書いた。生きているのは関門-1・関門-2・関門-4・絞り-1。
- `installer-remaining-2026-11-07.md`: I-1〜I-4 が未であることを記録で確かめ、写しの C5-実機 の行を I-6 として引き取った。

## open/ に残した文書 (11 − 3 = 8 件 + 新規 4 件)

`ai-chat-split-prompts` (T-V1)・`chat-product-split-remaining` (V1)・`ai-router-rag-remnants-remaining` (RN13・RN14)・`installer-remaining` (I-1〜I-4・I-6)・`ai-router-security-fixes-remaining` (関門-1・2・4・絞り-1)・調査 `ai-router-security-review-remaining` (同じ未確認)・調査 `rag-system-remnants` (RN13 が済むまで)・調査 `yue2-capabilities` (B11 が済むまで)。

## 確かめて閉じていたこと

- `new-backends-2026-11-15.md` は、方針 (`done/`) も調査 (`done/`) も、本文の先頭に「実エンジンを見て直す作業は、利用者の指示で計画から削除した・実エンジンでの確認は未実施」と既に書いてある。追記は要らなかった。

## 迷って残したもの

- 調査 `ai-router-security-review-remaining-2026-11-02.md` は、直し方の plan が open のままなので open。
- 調査 `yue2-capabilities-2026-10-29.md` は、事実の文書だが、B11 (本物のエンジンの確認) が済むまで open とした (利用者が B0・B11 を行わないと決めれば、両方 `done/` へ)。
- `dev-admin-20261115` が、dev の配備の記録に出てくる「作って取り消した管理トークン」と同じかは確かめていない (`ai_router token list` は流していない)。

## 検証

`scripts/check-doc-links.py`・`scripts/check-code-doc-refs.py` が通る。

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>

# 文書の整理 (V2): チャットの記述を ai-chat へ移し、方針と調査を done/ へ (2026-11-15)

方針: [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の段 V2 (「リポジトリごとの README。`docs/ai-router.md` のチャットの節を、チャットのリポジトリへ移す」)。3 つのリポジトリ (AI-Router・ai-chat・RAG-System) を直した。AI-Router を先に直して push した。

## AI-Router

### (a) 文書の中のチャットの記述

- **`docs/AI_Chat.md` (AI チャットのツールリファレンス、1,204 行) を消した。** ハーネスが持つ部分 (実行フロー・MCP Host・`http_request`・ツールの結果の形と失敗の扱い・`tool_search`・`todo_write`・`ask_user`・`task`・`create_simulation`) は、ai-chat の `docs/chat-harness.md` へ移した (ai-chat `1a7a766`)。移すとき、設定の名前は ai-chat の `[harness]`・`[turns]` に直し (名前の存在は `server/src/config.rs` で確かめた)、AI-Router の設定ファイル・`[turns] slot_wait_seconds`・RAG-System の語 (`rag-mcp`・`ChatGpuPriorityGuard`・`FS_*`・`/api/fs`) を取り除いた。**文の中身 (既定値・振る舞い) までは、ai-chat のコードと 1 つずつ突き合わせていない**。それ以外の節は移さなかった: ファイルのツール・写真検索・添付・利用者ごとの指示は RAG-System の `docs/AI_Chat.md` に既にある。メディア・生成・yt-dlp の道具は、ai-chat の README の「サーバー自身の道具」が正で、`AI_Chat.md` の記述はストレージの path を入力にしていた古い形だった。消した中身は git の履歴 (この記録のコミットの前) にある。
- **`docs/ai-features.md`**: 「AI チャット」の節 (41 行の長い箇条書き: モデルの選び方・思考の深さ・確認のカード・ファイルのツール・生成の道具・声とカメラ・MCP・`http_request`・`create_simulation` ほか) を、AI-Router の側から見える事実 (互換 API と拡張の見出し・道具が頼む API・`GET /v1/capabilities`・行の欄) の短い節に替えた。「AI チャットの優先実行」(`AI_CHAT_GPU_PRIORITY`・SSE の `status` の段階・`/ai/chat/activity`・スタンバイ) は、AI-Router の今の動き (クラスの順の待ち・窓の `yield: urgent`) に書き直した。「LLM の行の枠と、ターンの上限」から、ターンの上限 (`AI_CHAT_MAX_TURNS`・`chat_busy`) と `analyze_image` の項を消した。束・用途の割り当て・`search_rag` ほかの「チャットの」と書いてあった所を、呼び手・チャットサーバーの言い方に直した。`benchmark` の言及の行には触っていない。
- **`docs/connect-apps.md`**: トークンの型 `app` の範囲から、消えた「AI-Router 自身のツール (agent・media・web・generate・code)」と `approval_mode: full` を消した (`ai_router_app_policy` はもう `tools` を持たない)。
- **`docs/ai-router.md`**: 「チャットを置く」の節を「チャットは ai-chat に分けた」に替え、AI-Router が出す互換 API の事実 (`/v1/chat/completions`・`/v1/messages`・拡張の見出し・窓・`/v1/capabilities`・ジョブ・ファイルの仮置き・Web 検索) を並べた。ターン API・短いトークン (`airs_`)・`[turns]`・`[harness]` の記述は、「A1 で外した」と言う所だけが残る (そのまま事実)。
- **残したもの (判断に迷って)**: `docs/ai-features.md` の前半 (インデックスのパイプライン・写真 AI・字幕の翻訳・吹き替え・設定の画面ほか) は、呼ぶ側 (RAG-System) の実装の説明で、AI-Router のコードの説明ではない。RAG-System の文書へ移して AI-Router から外す案は `ai-router-rag-remnants-remaining-2026-11-15.md` の RN13 ⑪ が持つ (RAG-System 側に無い 3 項目を先に移す必要があり、RAG-System のリポジトリの変更になるので、この段では行わない)。

### (b) README・CLAUDE.md

- `README.md` の冒頭を、AI の土台 (GPU・モデル・互換 API・別の機械のエンジン 3 つ・埋め込みはほかのモデルと同じ規則・エージェントは持たない) に直し、「チャットの道具の一覧は ai-chat へ移す途中」の文を、ai-chat の文書への案内に替えた。
- `CLAUDE.md` に、`docs/AI_Chat.md` を ai-chat へ移したことと、AI-Router の文書に書くチャットの範囲を足した。

### (c) 方針と調査

done/ へ移したものの一覧は下の「done へ移したもの」。

### (d) `docs/AI/README.md` の目次

(c) と同時に直した。

## ai-chat

(別のコミット。下の「ai-chat」の節を参照)

## done へ移したもの

規約 (`CLAUDE.md`) のとおり、**行ごとに ✅ を確かめて**移した。リンクは、`scripts` の外で書いた一括の書き換え (移した文書を指す相対リンクと、移した文書の中の相対リンク) で直し、`check-doc-links.py` が 0 になることを確かめた。

| 文書 | 行き先 | 根拠 |
| --- | --- | --- |
| 方針 `ai-router-web-search-2026-11-07.md` | `plan/done/` | W1〜W9 が全部 ✅ |
| 方針 `embedding-not-resident-2026-11-15.md` | `plan/done/` | E1〜E7 が全部 ✅。E7 の dev の実機の確かめは未 (記録に既にある) |
| 方針 `new-backends-2026-11-15.md` | `plan/done/` | P0a・P0b・R1・L1・T1・M1・V1・D・C1〜C4 が全部 ✅。「実エンジンを見て直す」は利用者の指示で計画から削除済み (本文の先頭に書いてある) |
| 調査 `web-search-for-callers-2026-11-07.md`・`embedding-not-resident-2026-11-15.md`・`new-backends-2026-11-15.md` | `research/done/` | 上の 3 つの方針が済んだ (調査から出た修正が全部入った) |
| 調査 `code-sandbox-oss-2026-11-07.md`・`gvisor-in-lxd-2026-11-07.md`・`harness-placement-2026-11-07.md` | `research/done/` | 調査が決めさせたこと (`run_code` の隔離は gVisor・ハーネスの置き場はチャットのリポジトリ) は、K1・K2・I1・D1 が ✅ で全部入った |
| 方針 `chat-product-split-2026-11-07.md` (**分けた**) | 済んだ分を元の名前のまま `plan/done/`、V1 を [chat-product-split-remaining-2026-11-15.md](../plan/open/chat-product-split-remaining-2026-11-15.md) へ | V1 を除く全部が ✅ (G8 は行わない)。V2 はこの段で済んだ。**G10・G11 の行は、残っていた部分 (RAG-System の S3・`ai-contract` からの削除 A1・Python の SDK の補助 G7) が済んでいることを確かめて ✅ を付けた** (根拠は行に書いた)。V1 は利用者の指示 (2026-11-15) で自動では実行しない |
| 方針 `ai-router-rag-remnants-2026-11-07.md` (**分けた**) | 済んだ分 (RN1〜RN12) を元の名前のまま `plan/done/`、RN13 を [ai-router-rag-remnants-remaining-2026-11-15.md](../plan/open/ai-router-rag-remnants-remaining-2026-11-15.md) へ | RN1〜RN12 が ✅。RN13 は状態の欄が空 (未着手) |

## 判断に迷って移さなかったもの

| 文書 | 理由 |
| --- | --- |
| `plan/open/ai-chat-split-prompts-2026-11-07.md` | 進捗表を持たない、プロンプトの束。T-V1 (V1 の見直し) がまだ使われるので `open/` のまま。冒頭に 1 行書いた |
| `plan/open/ai-router-remaining-2026-11-02.md`・`ai-router-security-fixes-remaining-2026-11-02.md`・`security-leftovers-fixes-2026-10-30.md`・`yue2-music-backends-2026-10-29.md`、`research/open/ai-router-security-review-remaining-2026-11-02.md`・`ai-router-split-coupling-2026-11-02.md`・`yue2-capabilities-2026-10-29.md` | RAG-System の同じ名前の文書の写し (`diff` で、4 つは同一、3 つは数行の差。RAG-System の側が生きていて `open/` にある)。写しだけを `done/` に動かすと、2 つのリポジトリで食い違う。`docs/AI/README.md` の「元のリポジトリからの写し」に既にある |
| `plan/open/installer-remaining-2026-11-07.md` | I-1〜I-4 が未 (実機の確かめ) |
| `research/open/rag-system-remnants-2026-11-07.md` | その調査から出た修正のうち RN13 が未 |

## 見られなかったこと

- ai-chat の `docs/chat-harness.md` の文 (既定値・上限・振る舞い) を、ai-chat のコードと 1 つずつは突き合わせていない。設定の名前の存在と、ハーネスのコードに識別子 (`ai_chat_pending_operations`・`delegable_rows`・`mcp_call`・`approval_key` ほか) があることだけを確かめた。
- AI-Router のコードに残る、チャットの優先実行の名残 (`InteractiveLease`・`claim_interactive`・`AI_CHAT_GPU_PRIORITY`・`AI_CHAT_MAX_TURNS`・`AI_CHAT_MAX_TURNS_PER_USER` の設定の行) は、呼ぶ所が無い (`rg` で確かめた)。コードは触っていない (この段は文書だけ)。消すかどうかは、RN13 のような別の段で決める。

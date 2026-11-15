# 文書の整理 (V2): チャットの記述を ai-chat へ移し、方針と調査を done/ へ (2026-11-15)

方針: `chat-product-split-2026-11-07.md` の段 V2 (「リポジトリごとの README。`docs/ai-router.md` のチャットの節を、チャットのリポジトリへ移す」)。3 つのリポジトリ (AI-Router・ai-chat・RAG-System) を直した。AI-Router を先に直して push した。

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

(c) のコミットで書く。

## 判断に迷って移さなかったもの

(c) のコミットで書く。

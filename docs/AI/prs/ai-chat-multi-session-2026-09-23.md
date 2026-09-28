# AI チャットを複数会話にし、正をサーバーへ移した (2026-09-23)

調査: [research/done/ai-chat-session-storage-2026-09-23.md](../research/done/ai-chat-session-storage-2026-09-23.md)
方針: [plan/done/ai-chat-multi-session-2026-09-23.md](../plan/done/ai-chat-multi-session-2026-09-23.md) の段 1〜4。
段 5 (任意) は未着手なので plan は `open/` に置いたまま。

## 変えたこと

会話が IndexedDB の key `'default'` 1 本しかなく、サーバーには何も残らなかった。
テーブルを 3 つ足し、**ターンを書くのはサーバー**にした。クライアントは表示するだけになった。

| | 前 | 後 |
| --- | --- | --- |
| 会話の正 | ブラウザの IndexedDB 1 エントリ | `ai_chat_sessions` / `ai_chat_messages` / `ai_chat_attachments` |
| 会話の本数 | 1 (消す = 前のを捨てる) | 制限まで何本でも。ピン留め・改名・削除つき |
| モデルが見る履歴 | クライアントが送る直近 8 件の `role`+`content` | DB の行から組み立てた直近 8 件 (`AI_CHAT_HISTORY_MESSAGES`) |
| 生成中に離脱 | 答えは消える | ループは走り切り、行は `stopped` で残る |
| 添付の実体 | data URL を IndexedDB に (1 件 20MB・計 64MB) | `<pool>/ai-chat-attachments/<session>/<id>`、UI は URL で描く |
| 端末をまたぐ | またがない | またぐ (uid で引く) |

## 主な判断

- **`content` と `model_content` を分けた**。ユーザーが打った文と、添付を畳み込んだあとに
  モデルへ渡した文は別物で、次のターンは後者を読まないと前のターンと同じ前提に立てない。
- **添付は SQLite の BLOB にしない**。このメタデータ DB は VFS 全体と同じファイルで、
  12MB の画像 1 枚を全読者が背負うことになる。派生物と同じくプール配下に置いた。
- **中断してもループは止めない**。読み手が消えたら `status='stopped'` を付けるだけで、
  最後まで走らせて答えを書く。戻ってきたときに答えがあるのはこのため。
- **承認後の続行は直前の assistant 行へ追記する**。続行指示は `hidden` な
  `system` / `user` 行として履歴にだけ入れる。UI の吹き出しと保存された会話がずれない。
- **1 会話 1 ターン**。タブを 2 枚開いて同時に送ると seq が混ざるので、
  会話単位のガードで 2 本目以降に 409 を返す。
- **`permission_mode` と `auto_approve_kinds` はブラウザ側に残した**。会話を開くたびに
  full access が復活するのは危ない。`model_id` だけ会話の列に持たせた。
- **添付は画像だけ inline**。ユーザーがアップロードした `text/html` を自オリジンで描くと
  stored XSS になるので、それ以外は `application/octet-stream` + `attachment` + `nosniff`。

## 触ったところ

バックエンド
- `stores/migrations/0001_init.sql` — 3 テーブル (db-redesign-no-legacy に従い直接書き換え)
- `stores/ai_chat_store.rs` (新規) — CRUD、履歴組み立て、切り詰め、孤児の掃除
- `ai_chat/persistence.rs` (新規) — ターンの開始と終了、自動命名、添付の書き出し、会話単位のガード
- `ai_chat/runtime.rs` — `history` を廃して `session_id` から組み立て、3 つの出口すべてで行を閉じる
- `api/ai_chat.rs` — 会話の CRUD と添付の配信。uid は `AuthUid` からのみ
- `api/util.rs` — percent エンコーダを `shares.rs` から移して 1 本に
- `storage/mod.rs` — 添付の置き場
- `main.rs` — 起動時に `streaming` のまま残った行を `stopped` に倒す
- `async-setup.sh` — `AI_CHAT_HISTORY_MESSAGES` / `AI_CHAT_MAX_SESSIONS_PER_USER` /
  `AI_CHAT_EMPTY_SESSION_TTL_SECS`

フロント
- `chatHistoryPersistence.ts` (398 行) を削除。`chatHistoryStorage.ts` は旧 DB を 1 度消すだけに
- `chatSessionsApi.ts` / `useChatSessions.ts` / `ChatSessionList.tsx` (新規)
- `AIChat.tsx` — 読み書きを差し替え、ヘッダーを「新しいチャット」と「この会話を削除」に分けた
- `index.css` — `.chat-sessions*`。デスクトップは 260px の列、COMPACT 以下は同じ要素がドロワー

## 確認したこと

`cargo test` 445 件、`vitest` 569 件が緑 (`chatSessionsApi.test.ts` 7 件と
`ai_chat_store` 9 件、`api::ai_chat` 4 件、`persistence` 5 件を追加)。
dev 実機 (無認証、`rag-system-dev`) で curl と CDP:

| 見たこと | 結果 |
| --- | --- |
| 2 ターン目に「直前の質問を復唱して」 | 1 ターン目の文をそのまま返した (履歴が DB 経由で届いている) |
| SSE を途中で切る | 答えが `status='stopped'` で残った |
| 同じ会話へ 4 本同時 POST | 1 本 200、3 本 409 |
| `hidden_user_message` + `system_followup` | hidden な system/user 行が増え、出力は直前の assistant 行に追記された |
| 一覧の切り替え | 14 吹き出し → 2 吹き出しに入れ替わった |
| 送信 | サイドバーの名前が最初の 1 文に変わった |
| リロード | 同じ会話が同じ状態で戻った |
| モバイル幅 390px | ドロワーが -320 → 0 に出入りし、横スクロール 0 |
| 旧 IndexedDB | `indexedDB.databases()` が空 |

## 残っていること

- 段 5 (任意): LLM 命名、会話横断の全文検索、走行中ターンへの再アタッチ、
  トークン予算での履歴選択、承認待ち operation の DB 化。
- 会話一覧はページングを API では返すが、UI は先頭 100 件しか出していない。
- dev の DB は `user_version` が既に 2 なので 0001 は再実行されない。
  検証時は 3 テーブルを手で流した (移行コードは書いていない)。

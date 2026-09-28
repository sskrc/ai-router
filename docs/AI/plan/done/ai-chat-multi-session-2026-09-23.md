# AI チャットを複数セッションにし、正をサーバーに移す (2026-09-23)

調査: [ai-chat-session-storage-2026-09-23.md](../../research/done/ai-chat-session-storage-2026-09-23.md)。
過去データの移行は行わない (ユーザー指示)。

**段 1〜4 は 2026-09-23 に実施した** (記録は [ai-chat-multi-session-2026-09-23.md](../../prs/ai-chat-multi-session-2026-09-23.md))。
任意の段 5 は [ai-chat-multi-session-remaining-2026-09-28.md](../open/ai-chat-multi-session-remaining-2026-09-28.md) に移した (2026-09-28)。

## 方針

- **会話の正は SQLite に置く**。クライアントは表示するだけで、履歴の保存先を持たない。
  今の形の一番の問題は「正が 2 つある」ことではなく「正がブラウザにしかない」こと。
- **書くのはサーバー**。tool trace も thinking も sources も、作っているのはサーバー
  (`ChatSessionState`) なので、クライアントが切り詰めて投げ返す今の経路
  (`chatHistoryPersistence.ts`) ごと消す。
- **`history` フィールドは廃止**。リクエストは `session_id` を渡し、サーバーが DB から履歴を組み立てる。
  これで「UI には出ているのにモデルは知らない」ずれ (調査 4) が消える。
- **添付の実体はプールのディレクトリ**。DB には metadata だけ。派生物 (`photo-previews` など) と同じ扱い。
- **DDL は `0001_init.sql` を直接書き換える** (db-redesign-no-legacy)。移行も互換も書かない。
- 認可は `owner_uid` 1 本。uid は `AuthUid` 抽出子からのみ取り、**body の値は読まない**
  (security-audit-2026-09)。会話の共有・公開は今回やらない。

---

## 段 1. テーブルと store

- [x] `0001_init.sql` に 3 テーブル。`ai_chat_` 接頭辞で 1 か所にまとめ、見出しコメントを付ける。

```sql
CREATE TABLE ai_chat_sessions (
    id                  TEXT    PRIMARY KEY,   -- uuid。サーバーが振る
    owner_uid           INTEGER NOT NULL,
    title               TEXT    NOT NULL DEFAULT '',
    -- ユーザーが改名したら 1。自動命名はここを見て上書きを避ける
    title_overridden    INTEGER NOT NULL DEFAULT 0,
    -- 会話ごとのモデル。エンドポイント表の行 id (llm-provider-openai-compat)
    model_id            TEXT,
    pinned              INTEGER NOT NULL DEFAULT 0,
    -- 最後のステップの窓の使用量。開き直したときにリングを描き直すため
    last_prompt_tokens  INTEGER,
    last_context_length INTEGER,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL,
    CHECK (length(title) <= 200)
);
CREATE INDEX idx_ai_chat_sessions_owner ON ai_chat_sessions(owner_uid, pinned DESC, updated_at DESC, id);

CREATE TABLE ai_chat_messages (
    id              TEXT    PRIMARY KEY,
    session_id      TEXT    NOT NULL REFERENCES ai_chat_sessions(id) ON DELETE CASCADE,
    seq             INTEGER NOT NULL,          -- セッション内の並び。1 起点
    role            TEXT    NOT NULL CHECK (role IN ('user', 'assistant', 'system')),
    -- UI が吹き出しに出す本文
    content         TEXT    NOT NULL DEFAULT '',
    -- 次のターンでモデルに渡す本文。NULL なら content。
    -- user なら添付を畳み込んだ effective_prompt、assistant なら final_answer。
    model_content   TEXT,
    -- UI だけが読む。JSON 文字列
    thinking        TEXT,
    tool_trace      TEXT,
    sources         TEXT,
    presented_files TEXT,
    todos           TEXT,
    -- 承認後の続行指示 (role='system')。履歴には入れるが吹き出しにはしない
    hidden          INTEGER NOT NULL DEFAULT 0,
    status          TEXT    NOT NULL DEFAULT 'complete'
                    CHECK (status IN ('complete', 'streaming', 'stopped', 'error')),
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    UNIQUE (session_id, seq)
);
CREATE INDEX idx_ai_chat_messages_session ON ai_chat_messages(session_id, seq);

CREATE TABLE ai_chat_attachments (
    id         TEXT    PRIMARY KEY,   -- 実体のファイル名でもある
    message_id TEXT    NOT NULL REFERENCES ai_chat_messages(id) ON DELETE CASCADE,
    position   INTEGER NOT NULL,
    kind       TEXT    NOT NULL CHECK (kind IN ('image', 'text', 'document')),
    name       TEXT    NOT NULL,
    mime       TEXT    NOT NULL,
    size       INTEGER NOT NULL,
    truncated  INTEGER NOT NULL DEFAULT 0,
    -- テキスト添付の先頭数百字。吹き出しのチップに、実体を取り直さずに出すため (実装で足した)
    preview    TEXT,
    created_at INTEGER NOT NULL,
    -- FK 子列のインデックスを兼ねる
    UNIQUE (message_id, position)
);
```

- [x] 添付の実体は `Storage` に置き場を 1 本足す:
      `ai_chat_attachment_paths(session_id, attachment_id)` → `<pool>/ai-chat-attachments/<session_id>/<id>`。
      `derivative_dirs("ai-chat-attachments")` が掃除用にそのまま使える。
- [x] `stores/ai_chat_store.rs` を新設し、`ApiState.ai_chat_store` に載せる。
      書き込みは `Database::writer()` + `begin_write(IMMEDIATE)` の既存規約に従う (vfs-fsevent-sqlite-writer)。
      API は `list_sessions` / `create_session` / `get_session` / `update_session` / `delete_session` /
      `append_message` / `finish_message` / `list_messages` / `history_for_prompt` / `truncate_from` /
      `add_attachment` / `load_attachment` / `sweep_orphan_streaming`。
- [x] `delete_session` は行を消したあと `ai-chat-attachments/<session_id>/` を各プールから削除する。
      DB のカスケードはファイルを消さないので、ここは手で書く。
- [x] 上限を 3 つ `settings_table` に足す (config-registry-and-toml の手順、`check-settings-registry.sh` を通す):
      `ai_chat_history_messages` (既定 8) と `ai_chat_max_sessions_per_user` (既定 200、超えたら
      pinned でない最古を消す)、`ai_chat_empty_session_ttl_secs` (既定 3600)。
      実際の env 名は `AI_CHAT_HISTORY_MESSAGES` / `AI_CHAT_MAX_SESSIONS_PER_USER` /
      `AI_CHAT_EMPTY_SESSION_TTL_SECS`。

## 段 2. HTTP API

すべて `AuthUid` 抽出子 (未認証は 401)、すべてのクエリに `owner_uid = ?`。

| method | path | 中身 |
| --- | --- | --- |
| GET | `/ai/chat/sessions` | 一覧。`limit` / `offset`。1 行 = id, title, pinned, updated_at, message_count, 最後の本文の先頭 |
| POST | `/ai/chat/sessions` | 作成。`{title?, model_id?}` |
| GET | `/ai/chat/sessions/:id` | メッセージ。`before_seq` / `limit` で新しい方から遡る |
| PATCH | `/ai/chat/sessions/:id` | `title` (→ `title_overridden=1`) / `pinned` / `model_id` |
| DELETE | `/ai/chat/sessions/:id` | 会話と添付を消す |
| POST | `/ai/chat/sessions/:id/truncate` | `{from_seq}` 以降を消す。メッセージ編集とやり直しの土台 |
| GET | `/ai/chat/attachments/:aid` | 添付の実体。id は uuid なので session を経路に重ねない。画像以外は `application/octet-stream` + `attachment` + `nosniff` (自オリジンでの stored XSS を断つ) |
| POST | `/ai/chat` | 既存。`session_id` を必須にし、`history` を削除 |

- [x] 一覧の `message_count` と本文の先頭は、`photo_albums` の一覧と同じく副問い合わせで出す。
      セッション行に非正規化した列は持たない (同期が要る列を増やさない)。
- [x] `GET /ai/chat/sessions/:id` は `tool_trace` などの JSON 列をパースして返す。
      パースに失敗した行は当該フィールドだけ落として本文は返す (1 行の壊れで会話全体を落とさない)。

## 段 3. サーバーが会話を書く

`ai_chat/runtime.rs` の `run_chat_request` の前後に差し込む。

- [x] 冒頭で **user 行**を書く。`content` = ユーザーが打った文、`model_content` = `effective_prompt`
      (添付テキストを畳み込んだ後のもの)。添付は 1 件ずつ実体をプールへ書き、`ai_chat_attachments` に行を足す。
- [x] 履歴は DB から作る。`history_for_prompt(session_id, before_seq, limit)` が
      `model_content ?? content` を古い順に返し、`messages` に積む。今の `request.history` は使わない。
      `hidden` な system 行も含める (承認後の続行指示はモデルが読む必要がある)。
- [x] **assistant 行**は開始時に `status='streaming'` で空のまま書く。UI が途中で離れても行は残る。
      `send_metadata_and_done` で `content` / `thinking` / `tool_trace` / `sources` /
      `presented_files` / `todos` を入れて `complete` にし、`context_usage` をセッション行の
      `last_prompt_tokens` / `last_context_length` に写す。
- [x] 中断の扱い: 今は `let _ = tx.send(..)` で送信失敗を全部捨てている。1 か所で
      「受け手が落ちた」を拾い、ループを最後まで回したうえで `status='stopped'` にする。
      **ループを途中で止めはしない** — 走り切らせれば、戻ってきたときに答えがある (調査 6 が直る)。
- [x] 起動時に `status='streaming'` のまま残った行を `stopped` に倒す (`sweep_orphan_streaming`)。
      プロセスが落ちた場合の後始末。
- [x] 承認後の続行 (今の `suppressUserBubble` + `internalHistoryEntries`) は
      `role='system'` / `hidden=1` の行として書く (`system_followup`)。続行の user 文も `hidden=1`。
      出力は**直前の assistant 行に追記**するので、UI の吹き出しと保存された会話がずれない。
- [x] 保存する JSON の上限をサーバー側に置く。`chatHistoryPersistence.ts` の切り詰め値
      (thinking 4,000 / content 8,000 / trace 100 件 など) を Rust 側に移し、書き込み時に適用する。
- [x] 同じセッションで 2 ターンを同時に走らせない。`session_id` をキーにしたプロセス内ロックを取り、
      ぶつかったら 409。セッションを跨いだ同時実行は既存の GPU スロット機構に任せる
      (task-queue-and-stage-batching)。
- [x] `/ai/chat/activity` (打鍵の standby 申告) は今のまま。セッションとは独立。

## 段 4. フロント

- [x] `chatHistoryPersistence.ts` (398 行) を削除。`chatHistoryStorage.ts` は
      `discardLegacyChatHistory()` 1 本に縮め、起動時に 1 回だけ
      `indexedDB.deleteDatabase('rag-ai-chat')` を呼ぶ (移行ではなく後片付け)。
      `MAX_PERSISTED_*` と `ChatHistoryEntry` も道連れで消えた。
- [x] `components/AIChat/useChatSessions.ts` を新設: 一覧・選択・作成・改名・削除・ピン留め。
      `AIChat.tsx` (3,365 行) に足さない。
- [x] `components/AIChat/ChatSessionList.tsx`: デスクトップは左の列、モバイルはドロワー。
      幅での出し分けは class + `@media` 1 本 (responsive-css-single-mechanism)。
      z-index は `--z-drawer` / `--z-drawer-backdrop` の帯をそのまま使う。
- [x] ヘッダーを差し替える。今の「会話を消す」(`handleClearConversation`) は
      **「新しいチャット」** (POST してそちらへ切り替え) と **「この会話を削除」** (DELETE) の 2 つに割る。
      ボタンの見た目は component-class-vocabulary の共有クラスに寄せる。
- [x] 空のセッションを溜めない。作成は「最初の送信時」に遅延させるか、離脱時に
      メッセージ 0 件なら消す。どちらでもよいが、一覧にタイトルなしの行が並ぶ形にはしない。
- [x] タイトルは最初の user メッセージの先頭 40 字 (決定論)。改名したら `title_overridden`。
- [x] Ctrl+L のサイドパネルも同じ一覧を持つ。prop は足さず `useChatSessions` が
      `localStorage` の `aiChat.lastSessionId` から開く形にした (呼び出し側のない prop を作らないため)。
      どちらのマウントでも会話を切り替えられるので、調査 2 の「1 本を暗黙に共有」は解消。
- [x] 添付画像は data URL ではなく `GET .../attachments/:aid` の URL で描く。
      生 URL は書かず、`api.fs()` を通すヘルパーを 1 本作る (viewer-share-url-conventions)。
- [x] `permission_mode` と `auto_approve_kinds` は**ブラウザ側のまま** (下の「入れないもの」参照)。
      `model_id` はセッションの列に入れてあり、新規作成時に今のモデルを載せる。
      既存の会話を開くとその列のモデルへ切り替え、選び直すと会話の行を PATCH する (bb91908。
      `AIChat.tsx` の `detail.model_id`、`useChatSessions.ts` の `setModel`)。localStorage の選択は、新しい会話の既定にだけ使う。
- [x] `ContextGauge` はセッションを開いた時点で `last_prompt_tokens` / `last_context_length` から復元。
- [x] i18n: `chat.sessions.*` を ja / en に追加。
- [x] 検証 (すべて通過):
      `chatSessionsApi.test.ts` 7 件を追加し、フロント 569 件・バックエンド 445 件が緑。
      dev 実機 (無認証) で curl と CDP:
      ① 2 ターン目にモデルが 1 ターン目の質問を復唱 → 履歴が DB 経由で届いている。
      ② SSE を途中で切っても答えが `stopped` で残る → タブを閉じても消えない。
      ③ 同じ会話に 4 本同時 POST → 1 本 200・3 本 409。
      ④ 一覧の切り替え・新規作成・自動命名・リロード復元・モバイルのドロワー (横スクロール 0)。
      ⑤ 旧 IndexedDB は `indexedDB.databases()` が空を返す。

## 段 5 (任意). 後から効くもの

[ai-chat-multi-session-remaining-2026-09-28.md](../open/ai-chat-multi-session-remaining-2026-09-28.md) に移した。

## 入れないもの

| 案 | 理由 |
| --- | --- |
| 添付を SQLite の BLOB に入れる | メタデータ DB は VFS 全体と同じファイル。12MB の画像を入れると WAL が膨らむ。バイト列はプール配下という既存の形に従う |
| IndexedDB からの移行 | ユーザー指示。読み捨てず、`deleteDatabase` で消すだけにする |
| クライアント側の履歴キャッシュ | 正が 2 つに戻る。今の実装の失敗がそれ |
| 会話の共有・公開リンク | `shares` と別の認可経路が増える。今回は `owner_uid` 1 本 |
| `auto_approve_kinds` の永続化 | 「このブラウザセッションの間だけ」が安全層の前提 (ai-edit-tool-safety) |
| `permission_mode` をセッション列に持つ | 会話を開き直すたびに full access が復活するのは危ない。信頼の設定はブラウザ側に置く |
| セッションのフォルダ分け・タグ | 一覧 + ピン + 検索で足りる。要望が出てから |

## 進捗

| 段 | 内容 | 状態 |
| --- | --- | --- |
| 1 | テーブルと store | ✅ |
| 2 | HTTP API | ✅ |
| 3 | サーバーが会話を書く | ✅ |
| 4 | フロント (一覧 UI と IndexedDB 撤去) | ✅ |
| 5 | 任意の後段 | → remaining の文書へ移した |

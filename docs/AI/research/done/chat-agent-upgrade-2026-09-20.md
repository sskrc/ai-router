# AI チャットのエージェント機構の現状 (2026-09-20)

調査だけ (2026-09-20 時点の現状)。判断は [plan/done/chat-agent-upgrade-2026-09-20.md](../../plan/done/chat-agent-upgrade-2026-09-20.md)、修正は [prs/chat-agent-upgrade-2026-09-20.md](../../prs/chat-agent-upgrade-2026-09-20.md) に入った。

依頼: チャットの入力欄を「+ / フルアクセス / モデル切替 / 送信」の 1 段バーにし、ファイル操作の許可を
「都度許可」と「フルアクセス」の 2 段にする。OpenCode を参考に編集ツールを強化し、LLM 行が複数あるときは
サブエージェントを回せるようにする。音声入力は要らない。

## 1. 承認待ちが出るとエージェントループが終わる

`ai_chat/runtime.rs` の `run_chat_request` は、ツールが `pending_operation` を返した時点で
`register_pending_operation` → `send_metadata_and_done` → `return` する。SSE はそこで閉じる。

その後の流れはフロント (`AIChat.tsx` の `executePendingOperation`) が担う:

1. 承認ボタン → `POST /ai/operations/execute` (`operation_id` だけを信用し、サーバー登録済みの内容を実行)
2. 実行結果を trace に書く
3. `handleSend({ suppressUserBubble: true, internalHistoryEntries: [{role:'system', content: 承認済み...}] })`
   で**新しいチャットリクエスト**を投げ、「続けてください」で再開する

つまり承認は「ターンを切って、次のターンで結果を system メッセージとして伝える」方式。
1 ターンに承認待ちは 1 件までで、編集を 3 か所やる依頼は 3 ターンかかる。
`ChatRequest` に権限を表すフィールドは無い (`text / top_k / image / attachments / history /
selected_file_uuid / language / model_id`)。

確認待ちを作るツール: `edit_file_replace / edit_file_lines / write_file / move_file / delete_file /
yt_dlp_download / yt_dlp_download_search / ffmpeg_convert / image_upscale` と MCP の `requireApproval`
(こちらは実行せずエラーで返すだけ)。

安全層 (`safety.rs`) は承認とは独立に働く: read 強制 (uid × 正規化パス → SHA-256)、編集直前の
SHA-256 照合 (`expected_sha256`)、上書き / 削除前バックアップ (`ai_backups/`、5 世代)、非 UTF-8 拒否。
これらは `execute_pending_operation` の中で効くので、**承認を飛ばしても安全層は残る**。

## 2. 編集ツールは完全一致のみ

`fs_helpers.rs` の `apply_edit_replace_blocks`:

- `search` の一致は `str::matches` の完全一致だけ。0 件なら `search_mismatch_hint` が
  「空白 / インデントだけ違う箇所が N〜M 行目」または「類似する箇所」をエラー文に含めてモデルに再試行させる
- 複数一致で `replace_all=false` はエラー
- `patch` (`<<<<<<< SEARCH` / `=======` / `>>>>>>> REPLACE`) の複数ブロックに対応

OpenCode の `edit` ツール (`packages/opencode/src/tool/edit.ts`) は同じ状況を**モデルに投げ返さず
自分で解く**。試す順: SimpleReplacer (完全一致) → LineTrimmedReplacer (各行 trim して一致) →
BlockAnchorReplacer (先頭行と末尾行を錨に、中間行の類似度 ≥ 0.65) → WhitespaceNormalizedReplacer
(空白の連なりを 1 つに) → IndentationFlexibleReplacer (共通インデントを剥がして一致) →
EscapeNormalizedReplacer → TrimmedBoundaryReplacer → ContextAwareReplacer (中間行 ≥ 50% 一致) →
MultiOccurrenceReplacer。一致が `oldString` より 3 行以上 / 4 倍以上大きいものは捨てる。
複数一致は "Provide more surrounding context" で返す。編集後は unified diff を作ってメタデータに載せる。

こちらの承認カードには差分が無い。`pending.preview` は `summary / warning / replacement_count /
start_line / end_line` だけで、フロントは `summary` と `target.path` を表示する。
ユーザーは「何がどう変わるか」を見ずに承認している。

引数名は `search / replace / old / new / patch / diff`。OpenCode 系の `oldString / newString` は
受けない (モデルが他所の癖で送ると `search と replace、または patch が必要です` になる)。

## 3. read_file は行範囲を持たない・本文 grep が無い

- `read_file` は `target / query / max_chars` (既定 16,000 文字)。行番号も範囲指定も無いので、
  大きいファイルの後半を読む手段が `max_chars` を上げるしか無い。行番号が無いため `edit_file_lines`
  の `start_line` はモデルの数え間違いに依存する (`expected_text` で救う設計)
- 名前 / パス検索は `search_files` (ワイルドカード対応、BFS、`check_visible` で ACL)。
  **本文の検索は `search_rag` (ベクトル) しか無く**、`grep` 相当 (正規表現・文字列の完全一致) が無い。
  インデックス未完のファイルや、識別子・設定キーのような字句一致はベクトル検索では拾いにくい
- `search_files_impl` の BFS (`ROOT_INODE` から `get_children_metadata` + `check_visible`) は
  そのまま本文検索の走査に流用できる形

## 4. サブエージェント相当の仕組みは無い

- エージェントループは 1 本。ツールは全部 `dispatch_tool` の同じ文脈で走る
- LLM 行は `common/config.rs` の `LlmModel` (1 行 = 1 モデル、`group` = 物理リソース)。
  チャットは `model_id` で 1 行を選び、`ChatGpuPriorityGuard` が**その行のグループだけ**に優先クレームを立てる
- `chat_once(state, backend, messages, tools, stream, content_tx, thinking_tx, step)` は
  provider 中立で、別の行の `backend_for(row)` を渡せば別モデルで 1 ステップ回せる。
  つまり子ループを書くための部品は揃っている
- OpenCode の `task` ツール: `description / prompt / subagent_type`。子セッションを親の下に作り、
  子には `task` と `todowrite` を渡さない (再帰防止)。組み込みエージェントは `build` (主・全ツール) /
  `plan` (主・編集不可) / `general` (子・汎用) / `explore` (子・read / grep / glob / list / webfetch のみ)。
  結果は `<task_result>` テキストで親のツール結果になる。中断は子へ伝播する

## 5. 権限は 1 段しか無い

- ツール側: 破壊的ツールは常に確認待ち。「このセッションではもう聞かない」も、全面許可も無い
- OpenCode: `permission` は `allow / ask / deny` の 3 値をツール (と `bash` はコマンドのグロブ) ごとに持ち、
  プロンプトへの答えは `once / always / reject`。`always` はそのパターンをセッション中ホワイトリストに入れる
- 管理者側の設定: `image_upscale_enabled` などの機能スイッチは `settings_table` (`async-setup.sh`) →
  `common/config.rs` → `stores/config_store.rs` → `common/app_config.rs` → `api/config.rs`
  (`PublicShellConfigResponse` / `PatchConfig`) → `main.rs` / `bootstrap/setup.rs` → `types/config.ts` →
  `UnifiedConfigForm.tsx` → `docs/settings-reference.toml` の 10 か所に現れる。
  チャットの権限に関するスイッチは無い

## 6. UI

- ヘッダ: タイトルの横に `<select className="glass-input ai-chat-model-switcher">` (モデル切替)、
  右に「できること」「会話をクリア」
- 入力欄: クリップ (添付) ボタン + `textarea.glass-input` + 右下に絶対配置の送信 (■ / ➤)。
  プレースホルダは「AIがファイルを検索」
- 承認カード: `--warning-soft` の枠に summary / target / 「実行」「却下」
- トレース: `tool_start / tool_result / tool_error / thinking / assistant_text` の平坦なリスト
- 保存: `chatHistoryPersistence.ts` が trace の型を列挙して整形する (新しい型は足さないと落ちる)
- スタイル規約: 幅で変わる塗りは `class + @media` (`isMobile` は挙動のみ)、`className` は必ず定義に解決、
  `:hover` を持つクラスと同じプロパティをインラインに書かない、寸法は段 (`dimensionScale.test.ts`)、
  `!important` 0、i18n は ja / en の鍵集合が一致 (`translationKeys.test.ts`)

## 7. 検証環境

- dev (`rag-system-dev`、`http://100.89.33.65:28080`) は `FS_AUTH_ENABLED = false` なので、
  headless Chrome + CDP で実画面を見られる (`/usr/bin/google-chrome` あり)
- Rust: コンテナ内 `cargo` (target 15 GB、debug あり)。反映は `CARGO_TARGET_DIR=/var/lib/rag-system/dev/backend-target
  cargo build --release --bins` → `rag-backend.service` restart
- フロント: `tsc` / `eslint` はホスト、`vitest` はコンテナ

## 規模

| 対象 | 実測 |
| --- | --- |
| `ai_chat/` (Rust) | 16,247 行 / 23 ファイル。`runtime.rs` 1,148、`tools.rs` 2,067、`fs_helpers.rs` 1,603 |
| `AIChat.tsx` | 2,915 行 (型・添付・保存・マージは既に分離済み) |
| `chat.*` の i18n 鍵 | ja / en 各 90 ほど |

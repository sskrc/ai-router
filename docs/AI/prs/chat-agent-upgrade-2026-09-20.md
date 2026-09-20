# AI チャットのエージェント強化 — 実装記録 (2026-09-20)

調査: [research/done/chat-agent-upgrade-2026-09-20.md](../research/done/chat-agent-upgrade-2026-09-20.md) /
方針: [plan/done/chat-agent-upgrade-2026-09-20.md](../plan/done/chat-agent-upgrade-2026-09-20.md)。
利用者向けの説明は `docs/AI_Chat.md` (承認の 2 段・grep_files・編集の一致回復・task・todo_write) と `docs/ai-features.md`。

## 何を変えたか

### 段 1 — 権限モードを 2 段にする (`ai_chat/approval.rs`)

- `ChatRequest.permission_mode` (`ask` | `full`) と `auto_approve_kinds: Vec<String>` を足した。
- `ApprovalPolicy::from_request` が「フルアクセス希望 かつ 管理者が許可」を `full_access` に畳み、`auto_reason(kind)` が
  `full_access` / `always` / `None` を返す。
- ループ側は `settle_pending_result` を 1 か所噛ませるだけ: 確認待ちを返したツール結果を、ポリシーが許せばその場で
  `execute_pending_operation` に通し、`operation_result` と `auto_approved` を付けた**普通のツール結果**にしてモデルへ戻す。
  ffmpeg / yt-dlp / upscale の `jobs` / `uploaded` / `image_upscale_jobs` はイベントに持ち上げる (`lift_operation_outcome`) ので、
  クリック経路と同じくフロントがジョブを登録できる。
- 許さなければ従来どおり `register_pending_operation` → `send_metadata_and_done` → return。
- system prompt は `approval_instruction()` で切り替え: `full` では「確認なしで実行される。削除・上書き前に read で対象を確かめ、
  依頼された範囲だけ変える」、`ask` では従来文 + 「常に許可」済み種別の即実行の説明。
- 管理者スイッチ `ai_chat_full_access_enabled` (env `FS_AI_CHAT_FULL_ACCESS_ENABLED`、既定 true) を `image_upscale_enabled` と
  同じ 10 か所 (`common/config.rs` → `stores/config_store.rs` → `common/app_config.rs` → `api/config.rs` の
  `PublicShellConfigResponse` / `PatchConfig` → `main.rs` / `bootstrap/setup.rs` → `types/config.ts` → `UnifiedConfigForm.tsx` の
  「AI チャット」カード → `async-setup.sh` の表 → `docs/settings-reference.toml`) に通した。

### 段 2 — 編集ツール (`edit_match.rs` / `text_diff.rs` / `grep_tool.rs`)

- SEARCH の一致を 5 戦略で回復: `exact` → `indentation` (共通インデントを剥がして一致し、置換後は**ファイル側の深さに揃える**。
  OpenCode はここまでしない) → `line_trimmed` → `whitespace` → `anchor` (先頭 / 末尾行 + 中間行の Levenshtein 類似度 ≥ 0.65)。
  `apply_edit_replace_blocks` は `EditReplaceOutcome { text, replacements, strategies }` を返し、summary と実行結果に戦略名が残る。
  複数一致は一致行番号を列挙して失敗する。
- 引数の別名 `oldString` / `newString` / `old_string` / `new_string` / `replaceAll` を受ける (OpenCode 系の癖。実機の gemma4 も
  `oldString` で送ってきた)。
- `set_pending_diff` が `preview.diff` (unified、文脈 3 行、最大 160 行) と `added_lines` / `removed_lines` を確認待ちに載せる。
  `edit_file_replace` / `edit_file_lines` / `write_file` (上書きは差分、新規は全部 `+`)。差分は共通の前後を落としてから
  600 × 600 行まで LCS、超えたら塊の削除 + 追加。
- `read_file` に `start_line` / `end_line` / `limit` / `line_numbers`。範囲は `番号| 内容` で返し、`max_chars` で切れたら
  「続きは start_line=N」を書く。行頭の番号がファイルの内容でないことは schema と system prompt の両方で言う。
- `grep_files`: 正規表現 (無効なら文字列扱い)、`path` / `glob` / `case_sensitive` / `max_results` / `max_files` / `max_depth` /
  `context_lines`。`search_files_impl` と同じ BFS + `check_visible`、テキスト拡張子と 2MB 上限、
  `AI_GREP_TOOL_TIME_BUDGET_MS` (既定 8000) で打ち切り、`spawn_blocking` で走る。結果は `path:行番号: 行`。

### 段 3 — サブエージェントと作業リスト (`subagent.rs` / `todo_tool.rs`)

- `task` は `chat_models(state).len() >= 2` のときだけ `build_tool_definitions` に入る。`agent` = `explore` (読み取り系 +
  web 検索) | `general` (`task` / `todo_write` / `present_files` 以外の全部)。`tasks[]` で最大 4 件を `join_all` で並列。
- 行の選択 `pick_subagent_row`: 指定 id → 親と別グループの行 → 親以外の行 → 親の行。子は自分の行のグループに
  `ChatGpuPriorityGuard` を立てる。
- 子ループは `chat_once` + `dispatch_tool` の小さな版 (`AI_SUBAGENT_MAX_STEPS`、既定 12)。確認待ちは同じ `settle_pending_result`
  を通り、許されなければ**子を止めて親の確認待ちとして返す** (`ToolResult::pending` を `task` が返す)。
- 子のツールイベントは親の SSE に `agent_id` / `agent_label` を付けて流し、`subagent_start` / `subagent_done` で囲む。
- `todo_write`: リスト全体を受けて `ctx.todos` を置き換え、`{"type":"todo"}` を流す。`workflow_state.todos` にも入る。
- ループの分岐は `dispatch_parent_tool` (task / todo_write だけターンの状態を要るので、ここで振り分けて残りは `dispatch_tool`)。
- `runtime.rs` の `event_result_for_user` / `tool_call_detail` / `should_merge_sources` / `is_web_search_tool_event` /
  `ChatGpuPriorityGuard` を `pub(super)` にした。

### 段 4 — フロント (`AIChat.tsx` ほか)

- 入力欄: `.chat-composer-shell` (角丸の枕、`:focus-within` でリング、`.is-full` で警告色の枠) に textarea と 1 行のバー
  (`+` 添付 / 権限チップ / スペーサ / モデルチップ ▾ / 丸い送信 ↑ (生成中は ■))。ヘッダの `<select>` は撤去。
  モデルチップは自前のリストボックスで**上に開く** (ネイティブ `<select>` は見た目を変えられず、画面下端では開く向きも選べない。
  ユーザー指摘で同日差し替え)。行は `.file-context-menu-item` + 2 行 (表示名 / provider · model · group)、板は
  `--panel-strong` + `--shadow-lg`、選択行に ✓。↑↓ / Home / End / Escape、外側クリックで閉じる。
  プレースホルダは「何でもどうぞ」。バーは `nowrap` でモデルチップだけが縮む (電話幅でも送信が右端に残る)。
- 権限チップ: `localStorage['aiChat.permissionMode']`。管理者が無効なら `aria-disabled` で薄くし、押すと理由を出す。
  切り替え時の注意書きは出さない (ユーザー指示、2026-09-20)。リクエストに `permission_mode` と `auto_approve_kinds` を載せる。
- 承認カード: `preview.diff` を `+` / `-` / `@@` で色分け (8 行で折りたたみ)、`+N / −M 行`、「常に許可」ボタン
  (種別を `autoApproveKindsRef` に入れて実行)、自動実行の印 (「フルアクセスで自動実行」/「『常に許可』で自動実行」)。
- `subagent_start` / `subagent_done` / `agent_id` 付きイベントを 1 枚の `.chat-subagent` カードに畳む (状態・モデル・
  ステップ数・子のツール列・報告)。入れ子の確認待ちはボタンを出さず「親のカードで確認」と書く。
- `todo` イベント → `message.todos` → `.chat-todo` のチェックリスト。
- `chatHistoryPersistence.ts` に `subagent` 型・`children`・`auto_approved`・`todos`・`preview.diff` を足した (走行中の子は
  復元時に `error` に落とす)。`presentedFilesFromUploaded` / `todoItemsFromPayload` を `chatMessages.ts` に出してテスト。
- i18n: `chat.permission.*` / `chat.subagent.*` / `chat.todo.title` / `chat.operations.alwaysAllow|autoFull|autoAlways|diff|...` /
  `chat.attach`、「できること」に「サブエージェント」を追加、`settings.ai.chat*`。
- CSS の規約に合わせて: 新しい `:hover` クラス 5 つを `button:not(:where(...))` の除外リストへ、寸法はトークン、
  `!important` なし。ついでに前のコミットで壊れていた `.config-endpoint-model-row` (定義なし) と `.config-grid-2col` (孤児) を直した。

### 同日の手戻り

- 会話が空のときの案内オーバーレイ (`position: absolute; inset: 0`) が入力欄まで覆い、クリックが吸われて
  フォーカスできなくなっていた。旧入力欄は送信ボタンの絶対配置のために positioned で、偶然オーバーレイの上に
  描かれていた。オーバーレイを `pointer-events: none` にし、`.chat-composer` を `position: relative` にした。
  CDP の実クリック (`Input.dispatchMouseEvent`) で `elementFromPoint` が textarea になり、入力が入ることを確認。
  **教訓: `.click()` は覆いを素通りするので、クリックできるかの検証は実ポインタで行う。**

## 検証

| 何を | 結果 |
| --- | --- |
| `cargo test ai_chat` (コンテナ) | 79 件通過 (新規: approval 3 / edit_match 10 / text_diff 7 / grep 4 / subagent 3 / todo 1 / fs_helpers 2) |
| `scripts/check-settings-registry.sh` | (a)(b)(c) OK。新 env 3 つ (`FS_AI_CHAT_FULL_ACCESS_ENABLED` / `AI_SUBAGENT_MAX_STEPS` / `AI_GREP_TOOL_TIME_BUDGET_MS`) を表に載せ `settings-reference.toml` を再生成 |
| `tsc` / `eslint` (ホスト) | 0 エラー |
| `pnpm test` (コンテナ) | 36 ファイル 462 件通過 (styleConventions / dimensionScale / hoverFeedback / focusVisible / translationKeys / important 含む) |
| 実画面 (無認証 dev、headless Chrome + CDP) | 1280 / 420 幅 × dark / light。バーの並びは ＋ (x=346) → チップ → モデル (x=1026) → 送信 (x=1182)。電話幅でも 1 行で送信が右端 (x=346/420)。`is-full` で枠と文字が warning 色 |
| 実チャット: フルアクセス (gemma4:e4b @ gpu1) | 1 ターン 47 秒で write_file (auto) → grep_files (1 件一致) → read_file 1-3 行 (番号付き) → edit_file_replace (`oldString` で送ってきた。auto、+1/−1) → read_file → delete_file (auto、バックアップ 1)。全部 `auto_approved=full_access` |
| 実チャット: 都度確認 | write_file が `pending_operation` (`preview.diff` 2 行) を返してターン終了 |
| 実チャット: todo + task | `todo_write` → `todo` イベント、`task` (agent=explore) が bonsai2 @ gpu2 で `list_files` ×2 → `subagent_done` (3 steps, 140 秒)、親が todo を completed に更新して報告をまとめた |

## 判断と残り

- **やらなかった**: `web_fetch` (SSRF と exfiltration の設計が別に要る)、bash 相当、Escape 正規化の replacer。
- **実機で通していない経路**: `ask` モードでサブエージェントが確認待ちを作り親へ持ち上げる分岐 (単体テストと読み合わせのみ)、
  「常に許可」(`auto_approved=always`) の実チャット (経路は `full_access` と同じ `settle_pending_result`)。
- 都度確認のテストで作った `/ai-chat-test-ask.txt` の確認待ちはサーバーに登録されたまま (実行していない)。
  `AI_PENDING_OPERATION_TTL_SECS` (6 時間) で消える。
- 子エージェントの `tool_trace` は親の `metadata.tool_trace` には入らない (ライブイベントだけ)。フロントの保存は
  ライブイベントから組んだ `toolTrace` を使うので表示上は問題ないが、`rawDetails` の詳細表示には子の分が出ない。
- bonsai2 (llama-server) は 1 ステップ 30〜80 秒かかる。並列にする価値があるのは別グループの行を混ぜたとき。

# AI チャットのエージェント強化 — 方針 (2026-09-20)

調査は [research/done/chat-agent-upgrade-2026-09-20.md](../../research/done/chat-agent-upgrade-2026-09-20.md)、実装の記録は [prs/chat-agent-upgrade-2026-09-20.md](../../prs/chat-agent-upgrade-2026-09-20.md)。

## 決めたこと

1. **権限は 2 段 + 「常に許可」**。`ChatRequest.permission_mode` = `ask` (既定) | `full`。
   `full` では確認待ちを作るツールを**その場で実行して結果をモデルに返し、ループを続ける**。
   `ask` の承認カードに「常に許可」を足し、押した操作種別 (`kind`) はそのブラウザセッションの間
   `auto_approve_kinds` としてリクエストに載せ、サーバーが同じ経路で即実行する (OpenCode の `always`)。
   どちらも `execute_pending_operation` を通すので、SHA-256 照合・バックアップ・read 強制はそのまま効く。
2. **管理者スイッチ `ai_chat_full_access_enabled`** (既定 true)。false なら `full` を `ask` に落とし、
   UI のチップは無効表示。設定チェーンは `image_upscale_enabled` と同じ 10 か所に 1 行ずつ。
3. **編集の一致は OpenCode の順で自動回復**: 完全一致 → 共通インデント剥がし (一致したら置換後にも
   ファイル側のインデントを付け直す。OpenCode はここまでしない) → 行 trim → 空白正規化 →
   錨 (先頭 / 末尾行 + 中間行の類似度)。どの戦略で当たったかを summary に残す。複数一致は行番号を列挙して返す。
   `oldString / newString / old_string / new_string / replaceAll` も受ける。
4. **承認カードに差分**。`pending.preview.diff` に unified 形式 (文脈 3 行、最大 160 行) を入れる。
   `write_file` の上書きも同様、新規作成は先頭を `+` で見せる。
5. **`read_file` に行範囲** (`start_line / end_line`、別名 `offset / limit`) と行番号表示。
   **`grep_files`** (正規表現、ディレクトリ・拡張子フィルタ、ACL は `check_visible`、走査上限・時間上限) を足す。
6. **`task` (サブエージェント) は LLM 行が 2 本以上あるときだけ公開**。`agent` = `explore` (読み取り系のみ) |
   `general` (task / todo_write / present_files 以外)。`model_id` 未指定なら親と別グループの行を選ぶ。
   `tasks[]` で最大 4 件を並列に回し、各子はその行のグループに GPU 優先クレームを立てる。
   子の確認待ちは、権限が許せば即実行、許さなければ子を止めて親の確認待ちとして返す。
   子のトレースは `agent_id` 付きの同じイベントで親の SSE に流し、UI が入れ子に畳む。
7. **`todo_write`** で作業リストを持たせ、UI にチェックリストで見せる。長い依頼の進捗が見える。
8. **入力欄をスクショの形に**: 角丸の枕に textarea、下段に `+` (添付) / 権限チップ / モデルチップ (▾) /
   送信 (丸)。ヘッダの `<select>` は撤去。音声は入れない。プレースホルダは「何でもどうぞ」。
9. **やらないこと**: `web_fetch` (SSRF と exfiltration の設計が別に要る)、bash 相当、Escape 正規化の
   replacer (JSON 引数では `\n` は既に実改行で届く)。

## 段

| 段 | 内容 | 状態 |
| --- | --- | --- |
| 1 | バックエンド: `permission_mode` / `auto_approve_kinds` / 即実行経路 / 管理者スイッチ (設定チェーン 10 か所) | ✅ 2026-09-20 `approval.rs`。ai_chat テスト 52 件 / tsc / registry OK |
| 2 | バックエンド: 編集の自動回復 5 戦略 + 差分プレビュー + `read_file` 行範囲 + `grep_files` + 単体テスト | ✅ 2026-09-20 `edit_match.rs` / `text_diff.rs` / `grep_tool.rs`。ai_chat テスト 75 件 |
| 3 | バックエンド: `task` (子ループ・並列・GPU クレーム・イベント) + `todo_write` + プロンプト更新 | ✅ 2026-09-20 `subagent.rs` / `todo_tool.rs`。ai_chat テスト 79 件 / registry OK |
| 4 | フロント: 入力欄の再構成、権限チップ、モデルチップ、「常に許可」、差分表示、todo、サブエージェントの入れ子、i18n、CSS、設定画面のトグル | ✅ 2026-09-20 vitest 462 件 / tsc / eslint 0 エラー。無認証 dev を CDP で撮影 (3 幅 × 2 テーマ) |
| 5 | 文書: `AI_Chat.md` / `ai-features.md` / `settings-reference.toml` / `async-setup.sh` の表、`prs/` に記録、この表を done へ | ✅ 2026-09-20 |

## 各段の検証

- 1〜3: コンテナで `cargo test ai_chat` (新規テスト: 即実行の分岐 / 5 戦略 / diff / 行範囲 / grep の上限 /
  task の行選択)。dev に release ビルドを入れて `rag-backend.service` を再起動し、実チャットで
  `full` の編集が 1 ターンで終わることを確認
- 4: ホストで `tsc` / `eslint`、コンテナで `pnpm test` (styleConventions / dimensionScale / hoverFeedback /
  focusVisible / translationKeys / important)。無認証 dev を headless Chrome + CDP でスクショし、
  入力欄がスクショの並びになっていることを見る
- 5: リンク切れ無し、`scripts/check-settings-registry.sh`

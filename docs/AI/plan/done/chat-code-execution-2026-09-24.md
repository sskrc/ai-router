# チャットのコード実行 (案 B: サーバー側コンテナ) — 実装方針 (2026-09-24)

調査: [research/done/chat-code-execution-2026-09-23.md](../../research/done/chat-code-execution-2026-09-23.md)。
3 案のうち **B (サーバー側コンテナ)** を採る。ユーザー指示:
**「書き込みには何らかの制限が必要である」**。

## 形

`run_code` ツールを 1 本足す。モデルが Python を書き、バックエンドが
`docker run --rm --network none --read-only` で走らせ、stdout と生成された図を
返す。図は **チャット添付ストア** に入れて id で参照する。

```
モデル → run_code(code, input_files?, save_outputs?)
          ↓
     バックエンド (root)
       1. ACL を通して input_files を一時ディレクトリへ複製  ← 読むのはバックエンド
       2. docker run (ネットワーク無し・rootfs 読み取り専用・非特権 uid)
       3. /workspace/out を回収 (件数・総バイト上限)
       4. 図を ai_chat_attachments に登録 → trace には id だけ
       5. save_outputs=true なら pending_operation を返す ← 確認を挟む
```

## 書き込みの制限 (指示への答え)

| 層 | 制限 |
| --- | --- |
| コンテナの中 | rootfs は `--read-only`。書けるのは `size=` 付き tmpfs の `/tmp` と、出力用 bind mount の `/workspace/out` だけ |
| 出力の量 | ファイル件数と総バイトに上限。超えたら切り捨てて「切り捨てた」と言う |
| 入力 | `:ro` bind mount。実体はバックエンドが ACL (`check_visible`) を通して複製したコピーで、storage そのものは見えない |
| ネットワーク | `--network none`。内部トークンは公開経路から uid を詐称できる万能鍵なので交渉の余地なし |
| 権限 | `--user 65534:65534` / `--cap-drop ALL` / `--security-opt no-new-privileges` / `--pids-limit` / `--memory` / `--cpus` |
| **storage への書き戻し** | **既定で不可** (`FS_CODE_SANDBOX_SAVE_ENABLED=false`)。有効にしても `save_outputs=true` を明示したときだけで、**必ず確認待ち操作**として返す。書くのはサンドボックスではなくバックエンドで、`check_writable` を通る場所へ、同名上書き禁止・件数/バイト上限つき |
| 機能ごと | `code_sandbox_enabled` が false なら `run_code` はツール定義にすら出ない |

## 段

| 段 | 内容 | 状態 |
| --- | --- | --- |
| 1 | サンドボックス像 (`deploy/code-sandbox/Dockerfile`) と設定チェーン | ✅ |
| 2 | 実行器 `common/code_sandbox.rs` (docker 起動・上限・タイムアウト・出力回収) | ✅ |
| 3 | `run_code` ツールの配線 (stdout まで) | ✅ |
| 4 | 図を添付ストアに入れ、チャットに出す | ✅ |
| 5 | `input_files` (ACL 経由の読み取り) | ✅ |
| 6 | `save_outputs` (確認待ち操作としての書き戻し) | ✅ |
| 7 | dev 実機で確認し、`prs/` に残す | ✅ |

実装内容は [prs/chat-code-execution-2026-09-24.md](../../prs/chat-code-execution-2026-09-24.md)。
段 7 で実機から出てきた 3 件 (入出力ディレクトリの分離・保存失敗で実行結果を捨てる・
図の二重表示) は直して入れた。

段 1〜6 の検証: `cargo test --lib` 449 件通過 / `cargo clippy --lib` 新規警告なし /
`scripts/check-settings-registry.sh` (a)(b)(c) すべて OK / `tsc --noEmit` 通過 /
`eslint` エラー 0 / 像を dev でビルドし、日本語ラベル付きの図が警告なしで出ることを確認。

## 段 1 — 像と設定

`deploy/code-sandbox/Dockerfile`: `python:3.13-slim` + numpy / pandas / matplotlib、
`MPLBACKEND=Agg`。`async-setup.sh` に `ensure_code_sandbox_image` を足し、
`CODE_SANDBOX_IMAGE` が無ければ `docker build` する。

設定は 2 種類に分ける。

- **UI トグルが要るもの** = `code_sandbox_enabled` の 1 つだけ。
  `image_upscale_enabled` と同じ 11 ファイルの鎖を通す
  (async-setup.sh / common/config.rs / stores/config_store.rs / common/app_config.rs /
  api/config.rs / main.rs / bootstrap/setup.rs / ai_chat/config.rs /
  frontend types/config.ts / UnifiedConfigForm.tsx / docs/settings-reference.toml)。
- **上限値** は env のみ (settings_table に行を足し、`common/env.rs` 経由で読む。
  `AI_CHAT_HISTORY_MESSAGES` と同じ流儀)。
  `FS_CODE_SANDBOX_IMAGE` / `_TIMEOUT_SECS` / `_MEMORY_MB` / `_CPUS` / `_PIDS` /
  `_TMPFS_MB` / `_MAX_OUTPUT_FILES` / `_MAX_OUTPUT_BYTES` / `_MAX_INPUT_BYTES` /
  `_SAVE_ENABLED` / `_RETENTION_HOURS`。

`scripts/check-settings-registry.sh` を通すこと。

## 段 2 — 実行器

`common/code_sandbox.rs` に閉じる。ai_chat から切り離すのは、後でノートブックや
ジョブから呼ぶかもしれないため。

- 一時ディレクトリは `RAG_DATA_DIR` 配下ではなく `std::env::temp_dir()`。
  出力ディレクトリは 0777 で作る (コンテナ側 uid 65534 が書くため)。
- `--name rag-code-<uuid>` を付け、`tokio::time::timeout` が切れたら `docker kill`。
- stdout / stderr は先頭 N 文字で切る (モデルの窓を守る)。
- docker が無い / 像が無いときは**縮退ではなく明示エラー**。黙って動かない機能は最悪。

## 段 3 — ツール配線

`ToolKind::RunCode` を足し、`schema.rs` の `base_tool_definitions` に
`code_sandbox_enabled` で切り替わる定義を置く。`tools.rs::dispatch_tool` に分岐、
`runtime.rs` の引数別名表に `"run_code" => ["code", "source", "script", "python"]`。
`prompt.rs` に「計算・集計・作図は run_code で」を 1 行。

## 段 4 — 図

trace は SQLite の JSON 列で、**1 列 512KB を超えると列ごと捨てられる**
(`ai_chat_store.rs` の `MAX_JSON_CHARS`)。base64 を trace に入れるのは不可。
`ai_chat_attachments` に `kind="image"` で登録し、
`GET /ai/chat/attachments/:id` で出す (既存の uid 検査・カスケード削除・掃除に乗る)。
そのために `dispatch_tool` に `Option<&TurnRecord>` を渡す。
ビジョン対応モデルには `llm_images` で base64 を直接渡す (SSE には出ない既存の口)。

## 段 5 — 入力

`input_files: string[]` を path / uuid で受け、`resolve_inode_by_path` +
`check_visible` を通してから一時ディレクトリへ複製。合計バイト上限。
ディレクトリは拒否。名前は `sanitize_filename_piece` 相当で正規化。

## 段 6 — 書き戻し

`save_outputs=true` + `output_parent_path` のとき、実行結果を持ったまま
`ToolResult::pending` で `kind="code_sandbox_save"` を返す。
`operations.rs::execute_pending_operation` に分岐を足し、
`state.metadata.import_file` + `FsEvent::FileCreated` で入れる (yt-dlp と同じ形)。
`FS_CODE_SANDBOX_SAVE_ENABLED=false` なら、そもそも引数を受け付けない。

## やらないこと

- 非同期ジョブ化 (`media_jobs` / `image_upscale_manager` 方式)。実行は数十秒で打ち切るので、
  ターン内同期で足りる。長時間の計算は別の話として後で。
- GPU の受け渡し。`--network none` と同じ理由で、まず最小の面から。
- Python 以外の言語。像を増やせば足せるが、まず 1 つ。

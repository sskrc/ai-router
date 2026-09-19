# 効率性の修正 (2026-09-19)

調査: [efficiency-audit-2026-09-19.md](../research/done/efficiency-audit-2026-09-19.md) /
方針と進捗: [efficiency-fixes-2026-09-19.md](../plan/done/efficiency-fixes-2026-09-19.md)。
検証は全部 `rag-system-dev` (写真 517 枚) で、数字はそこでの実測。

## 何を変えたか

### 段 1 — RAG インデックスの重複実行 (CAPTION 1 ファイル平均 3.4 回 → 1 回)

- `rag_index` のタスク id を `rag_index:<uuid>` に固定 (`workers/task_queue.rs`)。`TaskQueueStore::enqueue_with_outcome` は既存行の状態で分岐:
  pending は payload 更新のみ / running・waiting は `rerun = 1` / failed は復活。`complete()` は `rerun = 1` の行を消さず 1 回だけ pending に戻す。
- reconcile パスは id が生きているファイルを飛ばす (`in_flight` として集計)。
- `metadata/uuid/{uuid}` 応答に `mtime_ns` と `rag_index_state` を載せ、ワーカーは status=ok かつ size/mtime 一致なら SKIP。
  ack (`tasks/complete`) に読んだときの `(indexed_size, indexed_mtime_ns)` を添えて刻む。
- マイグレーション `0002_task_queue_rerun.sql`: `rerun` 列、claim 用索引 `idx_task_queue_claim_order`、旧 `idx_task_queue_claim` の削除。

### 段 2 — イベント経路の重複

- `photo_preview_worker`: 生の FileCreated / Modified / Renamed の腕を外し (permit を持って 3 秒 sleep していた)、
  `fresh_cached_photo_preview` で stat してから "generating" を書く。
- `ensure_media_metadata`: uuid 単位の非同期ロックで exiftool / ffprobe の同時二重起動を止める。
- サムネイルの向き: JPEG (APP1 Exif) / TIFF は `exif_orientation::read_orientation_from_bytes` で自前解析、他形式だけ exiftool。
- 起動時の写真スキャン: blob / size / mtime / filename が同じで ready・skipped (または queued・metadata でタスクが生きている) asset は
  upsert も enqueue も AssetChanged も出さない。`photo_index` の id も `photo_index:<uuid>` に固定。

### 段 3 — 起動ベンチマークと Python ワーカー

- `startup_benchmarks`: 結果を `system_kv` (`startup_benchmarks_snapshot`) に seed スナップショットの JSON を署名として永続化。
  `RAG_STARTUP_BENCHMARKS` = `auto` (既定: 署名一致 & 7 日以内なら再利用) / `always` / `off`。
  **既存バグ修正**: AI ワーカーへ backend 用トークンを送っていた (`state.internal_token` → `state.ai_internal_token`)。
  401/403 は待たずに項目を失敗させる (以前は 900 秒ポーリング)。
- `photo_index_worker`: face / CLIP へ送る前に長辺 1536px 超の画像を 1 回デコードして向きを正し JPEG で送る。
- `face_worker.py`: JPEG は縦横比に合わせた `draft` で縮小デコード、`exif_transpose` は Orientation≠1 のときだけ、`convert("RGB")` は非 RGB のときだけ、
  BGR は `ascontiguousarray`、phash は `reduce` → LANCZOS、埋め込みはバッチ 1 回の `.cpu()`、`register_heif_opener` は 1 回。
- `ai_worker_common.py`: fadvise の対象を `AI_WORKER_MODE` 自身のキャッシュディレクトリに限定、5 秒以内の再実行を抑止。

### 段 4 — 固定費

- `ConfigStore::load()` を RwLock キャッシュに (save で無効化)。
- `TaskQueue` に `Notify`: `claim_or_wait` / `wait_for_work`。API の claim 長ポーリングは 250 ms → 通知 or 5 秒、photo_index_worker のアイドル待ちも同様。
  claim は pending が無いときだけ期限切れ lease を回収。`claim_many(queue, n)` で 128 claim → 1 トランザクション。
- rebuild sweep は pool が 2 つ以上あるグループが無ければ走らない (`Storage::has_mirror_groups`)。cursor 永続化は 16 ページごと。
- FUSE の `#[instrument]` 13 箇所を `level = "debug"`。
- thumbnail / preview / mirror-sync の broadcast 受信ループは mpsc (8,192) へ渡すだけにし、permit 待ちと blocking 処理は別タスク。

### 段 5 — メモリ

- `backend.env` にも `MALLOC_ARENA_MAX=2`。`common/mem.rs::trim_heap_throttled` (5 秒に 1 回) をサムネイル / プレビュー / photo_index バッチ /
  RAG ワーカーのモデルアンロード後に呼ぶ。
- `units.rs` の原本 clone 削除・`to_rgb8` 条件化、`whisper.rs` は WAV を `ReaderStream` で送る。
- `rag_search.rs`: `LexicalPayload` / `VariantTokens` でヒットごと・variant ごとに 1 回だけ小文字化 / tokenize。
- `log_chat_trace` の payload はクロージャで遅延構築。

### 段 6 — N+1

- 人名展開は名前一致 → 可視性の順。
- `MetadataStore::list_descendant_files` (inode_paths の PK 範囲 1 クエリ) で部分木の `rag_repath` を積む。
- `list_files` ツールは dir path 1 回 + `dir/name`、`max_entries` で先に切る。
- `ensure_ollama_model_available` (chat / worker) に 60 秒キャッシュ。

### 段 7 — ビルド・依存

- Cargo: `image` を必要なデコーダだけ (rav1e / exr / rayon が消える)、`ldap3` を `tls-rustls` (openssl-sys と CI の apt が消える)、
  `rayon` / `dotenvy` / `humantime` 削除、`bzip2 0.6`、`[profile.release] lto = "thin", strip = "debuginfo"`。CI は `cargo build` → `cargo check --bins`。
- フロント: `build.copyPublicDir = false` + `target es2022`、tsx プレビュー用ランタイムの入れ子ビルドをキャッシュ、import 0 件の npm 依存 9 つ削除。
  `async-setup.sh build_frontend` は入力のハッシュで skip し、`public/` は `dist/` へ hardlink。

## 再実測 (rag-system-dev、2026-09-19)

| 項目 | 前 | 後 |
| --- | --- | --- |
| 新規 1 ファイルの CAPTION 実行回数 | 平均 3.4 回 (最大 8) | **1 回** |
| 再起動時の写真スキャン | `indexed=515 queued=515` (face/CLIP 全件再投入) | `indexed=0 queued=0 unchanged=517` |
| 再起動直後のプレビュー生成トリガ | 964 件 / 20 分 | **0** |
| 新規 1 枚のプレビュートリガ | 3 回 | **1 回** |
| 起動ベンチマーク | 毎起動で全モデル読み込み (実際は 403 で 30 分停滞) | 約 60 秒で 6 項目完了 → 以後は永続結果を再利用 |
| アイドル時の writer トランザクション | 351 / 分 | **96 / 分** |
| FUSE 操作の INFO ログ | 1 操作 1 行 | 0 |
| backend の匿名メモリ | 773 MB (inodes 518、arena 25 個 709 MB) | 大画像 150 枚処理後 **35 MB** (ピーク 137 MB、arena 1 個) |
| Cargo.lock | 503 パッケージ | **463** |
| バイナリ (release) | fs 53.2 MB / rag_index_worker 21.1 MB | **48.0 MB / 14.4 MB** |
| `dist/` | 492 MB (public のコピー込み) | **41 MB** (+ hardlink) |
| Python 12 MP JPEG のデコード | 4000×3000 フル | 2000×1500 (`draft`) |

テスト: Rust lib 306 件 / Python unittest 69 件 / フロント vitest 456 件・lint 0 error・tsc。

## 見送ったもの (remaining.md に W-22〜W-24)

- RAG ワーカーが 6 キューを順に長ポーリングする構造 (残る 96 txn/分の大半)。
- `rand 0.8 → 0.9`、`sha1` / `hmac` の重複版 (API 変更・RC 版)。
- FsEvent fan-out の 1 dispatcher 化 (受け手 7 本が同じ inode を引く)。

## 運用メモ

- 既存 DB は起動時にマイグレーション 0002 が自動適用される。dev だけは 0002 を先に当ててから DROP INDEX を追記したので手で落とした。
- `MALLOC_ARENA_MAX` は `async-setup.sh` の `write_backend_env` が書く。再セットアップ前の環境では `/etc/rag-system/backend.env` に無い。
- ベンチマークを毎回走らせたい環境は `RAG_STARTUP_BENCHMARKS=always`。

# 効率性の監査で出た問題を全部直す (2026-09-19)

元の調査: [efficiency-audit-2026-09-19.md](../../research/done/efficiency-audit-2026-09-19.md)。実装の記録: [prs](../../prs/efficiency-fixes-2026-09-19.md)。
項目番号 (A-1 など) はそちらのもの。ここには**どう直すか**と進捗だけを書く。

**順番の理由**: 重複実行 (GPU 時間がそのまま無駄) → イベント経路 → 起動と Python → 固定費 → メモリ → N+1 → ビルド。
Rust の変更は段ごとに `rag-system-dev` で `cargo test --lib` と `cargo build --release --bin fs` を通し、
サービスを再起動して実測 (journal / audit_logs / smaps) を取り直してから ✅ を付ける。

## 進捗

| 段 | 内容 | 状態 |
| --- | --- | --- |
| 1 | RAG インデックスの重複実行を止める (A-1) | ✅ 2026-09-19 |
| 2 | イベント経路の重複 — プレビュー / exiftool / 起動スキャン (A-2, A-3, A-5) | ✅ 2026-09-19 |
| 3 | 起動ベンチマークと Python ワーカー (A-4, A-6, A-7) | ✅ 2026-09-19 |
| 4 | 固定費 — 設定キャッシュ / claim の通知化 / rebuild / FUSE ログ (B-1〜B-4) | ✅ 2026-09-19 |
| 5 | メモリ — glibc arena / 一時確保 (C-1, C-2) | ✅ 2026-09-19 |
| 6 | N+1 (D) | ✅ 2026-09-19 |
| 7 | ビルド・依存 (E) | ✅ 2026-09-19 |
| 8 | 記録 — prs / research と plan を done へ | ✅ 2026-09-19 |

---

## 段 1. RAG インデックスの重複実行を止める (A-1)

3 つの原因をそれぞれ塞ぐ (1 つで止まるが、残りは別経路の保険になる)。

- [x] **1a タスク id を決定的にする**: `rag_index` は `rag_index:<uuid>`。event worker / reconcile / 手動再インデックスの全経路
      ([`rag_event_worker.rs:389`](../../../../apps/backend-rs/src/workers/rag_event_worker.rs#L389)、
      [`rag_reconcile_worker.rs:170`](../../../../apps/backend-rs/src/workers/rag_reconcile_worker.rs#L170)、`api/` の再インデックス)。
- [x] **1b enqueue の衝突規則を変える** ([`task_queue_store.rs:63-85`](../../../../apps/backend-rs/src/stores/task_queue_store.rs#L63-L85)):
      `pending` の行には触らない / `running` の行は `rerun = 1` を立てるだけ (実行中の内容が古い可能性があるので、完了時に 1 回だけ pending に戻す) /
      `failed` の行は復活。`complete()` は `rerun = 1` なら削除せず pending に戻す。列追加はマイグレーション `0002`。
- [x] **1c reconcile は既にタスクがあるファイルを飛ばす**: id で `task_queue` を見て、あれば `queued` に数えず skip。
- [x] **1d ワーカー側の鮮度チェック**: `metadata/uuid/{uuid}` の応答に `rag_index_state` (status / indexed_size / indexed_mtime_ns) を載せ、
      ワーカーは `status == ok` かつ size / mtime が一致し、payload に `force` が無ければ SKIP で完了する。
      手動再インデックスの経路は `force: true` を付ける。
- [x] **1e 検証**: `task_queue_store` のテスト (pending に対する enqueue が no-op / running に対する enqueue は rerun / complete が rerun を pending に戻す)、
      reconcile のテスト (pending があれば skip)。dev で再デプロイし、次の reconcile パスが `queued=0` になること、
      新規アップロード 1 件の CAPTION が 1 回であることを audit_logs で確認。
      **結果 (2026-09-19 21:05 JST)**: `effi-test-1.jpg` を FUSE 経由で作成 → タスク id `rag_index:7bcabfee-…`、
      CAPTION 1 回、`rag_index_state` に ns 精度の mtime が刻まれた。event worker は同じファイルに 2 回 enqueue したが
      (create + modify)、キューの行は 1 本。lib テスト 298 件パス。

## 段 2. イベント経路の重複 (A-2, A-3, A-5)

- [x] **2a プレビューワーカー** ([`photo_preview_worker.rs`](../../../../apps/backend-rs/src/workers/photo_preview_worker.rs)):
      生の `FileCreated / FileModified / Renamed` の腕は**外した** (photo_event_worker が upsert 後に出す `AssetChanged("filesystem_event")` が
      本来のトリガで、生イベント経路は 3 秒 sleep と permit 占有しか足していなかった) /
      `ensure_cached_photo_preview` の前に `fresh_cached_photo_preview` で stat し、現行なら "generating" / "ready" の書き込みも broadcast もしない。
- [x] **2b `ensure_media_metadata` の in-flight guard**: uuid 単位の `Mutex<HashSet>` (thumbnail_worker の `InflightGuard` と同型) で、
      同じファイルのプローブが同時に 2 本走らないようにする。2 本目は 1 本目の完了後に freshness 判定で返る。
- [x] **2c サムネイルの向き**: 読み込み済みバイト列から JPEG (APP1 Exif) / TIFF ヘッダの Orientation を自前で読み
      (`exif_orientation::read_orientation_from_bytes`、テスト 3 件)、自前解析できない形式だけ exiftool に落とす。
      `media_metadata.orientation` 経由は採らなかった — サムネイルワーカーにストアを配線するより、手元のバイト列を読む方が短い。
- [x] **2d 起動スキャン** ([`assets.rs:508-570`](../../../../apps/backend-rs/src/api/photos/assets.rs#L508-L570)):
      既存 asset を ino で引き、blob / `size` / `modified_at` / `filename` が同じで状態が ready・skipped (または queued・metadata でタスクが生きている)
      なら upsert も enqueue も `AssetChanged` も出さない。**実測で判明した追加事実**: 従来は毎起動で全 asset を "metadata" に戻し
      face/CLIP の photo_index タスクを全件 (dev で 515 件) 再投入していた。photo_index の id も `photo_index:<uuid>` に固定。
      `virtual_path` は比較しない (従来の `ensure_media_metadata` の鮮度判定も path を見ておらず、挙動を変えない)。
- [x] **2e 検証**: `cargo test --lib` 301 件パス。dev で再起動 → `photo index scan complete indexed=0 queued=0 unchanged=516`
      (前回起動は `indexed=515 queued=515`)、起動後の `cached a preview` **0** (前回は 964 件)、新規アップロード 1 件で
      `cached a preview` **1 回** (前回は 3 回)。

## 段 3. 起動ベンチマークと Python ワーカー (A-4, A-6, A-7)

- [x] **3a 起動ベンチマーク**: 結果スナップショットを `system_kv` に (バイナリ版 + AI 関連設定の署名つきで) 永続化し、
      起動時は署名が一致するスナップショットが無いときだけ実行、設定保存時は署名が変わったときだけ実行。
      `RAG_STARTUP_BENCHMARKS` (`auto` 既定 / `always` / `off`) を settings_table に 1 行追加し、`docs/settings-reference.toml` を再生成。
      **実装中に見つけた既存バグも同時に修正**: ベンチマークは AI ワーカーに backend 用の `FS_INTERNAL_API_TOKEN` を送っていた
      (ワーカーが検査するのは `FS_AI_INTERNAL_API_TOKEN`)。2 本が異なる環境では 403 になり、readiness 待ちが項目ごとに **15 分**
      ポーリングしていたので、鎖は事実上完了せず (dev で実測: yomitoku で `running` のまま 9 分以上)。`state.ai_internal_token` に直し、
      401/403 は待たずに項目を失敗させる。
- [x] **3b Rust → Python の画像**: face / clip へ送る前に長辺 1536px 以下の JPEG に縮小する。RAG 側の縮小関数を共用。
- [x] **3c Python の画像パス** ([`face_worker.py`](../../../../apps/ai-worker/face_worker.py)): JPEG は `Image.draft` で縮小デコード /
      `convert("RGB")` は読み込み時の 1 回だけ / `register_heif_opener` は import 時の 1 回だけ / BGR は `np.ascontiguousarray` /
      phash は `reduce` で縮めてから LANCZOS / 埋め込みは `.cpu()` 1 回で `tolist()`。
- [x] **3d fadvise の範囲** ([`ai_worker_common.py:286-312`](../../../../apps/ai-worker/ai_worker_common.py#L286-L312)):
      `AI_WORKER_MODE` に対応するキャッシュディレクトリだけを対象にし、同一アンロード内で 2 回走らない。
- [x] **3e 検証**: Python unittest 69 件パス (venv に pytest は無く `python -m unittest discover -s tests`)。draft の実測:
      4000×3000 JPEG → 2000×1500 でデコード、Orientation=6 付きは 1500×2000。Rust lib テスト 303 件 (downscale 2 件を追加)。
      dev: トークン修正後は鎖が **約 60 秒で全 6 項目 operational** → `system_kv` に永続化 → 再起動で
      `startup benchmarks: reusing persisted results (models and endpoints unchanged) items=6`。

## 段 4. 固定費 (B-1〜B-4)

- [x] **4a `ConfigStore` のキャッシュ**: `RwLock<Option<Arc<Config>>>` を持ち、`load()` はキャッシュがあれば返す。`save()` / 削除系で無効化。
- [x] **4b claim の通知化**: `TaskQueue` に `tokio::sync::Notify`。`enqueue` / `spawn_children` / `release` / `fail` / `complete` (rerun) で通知。
      API の長ポーリング ([`api/tasks.rs:57-94`](../../../../apps/backend-rs/src/api/tasks.rs#L57-L94)) と photo_index_worker のアイドル待ちは
      `notify` と timeout の `select!` (`claim_or_wait` / `wait_for_work`。waiter は claim の**前**に登録するので取りこぼさない)。
      期限切れ lease の回収は「pending が見つからなかったときだけ」に変えた (時間ではなく必要性でゲート。`expired_lease_is_reclaimed` の
      テスト意味論を保つ)。
- [x] **4c claim の ORDER BY**: マイグレーション `0002` で `(status, queue, created_at, id, available_at)` の索引を足し、
      `EXPLAIN QUERY PLAN` に `TEMP B-TREE` が出ないことをテストで固定。**旧索引 `idx_task_queue_claim` は落とす** —
      両方あると planner は旧索引 + TEMP B-TREE を選び続けた (EXPLAIN で実測)。dev は 0002 適用後に編集したので手で DROP した。
- [x] **4d `claim_many(queue, n)`**: 1 トランザクションで n 件。photo_index_worker のバッチ取得で使う。
- [x] **4e rebuild_worker**: ミラーグループに pool が 2 つ以上あるときだけ sweep。cursor の保存は 16 ページに 1 回。
- [x] **4f FUSE のログ**: `#[instrument(level = "debug")]`。
- [x] **4g recv ループのブロッキング解消**: thumbnail / preview / rebuild は受信を mpsc に退避して別タスクで処理 (Lagged を出さない)。
- [x] **4h 検証**: `cargo test --lib` 305 件パス。dev のアイドル時 writer acquisitions: **351/分 → 96/分** (−73%)。
      `stat` / `ls` を FUSE 経由で叩いても `fs::vfs::fuse` の INFO 行は 0。残る 96/分の大半は RAG ワーカーが 6 キューを
      **順に** 長ポーリングする構造 (キューごとに claim_or_wait を 1 回ずつ = 20 秒に約 12 txn) で、複数キューを 1 回の
      claim にまとめるにはワーカー側ループの再設計が要るため見送り (remaining.md へ)。

## 段 5. メモリ (C-1, C-2)

- [x] **5a glibc arena**: settings_table に `MALLOC_ARENA_MAX|cb|2|...` (backend.env にも) — 既存の ai-worker 行と統合。
      `common/mem.rs` に `trim_heap()` (`libc::malloc_trim(0)`、glibc のみ) を置き、サムネイル / プレビュー / photo_index のバッチ完了と
      RAG インデックスの stage 終了で呼ぶ。
- [x] **5b 一時確保**: [`units.rs:436`](../../../../apps/backend-rs/src/workers/rag_index_worker/units.rs#L436) の `clone()` 削除、`to_rgb8()` は非 RGB8 のときだけ /
      [`whisper.rs:373-378`](../../../../apps/backend-rs/src/workers/rag_index_worker/whisper.rs#L373-L378) は `Body::wrap_stream` でファイルから流す。
- [x] **5c rag_search のスコアリング**: variant ごとの tokenize を 1 回、payload の小文字化はヒットごとに 1 回にして全 variant で共有。
- [x] **5d チャットのトレース**: `log_chat_trace` の引き数構築を `trace_enabled()` の内側へ。
- [x] **5e 検証**: `cargo test --lib` 305 件パス。dev で `MALLOC_ARENA_MAX=2` を backend.env に入れて再起動し、
      3000×2000 のノイズ JPEG 150 枚を FUSE 経由で投入 (サムネイル 179 件 + プレビュー 150 件 + face/CLIP 用の縮小)。
      **RssAnon: 起動直後 16 MB → 処理中ピーク (VmHWM) 137 MB → 完了後 35 MB で安定**。64 MB 境界の arena 領域は 1 個 (21 MB)。
      監査時は inodes 518 行で匿名 773 MB (arena 25 個 709 MB) だった。同一条件ではない (旧プロセスは 2 日稼働) が、
      ピークの 4 分の 1 まで戻ることは確認できた。

## 段 6. N+1 (D)

- [x] **6a 人名展開** ([`rag_search.rs:1413-1428`](../../../../apps/backend-rs/src/ai_chat/rag_search.rs#L1413-L1428)): 名前が一致した人物だけ可視性を見る。
- [x] **6b ディレクトリ rename / ACL 変更の子孫列挙**: `MetadataStore` に `list_descendant_files(dir_ino)` を足し (inode_paths の前置一致 1 クエリ)、
      [`rag_event_worker.rs:229-261`](../../../../apps/backend-rs/src/workers/rag_event_worker.rs#L229-L261) の readdir + get_inode を置き換える。
- [x] **6c `list_files` ツール**: `take(max_entries)` を先に、path は親 path + name で組む。
- [x] **6d `/api/show` のキャッシュ**: `ensure_ollama_model_available` (chat 側 / worker 側の 2 実装) に (base_url, model) キーの 60 秒キャッシュを
      置いた。ターンやバッチに状態を配線せず同じ効果になる (40 ステップ / 1 バッチは 60 秒の窓に収まる)。
- [x] **6e 検証**: `cargo test --lib` 306 件パス (`list_descendant_files` の範囲クエリのテストを追加: `/a` 配下だけ・`/ab` を巻き込まない・上限・未知の dir は None)。

## 段 7. ビルド・依存 (E)

- [x] **7a `[profile.release]`**: `lto = "thin"`、`strip = "debuginfo"` (`codegen-units` は開発ビルド時間を守るため既定のまま)。
- [x] **7b Cargo.toml**: `image` を `default-features = false` + 使う形式だけ (png jpeg webp tga tiff ico hdr dds gif bmp pnm qoi ff) /
      `ldap3` を `default-features = false, features = ["sync", "tls-rustls"]` / `rayon` `dotenvy` `humantime` を削除 /
      CI の `libssl-dev pkg-config` 行を削除。Cargo.lock **503 → 463** パッケージ。rav1e / ravif / exr / openssl-sys / native-tls が消えた。
      代償: ldap3 0.11 は rustls 0.21 系を要求するので reqwest の rustls と 2 版になる (C ライブラリ依存よりは軽い)。
- [x] **7c 重複バージョン**: `bzip2 0.4 → 0.6` (API 互換、そのままコンパイル)。`rand 0.8 → 0.9` と `sha1` / `hmac` は API 変更
      (`thread_rng` → `rng` / digest 0.11 は RC) を伴うので見送り、remaining.md へ。
- [x] **7d `pnpm build` のゲート** ([`async-setup.sh` `build_frontend`](../../../../async-setup.sh)): 入力 (`src/ preview-runtime/ index.html vite.config.ts
      package.json pnpm-lock.yaml tsconfig*.json`) を `find | sha256sum` で束ねたマーカー (コンテナ内では git が使えないので git は使わない) で skip。
      `build.copyPublicDir: false` + `build.target: 'es2022'` にし、ビルド後に `public/` を `dist/` へ hardlink (`cp -al`、別 FS なら copy)。
      dist は **492 MB → 41 MB** (public 分は hardlink)。
- [x] **7e lucide 入れ子ビルド**: 出力を `node_modules/.cache/tsx-preview-runtime/<react / react-dom / lucide-react / vite の版 + エントリ内容の sha>/` に
      キャッシュ。実測の短縮は約 2 秒 (49.6 s → 47.5 s) — 全体はメインバンドルが支配的で、入れ子ビルドは想定より軽かった。
- [x] **7f npm 依存**: 9 つ削除 (`@cornerstonejs/core` / `tools` / `dicom-image-loader`、`dicom-parser`、`@ruffle-rs/ruffle`、`v86`、`webaudiofont`、
      `chiptune3`、`@emulatorjs/cores`)、`@types/three` を devDependencies へ、`@types/uuid` 削除、`FileUploadProvider` は `crypto.randomUUID`。
      **`uuid` 本体は残す** — ベンダリング済みの `src/lib/utaformatix-core/utaformatix-core.mjs` が import しており、監査の「2 ファイル」は .mjs を数え落としていた
      (Rollup がビルドで検出)。lockfile はコンテナで `pnpm install --no-frozen-lockfile`。
- [x] **7g CI**: `cargo build` を `cargo check --bins` に (テストが lib をコンパイルする)。
- [x] **7h 検証**: コンテナで Rust lib テスト 306 件 (新 feature 構成で再コンパイル) / `pnpm build` 2 回 (49.6 s / 47.5 s、dist 41 MB) /
      `pnpm test` 34 ファイル 456 件 / `pnpm lint` 0 error (258 warning は既存 baseline) / `tsc -b` OK。

## 段 8. 記録

- [x] `prs/efficiency-fixes-2026-09-19.md` に変更内容と再実測値
- [x] research → `done/`、この文書 → `done/`。見送った項目は `remaining.md` の W-22 (6 キュー順次長ポーリング) / W-23 (rand・sha1・hmac) / W-24 (dispatcher 化)

# メディア派生生成の一本化と ffmpeg ジョブの優先度キュー (2026-09-16)

## きっかけ

動画 1 本のアップロードで、同一入力・同一出力の ffmpeg が 10 本並走した。

- 親は全部バックエンド 1 プロセス。`-i <uuid> ... -f webm photo-previews/.<uuid>.webm.<rand>.tmp` が 10 本、
  最後に同じ最終パスへ rename するので 9 本は捨てられる。
- Caddy ログに `/api/fs/photos/assets/502/preview?v=0` が 205〜317 秒ハングしたまま 6 本。
  `Range: bytes=0-`、Referer は FileExplorer のプレビューオーバーレイ。
- プレビューキャッシュに死んだ ffmpeg の `.tmp` が 18 個残留。

原因は 3 つ重なっている。

1. `ensure_cached_photo_preview` に in-flight の重複排除がない。
2. `preview_asset` (HTTP) がハンドラ内で同期変換する。数分ブロックするのでブラウザが再要求し、
   **リトライ 1 回 = 新しい全編トランスコード 1 本**になる。
3. フロントの `previewSourceUrl` が `derivative_status` を見ずに `<video src>` へ渡す。

## 方針

- **派生生成 (サムネイル / プレビュー / HEIC 高品質 / 顔クロップ) はアップロード処理の一環**とし、
  FsEvent 駆動のワーカーだけが作る。HTTP ハンドラはキャッシュを出すだけ (無ければ 404)。
- ffmpeg を起動する経路は全部 **1 つの優先度ゲート**を通す。優先順位は
  `変換(画像) > 変換(動画/音声) > サムネイル > プレビュー > RAG/インデックス抽出`。
- ユーザーが UI で明示的に流す変換ツールが最優先。画像変換はすぐ終わるのでその中でも最優先。

## 進捗

### バックエンド

| # | 項目 | 状態 |
|---|------|------|
| 1 | `workers/media_jobs.rs`: 優先度付き admission ゲート (新規) | ✅ |
| 2 | `ffmpeg_worker`: 自前 semaphore を廃してゲート経由に。画像/メディアで優先度を分ける | ✅ |
| 3 | `preview.rs`: 出力パス単位の singleflight | ✅ |
| 4 | `preview.rs`: `preview_asset` をキャッシュ配信のみにする | ✅ |
| 5 | `preview.rs`: `high_quality_asset` をキャッシュ配信のみにする | ✅ |
| 6 | `preview.rs`: `get_face_thumbnail` をキャッシュ配信のみにする | ✅ |
| 7 | `preview.rs`: `regenerate_asset_preview` はキャッシュ破棄 + イベント発火のみ (202) | ✅ |
| 8 | `files.rs`: サムネイル HTTP ハンドラの生成フォールバックを削除 | ✅ |
| 9 | 顔クロップをインデックスパイプライン (`apply_index_result`) で生成 | ✅ |
| 10 | `photo_preview_worker`: 再生成要求イベントを処理 | ✅ |
| 11 | `thumbnail_worker` / `photo_preview_worker` / RAG 抽出をゲート経由にする | ✅ |
| 12 | 起動時に孤児 `.tmp` を掃除 | ✅ |
| 13 | 設定 `FS_MEDIA_JOB_SLOTS` を設定レジストリに追加 | ✅ |

### フロントエンド

| # | 項目 | 状態 |
|---|------|------|
| 14 | `FullPreviewOverlay`: 未完成のプレビュー URL を `<video>`/`<img>` に渡さない | ✅ |
| 15 | サムネイル 404 を「まだ無い」として扱い、再取得ループにしない | ✅ |

### 生成経路を消したことで必要になったもの

リクエストで生成していたのは、取りこぼしを隠す保険でもあった。消すなら代わりが要る。

| # | 項目 | 状態 |
|---|------|------|
| 19 | サムネイルの取りこぼし回収パス (`start_thumbnail_reconcile_worker`) | ✅ |
| 20 | サムネイル完成時に `AttributesChanged` を発火し、一覧の `<img>` を張り替える | ✅ |
| 21 | 顔クロップは `apply_index_result` が焼く (旧: ハンドラが焼いていた) | ✅ |

プレビュー/HEIC は起動時の `run_photo_index_scan` が全アセットに `index_scan` を撒くので、
それがそのまま回収パスになっている (新規に作る必要はなかった)。

### 検証

| # | 項目 | 状態 |
|---|------|------|
| 16 | `cargo test` (292 passed) / `cargo clippy` (新規警告なし) | ✅ |
| 17 | `pnpm test` (394 passed) / `tsc` / `eslint` | ✅ |
| 18 | 実機: 動画アップロードで ffmpeg が重複しないこと | ✅ |

### 実機での確認結果 (rag-system-dev)

104MB の webm を 1 本置いた場合:

- プレビュー変換は **1 本だけ**。同時刻に 4 件のトリガが来たが (`cached a preview` が 4 行)、
  singleflight が 1 回の変換に畳んだ。以前はこれが 4 本の ffmpeg になっていた。
- サムネイルは 1 回。
- プレビュー未生成の状態で `/preview` を 8 回叩く → 全部 **404 が 1ms 以内**、ffmpeg は 0 本。
  以前は 8 回のリクエストが 8 本の全編トランスコードだった。
- 再生成 POST は **202 を 1.4ms** で返し、変換はワーカー側で 1 本走る。
- 起動時のスイープが孤児 `.tmp` を 24 個回収。
- 起動ログ: `media job gate: convert(image) > convert(media) > thumbnail > preview > index slots=6`
- 変換ツール (画像→png) はキュー経由で約 2 秒で完了。

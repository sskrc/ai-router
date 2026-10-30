# research/open の優先する修正 (2026-10-26)

方針: [open-research-priority-fixes-2026-10-26.md](../plan/done/open-research-priority-fixes-2026-10-26.md) (段 10 だけは [open-research-priority-fixes-remaining-2026-10-26.md](../plan/done/open-research-priority-fixes-remaining-2026-10-26.md) に分けた)。
調査: [pid-namespace-sigterm-2026-10-19.md](../research/done/pid-namespace-sigterm-2026-10-19.md)・[security-leftovers-remaining-2026-10-19.md](../research/done/security-leftovers-remaining-2026-10-19.md)・[security-review-chat-features-remaining-2026-10-24.md](../research/done/security-review-chat-features-remaining-2026-10-24.md)・[architecture-review-remaining-2026-10-19.md](../research/done/architecture-review-remaining-2026-10-19.md)。残りは [security-leftovers-remaining-2026-10-26.md](../research/done/security-leftovers-remaining-2026-10-26.md) と [architecture-review-remaining-2026-10-26.md](../research/open/architecture-review-remaining-2026-10-26.md)。

## 入ったもの

| 段 | 何を変えたか | どこ |
| --- | --- | --- |
| 1 | `process::stop_requested` (SIGTERM・SIGINT を待つ) を足した。インデックスワーカーは、受けたら取っていたタスクと GPU の保持をバックエンドへ返し (`reset_worker`・`release_holder`、10 秒まで)、作業用のディレクトリを消して終了コード 0 で終わる。whisper は `with_graceful_shutdown` で新しい接続を止め、走っている文字起こしを 5 秒だけ待って終わる (子は `kill_on_drop`)。呼び手 (バックエンド) には、切れた接続として届く。方針の「503 で返す」は入れていない: 呼び手は接続の失敗を、もともと失敗として扱って次の機会にやり直すので、足しても動きが変わらない。`PrivatePIDs=yes` はそのまま。番人: 2 つの本体が `stop_requested` を待つこと | `core/src/process.rs`、`core/src/whisper_service/mod.rs`、`src/workers/rag_index_worker/mod.rs` |
| 2 | ループバックの守りに、AI サービスのポートごとの「持ち主の表」を足した (`guard_owner_table`)。lo への SYN で、宛先がそのポートなのに、受ける socket の cgroup が持ち主のユニットのものでなければ reset で断る。対象は `deploy/ai-services.json` の ai-worker と whisper の全部 (8601〜8606) と埋め込みサーバー (6900)。ユニットの `ExecStartPre=+nft -f owner-<名前>.nft` で、始まるたびに読み直す。あわせて 45 の 2 つ: AI ノードの `static.nft` が古い `rag_office_guard` の表を消す。coolwsd の既定の `net.post_allow` が 8 件を超えたらセットアップを止める (読めないときは警告) | `setup/container/90-loopback-guard.sh`・`85-users-and-storage.sh` (印の定数)・`95-units.sh`・`30-support-services.sh`・`99-main.sh` (`apply-config` が owner の表を読み手に結ぶ)、`core/src/setup_script.rs` (試験) |
| 3 | 字幕の翻訳の既定 (割り当てが無いとき) は、チャットの行のうち**この機械の行**だけにした。別のノード・ホスト型 API の行は、管理者が割り当てたときだけ。行が無いと 503 `unavailable` が返り、プレイヤーは「訳すモデルが無い。管理者が設定の AI バックエンドで割り当てると使える」と出す | `core/src/ai_backends.rs`、`src/api/subtitle_translate.rs`、フロント `useSubtitleTranslation.ts`・`TranslatedCaption.tsx`・`TranscriptPanel.tsx`・locales |
| 4 | 警告 (`settings.aiBackends.url.publicWarning`) は、生成の 2 系統にだけ出ていた。内部トークンが付く全部の系統 (ai-worker・whisper・tts・separation・image-gen・music-gen) に広げた。判定は行の答えの `reach` (バックエンドの `row_reach`) | `ConnectionFields.tsx`、`BackendRowCard.test.tsx` |
| 5 | SearXNG・Collabora の cool.html の中継・Nominatim・Google の token・バックエンド自身の門の応答を、名前を付けた上限 (4 MiB・2 MiB・512 KiB・256 KiB・1 MiB) の `read_capped` 系にした。番人 `no_reply_is_read_without_a_limit_anywhere` が、全部のファイルの reqwest の `.json()`・`.text()`・`.bytes()` の直読みを禁じる (マルチパートの `field.` と、読む側のスキャナ自身だけ例外)。`download_to_temp` は、`Content-Length` が無い応答でも、始めの空きの量を上限にして書いた量を数える。`LlmClient::chat` のモデルの事実集め (pull を含む) と、消えたモデルの取り直しを、チャットの停止の下に置いた | `core/src/http.rs`、`core/src/llm.rs`、`core/src/arbiter/media.rs`、`src/ai_chat/searxng.rs`、`src/api/collabora.rs`・`google_oauth.rs`・`photos/places.rs`、`src/workers/rag_index_worker/backend.rs` |
| 6 | 生成のエンジンの PNG は、ヘッダの寸法を 24 バイトだけ読んで上限を見たあと、変換用の利用者の ImageMagick で `-strip` つきで作り直し、新しいファイルの寸法をもう一度見て、元のファイルの場所に置く。バックエンドのプロセスの中で `image` のデコードはしない。メタデータの chunk は残らない | `src/services/user_jobs/output_check.rs` |
| 7 | 公開共有の ZIP の項目名・ダウンロード名は `share_shown_name` (根の下の名前の最後の部分)。`share_relative_photo_path` は、根の下に無い資産を絶対パスでなくファイル名で出す。uuid の要求は、最初の名前が外のハードリンクでも、根の下の名前があれば通る (`ensure_under_share_root` が `get_path_below` を使い、通る道の各フォルダの可視性を見る)。削除・改名は、その名前 (`get_path_below`) を対象にし、外の名前は触らない | `src/api/shares.rs`、`src/api/download.rs` |
| 8 | 期限のある共有の応答と `verify_public_page` の応答を `private, no-store` に。`move_file` の copy への落ち先と yt-dlp の Workspace の下限 (`admit_server_write`)。本文の受信は、60 秒の無音と、120 秒を超えたあとの毎秒 8 KiB 未満で切る。`GET /photos/cameras` の `q` を 512 文字まで。`edit_file_replace` のブロックを 64 個まで、置換後を `AI_EDIT_TOOL_MAX_FILE_BYTES` まで。frame-captions の単位を、索引ワーカーが書く形 (型・フィールド・metadata のキー・文字数・4000 個まで) に検証。`replace_file_points` が、動画の frame-caption の自分の id を明示で消す (付け替え済みの古い点) | `src/api/shares.rs`・`pages.rs`・`media_meta.rs`・`photos/places.rs`、`src/fsops/staging.rs`、`src/ai_chat/uploads.rs`・`operations.rs`・`fs_helpers.rs`、`src/common/qdrant.rs` |
| 9 | 新しい bin `rag_parse` (`src/bin/rag_parse.rs`、本体は `common/parse_run.rs`)。RAR の一覧と展開 (libunrar)・SQLite のプレビュー・zip の Rust でない圧縮 (zstd・bzip2・xz など) の項目・7z の見出しの一覧を、変換用の利用者・空の環境・記述子か作業場所の写し・標準出力の上限・時間の上限で動かす。バックエンドの側は `common/parse_helper.rs`。SQLite のプレビュー本体は `common/sqlite_preview.rs` に移し、`api/db.rs` は呼ぶだけ。番人: `unrar::` と SQLite のプレビューを読む関数は、helper の 3 つのファイルだけ | `src/bin/rag_parse.rs`、`src/common/parse_run.rs`・`parse_helper.rs`・`sqlite_preview.rs`・`archive.rs`・`rar_fixtures/`、`src/api/db.rs`、`src/lib.rs` (`entry::rag_parse_main`) |
| 11 | MCP の stdio の子に、3 番以上の記述子を渡さない (root の `sh` が、持ち主を替える前に Python の `os.closerange` で閉じてから `exec`)。`hwaccel` の試験の揺れの原因を直した (下)。`se60_tests` の `sample_file` が `/tmp` に残すファイルを消す | `src/ai_chat/mcp.rs`、`core/src/converter.rs`、`src/common/hwaccel.rs`、`src/benchmarks/mod.rs` |
| 12 | `/ai/status` の埋め込みのモデルを `EmbeddingSettings::from_env` だけから取る (固定のパス `native_binaries::llama_model_path` を消した) | `src/ai_chat/status_payload.rs`、`core/src/native_binaries.rs` |
| 13 | `QueueCounts.internal` を、サーバーがタスクの種類から決めて返す。フロントの手書きの `INTERNAL_QUEUES` を消した。`api.generated.ts` を作り直した | `src/stores/task_queue_store.rs`、`src/api/tasks.rs`、`Dashboard.tsx`、`e2e/scenarios/dashboard.mjs` |

## 判断

- **段 11: 試験の揺れの原因は、変換用の uid の割り当て表がプロセスごとだったこと。** `hwaccel` の試験の GPU の探りが SIGKILL で止まる。`ffmpeg` を動かす試験を 12 プロセス同時に流すと 75% で再現した。バックエンドは変換器ごとに 4096 の uid から 1 つを借り、終わると `kill -9 -1` でその uid の子を片付けるが、割り当て表は各プロセスの中にあり、同じ番号から始まる。同じホストの別のプロセス (他のセッションの試験・手で動かした試験) が同じ uid を借りていると、片付けが相手の変換器を殺す。`/run/rag-system/converter-uids/<uid>` を `flock` で借りる形にして、プロセスをまたいで同じ uid を借りないようにした (本番はバックエンド 1 つだけなので変わらない)。直したあと 12 並列を 2 回 (24 本) 全部通った。
- **段 11: MCP の記述子の揺れは、原因を特定できなかった。** 防ぎは入れた (試験が、わざと閉じ忘れた記述子を作って、子に届かないことを確かめる)。
- **段 9: ファイルは記述子でなく、作業場所の写しで渡す (RAR・SQLite)。** 最初は `/proc/self/fd/N` を開かせたが、dev の本物のバックエンドで「開けない」になった。変換器の mount namespace はデータのディレクトリを隠すので、記述子の指す先 (プールのファイル) が見えない。7z の見出しと zip の項目は、記述子から直接読むので変わらない。写しは 1 GiB まで (`COPY_IN_MAX_BYTES`)。単体の試験では namespace を作らないので、この違いは出なかった。
- **段 9: 7z の項目の展開と yrs の復号は root のプロセスに残した。** どちらも Rust で、作業量の予算がある。
- **段 7: 外の名前が先のハードリンクの uuid を通すと、削除・改名の対象も変わる。** 通すだけにすると、一覧が出す「最初の名前」の親 (共有の外) の名前を消せてしまうので、削除・改名は共有の中の名前から作り直した。
- **段 8: Google Drive の `import_file` の下限は、足す所が無かった。** ローカルのディスクへ書かない (Drive へ上げるだけ)。
- **段 12: 方針の書いたことの大半は、すでに済んでいた。** DB の `ai_embedding_model`・env `AI_EMBEDDING_MODEL`・Qdrant の env の複数の読み手は無かった。残っていた 1 つ (固定のパス) だけを消した。AR-39・AR-55・AR-48 の「今」の事実を、元の調査に足した。

## 確認

- Rust: `cargo test --workspace --no-fail-fast` が、`fs` 1512 件と `rag-core` 328 件で、失敗 0。その後に直した `parse_helper` の写しの渡し方と、コメントの書き換えのあとも、絞った試験を流し直した。clippy に新しい警告は無い (既存の 2 件は別)。
- フロント: vitest 241 ファイル 2095 件通過。`tsc -p tsconfig.app.json --noEmit` と、触ったフォルダの eslint は、新しい警告なし。
- dev (rag-system-dev、`./async-setup.sh apply-config --dev` で守りの表とユニットを書き直して、release のバイナリを入れた):
  - 段 1: インデックスワーカーの停止 3 回: 0.03・0.04・0.03 秒、whisper の停止 3 回: 0.96・0.01・0.10 秒。どれも `Result=success`・`ExecMainStatus=0` で、journal に `Killing`・`timed out` が出なかった。古い本体の最初の再起動は、調査のとおり 90 秒かかった。
  - 段 2: 埋め込みサーバーを止め、同じ利用者 (rag-ai) の別の cgroup の python が 6900 を取ると、そこへの要求は reset になった (`000`)。ユニットを始め直すと `/health` は 200。8601〜8606 の表も読み込まれ、ユニットは全部 `active`。
  - 段 9: 本物のバックエンド (FUSE に置いたファイル) で、SQLite の表の一覧・行・ビューの 404、RAR の一覧と項目、7z の一覧、zstd の zip の項目の展開、壊れた RAR の失敗を確かめた。1 回あたり 12〜40 ミリ秒 (SQLite の最初の 1 回だけ 0.6 秒)。置いたファイルは消した。
  - `/ai/status` は online で、埋め込みのモデルは env の値 (ネイティブのスタックの GGUF のパス) を出す。
- dev で確かめていないもの: 段 3〜8・11〜13 は試験だけ (共有・字幕の翻訳・設定画面の警告は、画面で見ていない)。段 5 の Collabora の中継と段 8 の本文の受信の時間切れは、本物の経路では動かしていない。

## 気づいた別の問題

- `ai_assignments` の保存値に、今の型が知らない `speech` が残っていて、起動のたびに「読めないので外した」と警告が出る (dev の DB に古い値。コードの欠陥ではない)。
- `ani_cursor.rs` (`chunks_exact` の警告) と `subtitle_translate.rs` の試験 (`MutexGuard` を await をまたいで持つ) に、clippy の既存の警告がある。
- 段 10 (Collabora の別オリジン) は、運用者が決めるまで着手しない。決めるための事実 (Cookie はポートを区別しない) を [残りの方針](../plan/done/open-research-priority-fixes-remaining-2026-10-26.md) に書いた。

## 次のセットアップで確かめること

- 新しい `rag_parse` が `release/` に入ること (`cargo build --release --workspace --bins` に含まれる)。無いと、RAR・SQLite・zstd の zip の項目・7z の一覧は読めない (代わりにバックエンドの中で読むことはしない)。
- `apply-config` が `owner-*.nft` の変更を、持ち主のユニットの再起動に結ぶこと (dev で確かめた)。

# 設定を宣言の表 1 つから作り、読み方を 1 つに、検査をサーバーの validate() にした (段 C1〜C3、2026-10-17)

方針: [architecture-review-2026-10-16.md](../plan/open/architecture-review-2026-10-16.md) の段 C1・C2・C3 (AR-36・AR-37・AR-39)、段 Z12b (AR-55) と AR-38 の残り。前の段: `architecture-review-rich-metadata-2026-10-17.md`。

設定 1 つは、ほぼ同じ形の構造体 5 つ (`Config`・`AppConfig`・`PatchConfig`・`SetupPayload`・`SetupDefaultsResponse`) と、手書きの写し 6 本を通っていた。env の読み込み、設定 DB の load と save、既定値の当て込み、PATCH (`if let Some(val) = payload.x` が 48 個)、起動時のセットアップの結果、セットアップの既定値である。どれか 1 つを書き忘れると、値が再起動で消えたり、画面から変えられなかったりした。コンパイラは気づかない。

読む側も 5 通りあった。起動時、`resolve_app_config`、`config_store.load()` に読み手ごとの `unwrap_or`、チャットの `resolve_config_bool`、インデックスのワーカーがキーの名前で拾う `fetch_remote_flags` である。既定値はそれぞれが持っていた (`photo_explorer_enabled.unwrap_or(true)` が 11 か所)。値の検査も、Rust の PATCH と TS のフォームで別々だった。CRF の範囲外は、TS が拒み、Rust は丸めていた。

## 変えたこと

### 設定の表 (C1)

- `common/settings.rs` の `settings!` マクロに、設定ごとに 1 行を書く。行には、キー・型・既定値・env の名前・種類・値の検査がある。
  - 種類: `Public` (公開のシェルの設定に出る)、`Secret` (セットアップの画面に出さない。空で送られたら設定済みの値を残す)、`Boot` (起動時に読む。画面からは変えない)、`Strict` (env の読めない値で起動を止める。認証のスイッチだけ)。
- マクロが作るもの:
  - `Settings`: 確定した値。
  - `SettingsLayer`: 全部 Option の層。env・保存した行・PATCH・セットアップのフォームは、どれもこの型。知らないキーは拒む (`deny_unknown_fields`)。
  - `SETTINGS`: キー・env の名前・種類の表。
  - 層の重ね合わせ、env の読み込み、設定 DB の行 (JSON) の読み書き、行ごとの検査。
- `Config`・`AppConfig`・`PatchConfig`・`SetupPayload`・`SetupDefaultsResponse`、手書きの写し 6 本、`config_store.rs`、`app_config.rs` を消した。`app_config.rs` にあったセットアップのスクリプトの番人の試験は、`common/setup_script.rs` に移した。
- 設定 DB の表は `settings (key, value)` で、値は JSON。形が違うので、古い DB は開くときに止まる。
- 型を持たせた: `default_language` は `Language`、`audit_level` は `AuditLevel`。OIDC の 4 つは空の文字列が「未設定」。
- 誰も使っていなかった `ai_embedding_model` (env の `AI_EMBEDDING_MODEL`) を消した。`/ai/status` の埋め込みのモデルは `EmbeddingSettings` から出す (Z12b)。

### 読み方を 1 つに (C2)

- `stores::settings_store::SettingsStore`。`current()` は、保存した行 > env > 既定値の順で決めた `Arc<Settings>` を返す。env は店を開くときに 1 回だけ読む (`Environment`: 運用者が書いた分と、セットアップが既定で埋めた分の 2 つ)。保存すると読み直す。
- 読み手は、全部が `state.settings.current().<欄>` を読む。読み手ごとの既定値と `unwrap_or` は消えた。
  - チャットの `resolve_config_bool`、変換と高解像度化の `*_enabled`、写真のプレビューの設定、写真のインデックスのスイッチ (`PhotoIndexSwitches::from_settings`)、ベンチマークなどが対象。
  - 写真のインデックスを積んでよいかは `photo_reconcile::wanted_work` の 1 つで決める。起動時の走査、取りこぼしの回収、写真のワーカーが使う。
- インデックスのワーカーは、`GET /config` の答えを `Settings` として読む。キーの名前を文字列で拾う処理は消した。
- 起動 (`main.rs`) は層を重ねる。env が完結していれば、保存した値に重ねる。運用者が書いた値だけが勝ち、セットアップの既定は保存されていない所を埋める (W-25・PA-16)。完結していなければ、保存した値、なければ env を使う。足りなければセットアップの画面を出す。

### 検査はサーバーの validate() (C3)

- `Settings::validate()` は、行ごとの検査と、行どうしの検査 (バックエンドの形、認証を on にしたときの OIDC) を合わせて、間違いを全部返す。間違いは `{field, code, ...}` (例: `{"field": "ai_index_batch_size", "code": "at_least", "min": 1}`)。
- PATCH `/config`: 保存してある値に重ねた結果を検査する。間違いがあれば 400 `invalid_settings` で `fields` に全部を並べ、何も保存しない。`Boot` の行は、今の値のままなら送ってよく、変えると `set_at_setup` になる。
  - 保存の後の処理 (写真の取りこぼしの回収、変換と AI のユニットからストレージを隠す、認証、監査の段階、派生物の作り直し、マウント、ベンチマーク) は、前後の `Settings` を比べて決める。
- セットアップの `POST /api/setup` も、同じ検査を通らなければ受け取らない。`/api/setup/defaults` は確定した値を返す。秘密は外し、設定済みのものは `configured_secrets` に名前で出す。
- env と保存した行でも、検査に通らない値は「未設定」として読み、警告する (例: 旧い尺度の `PHOTO_PREVIEW_VIDEO_CRF=80`)。CRF を黙って丸める処理は消した。
- フロントの検査は、TS の型の生成と合わせて段 C4 で消す。

### env の読み手を 1 つに (AR-39・AR-37)

- `common::deployment`: `APP_PUBLIC_URL`・`FS_API_BIND_HOST`・`FS_CORS_ALLOWED_ORIGINS`・`FS_WOPI_CALLBACK_URL`・`FS_COLLABORA_INTERNAL_URL` を、ここだけが読む。
- 2 か所で読んでいた env を、持ち主の関数 1 つにまとめた。
  - 動画のキャプションの枚数 (`video_frames::max_caption_frames`)、MCP のスイッチ (`mcp::mcp_enabled`)、`HOME` (`data_dir::home`)、llama.cpp の `LD_LIBRARY_PATH` (`native_binaries::llama_library_search_path`)。
  - ggml の状態のディレクトリの予備 (`GGML_BACKEND_STATE_DIR`) は、`backend_runtime::state_dir_from_env` が自分で読む。
  - AI のユニットの道具に渡す設定 DB の場所は、`data_dir::system_config_db_path` から作る。
- `FS_THUMBNAIL_FFMPEG_HWACCEL` の `auto` は、`RAG_FFMPEG_HWACCEL` と同じ「実際に調べる」になった。既定は `none` (ソフトウェア。1 フレームならこちらが速い)。前は `auto` がソフトウェアの意味で、同じ語を 2 通りに読んでいた。
- AI ワーカーの worker-config は、OCR のデバイスを `ai_ocr_device` の名前で送る (env の名前で送るのをやめた)。worker-config 自体は段 C7 で消す。

### AR-38 の残り

- `/ai/status` と `/system/services` のエラーは、もう読まれない設定の名前 (`OLLAMA_BASE_URL`・`FS_INTERNAL_API_TOKEN`) を出さない。ダッシュボードは `chat_backend` だけを読む (旧いバックエンドのための `ollama` の読み替えをやめた)。

### 番人の試験

- `the_variables_of_the_settings_are_read_here_only` (common/settings.rs): 設定の行の env を読めるのは `common/settings.rs` だけ。
- `each_variable_is_read_in_one_file` (common/deployment.rs): どの env も、読むのは 1 つのファイルだけ。まだ 2 か所で読む Qdrant の 3 つは、段 L11 の印を付けた名簿にある。
- `the_setup_table_writes_the_defaults_of_the_settings`: async-setup.sh の設定の表が、どの設定にも行を持ち、既定値が同じであること。
- `a_layer_refuses_a_key_that_is_not_a_setting`、`validate_names_each_wrong_value`、`the_public_rows_carry_no_secret`、PATCH の試験 (間違いを全部名指して何も保存しない、`Boot` の行は変えられない)、セットアップが検査に通らないフォームを受け取らない試験。
- `scripts/check-settings-registry.sh` は、`settings!` の行 (`env("NAME")`) を読む。(b2) は「表の行なのに、誰も値を使わない」を見る。表の外の Rust がその欄を読むか、フロントがその名前を書いていれば、使っていることになる。

## 確かめたこと

- 全体の試験 (Rust 1527 件、フロント 1824 件)・clippy・tsc・eslint・`scripts/check-settings-registry.sh`・`bash -n async-setup.sh` が通った。AI ワーカーの `tests.test_remote_config_keys` も通った。
- dev に入れて確かめた。
  - 設定 DB は表の形が変わったので、古い行を新しい形 (JSON) に写して作り直した (元は `system_config.db.bak-c1-2026-10-17`)。もう設定でない 12 個のキー (`ollama_chat_model` など) と、空の `external_services` は写さなかった。
  - dev の backend.env と ai-worker.env の `PHOTO_PREVIEW_VIDEO_CRF='80'` (旧い尺度) は、起動時に「未設定として読む」と警告されたので、63 に直した。
  - `GET /api/fs/config` は全部の設定を返す (`mount_point`・`api_port` も)。公開のシェルの設定は公開の行だけを返し、ジオコーダの URL は入らない。
  - PATCH: 知らないキーは 422 で拒む。`mount_point` を変えると 400 `set_at_setup` になり、同じ値のままの保存は 200 になる。
  - インデックスのワーカーは新しい形の設定を読めた (読めない旨の警告は出ていない)。
  - 設定の画面の「変更をすべて保存」は、何も変えずに押して「設定を更新しました」になった (CDP)。

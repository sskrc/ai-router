# 使われていない写しと、RAG-System の本体を指すコードを消した (RN3、2026-11-07)

方針は [ai-router-rag-remnants-2026-11-07.md](../plan/open/ai-router-rag-remnants-2026-11-07.md) の RN3・§3。元の調査は [rag-system-remnants-2026-11-07.md](../research/open/rag-system-remnants-2026-11-07.md) の §2。RAG-System のリポジトリにある同じ部品の写しは触っていない。

## 何を消したか

調査 §2 の「外から読まれない部品」19 個を 1 つずつ確かめた。確かめ方はどれも同じで、次の 4 つを見た。

- `rg` で名前を引く: `ai_router_core::<名前>`・`crate::<名前>`・`super::`・まとめた import (`{a, b}`)・`use …::*`・`pub use` の付け替え・マクロ (`settings!` ほか)・試験の中・コードブロックと文書・`include_str!`・番人の名前の一覧
- `core/src/bin` の 3 つのバイナリ (どれもセットアップがビルドする) も、呼び手として数えた
- `core` の中だけで読まれる部品は、読む側が外から使われるかまでたどった
- 消したあとに `cargo build --workspace`・`cargo test --workspace --no-run`・clippy (`-D warnings`) が通る

| 部品 | ファイル | 行 | 使われていないと言える根拠 |
| --- | --- | --- | --- |
| `image_upscale` | `core/src/image_upscale.rs` | 14 | 読む所が 1 つも無い。高解像度化は `router/src/upscale.rs` と契約の `ai_contract::image_upscale` が持つ |
| `music_score` | `core/src/music_score/` (10 ファイル) | 6,172 | 読む所が無い (文書 `ai-service-protocols.md` の注と、`xml_depth` の注だけ)。楽譜を読むのは RAG-System の API (`src/api/music_score.rs`)。AI-Router は楽譜の長さだけを見る (`SCORE_MAX_CHARS`) |
| `xml_depth`・`xml_text`・`zip_open` | `core/src/{xml_depth,xml_text,zip_open}.rs` | 137・43・445 | 読むのは `music_score` だけ。`zip_open` の番人 `every_zip_is_opened_here` も一緒に消えた (zip を開けるクレートが workspace から無くなる) |
| `metadata` | `core/src/metadata.rs` | 325 | 読む所が無い (`inode.rs` の文書のリンクだけ) |
| `names` | `core/src/names.rs` | 144 | 読むのは `metadata` の文書のリンクだけ |
| `media_types` | `core/src/media_types.rs` | 961 | 読むのは `image_upscale` と、`ffmpeg` の試験 1 つ (変換先の形式の一覧) だけ |
| `inode` の大半 | `core/src/inode.rs` | 311 → 14 | `Inode`・`Acl` を読むのは `metadata` だけ。`FileKind`・`NATIVE_MOUNT`・拡張属性の上限と `xattr_fits`・`can_change_owner`・`Permission::{as_str, parse}` は、`inode` の中 (`Inode` の欄と自分の試験) のほかに読む所が無い。`Permission` は `config::BackendConfig::acl` が読むので残した |
| `BACKEND_UID` | `core/src/loopback_owner.rs` | 3 | `rag-backend.service` の uid。本番のコードで読む所が無く、同じファイルの試験だけが使っていた |

`core/Cargo.toml` の依存のうち、`roxmltree`・`zip` (`music_score`・`zip_open` だけのもの) と `mime_guess` (`media_types` だけのもの) を外した。`rg 'mime_guess::|use mime_guess' apps/backend-rs` は 0 件。`Cargo.lock` は 153 行減り、版の動いたパッケージは無い。`zip` の圧縮の一式・`roxmltree`・`getrandom 0.3`・`r-efi 5` が落ちた。`mime_guess` のパッケージは `reqwest` が読むので残り、`ai-router-core` の依存の行が 1 つ減っただけ。

## RAG-System の本体を指すコード

| 場所 | 変えたこと |
| --- | --- |
| `core/src/loopback_owner.rs` の `BACKEND_UID` | 消した (上の表)。試験は、その場の `ROOT` (uid 0) で同じことを見る |
| `core/src/converter.rs` の冒頭の注 (`backend.env`・`metadata.db`) | root のルーターが変換器を起こすこと、乗っ取られた変換器が手にするもの (呼び手が送ったファイル・ルーターのデータベースと行の鍵・`/etc/ai-router` のトークン) に直した |
| `core/src/converter.rs` の `prepare_cgroup` の注 | `Delegate=yes` を書くユニットを `ai-router` に直した (`setup/container/92-ai-router.sh` の `write_ai_router_unit`) |
| `core/src/logging.rs` の注 | `journalctl -u ai-router.service` に直した |
| `harness/src/code_sandbox_tests.rs` | 実際の実行の試験のリンク先を `/etc/rag-system/backend.env` から `/etc/shadow` (どの機械にもある root のファイル) に、集める側の試験の偽の秘密を `backend.env`・`FS_INTERNAL_API_TOKEN` から `secret.env`・`API_KEY` に。見ることは同じ |
| `harness/src/mcp.rs` の 2 つの注 | `backend.env`・`FS_INTERNAL_API_TOKEN` を「バックエンドの鍵 (設定と /proc)」「バックエンドの秘密」に |

`RAG_BACKEND_ENV` と `rag-backend-runtime-` は RAG-System の本体を指していなかった (方針 §3 に書き足した)。名前の置き換えは RN4 と RN7。`settings.rs` の `Environment` の注の `backend.env` は、設定の表と一緒に残した (下の「残したこと」)。

## 部品と一緒に直したもの

- `core/src/ffmpeg.rs` の試験 `every_conversion_target_is_written_through_a_descriptor`: `media_types` の 3 つの一覧の和 (flac・gif・jpg・mp3・mp4・png・wav・webm・webp) を、試験の中に同じ 9 つで書いた。見る形式は変わらない
- `docs/ai-service-protocols.md` の楽譜の方言の節: 消した `core/src/music_score` を名指していた行を、AI-Router がすることに直した (長さだけを見て、方言として読めるかは呼び手が確かめる)。同じ文書の「形の確かめ」の楽譜の行 (方言として読めるかを確かめる・読めない楽譜も保存して伝える) も、実際の動き (`Content-Type`・NUL を含まない UTF-8 だけ。`contract/src/engine.rs` の `OutputShape::accepts` の `Score` と `core/src/ai_service_client/heavy.rs` の `fetch_job_text`) に直した
- `repo-split-2026-11-02.md` の「ずれの恐れがある写し」: 基盤の行から `media_types` を外した。ほかの消した部品は、もともと一覧に無い

## どう確かめたか

- 消すたびに `cargo build --workspace`。最後に `cargo build --workspace --locked` と `cargo test --workspace --locked --no-run`
- `cargo test --workspace --locked`: 全部通過 (`ai-router-core` 373・`ai-router` 325・`ai-harness` 186 ほか、失敗 0)。書き換えた試験 (`ffmpeg` の変換先・`loopback_owner` の 2 つ・`code_sandbox_tests` の 2 つ) も通った
- `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0
- `scripts/check-pack-crates.sh` OK・`python3 -P scripts/check-doc-links.py` 0 broken・`python3 -P scripts/check-code-doc-refs.py` OK・`scripts/check-shell.sh` OK (shellcheck 0.11)
- 消した名前の残り: `git grep -E 'image_upscale::|media_types|metadata::|names::|music_score|xml_depth|xml_text|zip_open|BACKEND_UID' -- . ':!docs/AI'` に出るのは、RAG-System のファイルを指す注 (`ui-kit` の `fileExtensions.ts`・`chat-ui` の `chatAttachments.ts`)・下の `60-builds.sh` の注・別のクレートの `image::metadata` だけ

## 残したこと

調査の候補のうち、次のものは今も読まれているので残した。読む側は調査の一覧に無い RAG-System の部品で、この段では消していない。

- `audit`・`external_services`: `settings.rs` の設定の表 (`settings!` の `audit_level`・`external_services` の行と `SettingValue`) が読む。表そのもの (`Settings`・`SettingsLayer`・`SETTINGS`・`Environment`) は、ルーターもハーネスも読まない (外から読まれるのは `SettingValue`・`SettingError`・`Invalid` だけ)。表には `FS_*` の RAG-System の設定 (`backends`・`image_upscale_enabled`・`media_conversion_enabled` ほか) が並ぶ
- `inode` の `Permission`: `config::BackendConfig::acl` が読む。`BackendConfig` (RAG-System の保存先の設定) を読むのは、上の設定の表と `converter_sandbox::hidden_for`。AI-Router の呼び方 (`hide_data_dir_from_converters`) は保存先を空で渡す。保存先を渡す `hide_from_converters` を呼ぶ所は無い
- `text_tokens`: `transcription::moment_for_query_ms` が読む。この関数と `media_transcription_payload`・`transcription_from_stored`・`extract_audio_for_transcription` は、外から読まれない
- `loopback_owner` の `require_listener_owner`: `arbiter::media::RemoteGate` の `listener_owner` が読む。それを入れる `use_backend_gate` (RAG-System のインデックスのワーカーがバックエンドから枠を借りる道) を呼ぶ所は無い。モジュールの冒頭の注も、その道の話のまま
- `backend_runtime`・`convert_broker`・`gpu_inventory`・`keyed_locks`・`native_binaries`・`whisper_cpp`: どれも読まれている (ルーター・ハーネス・`core` のバイナリから)

この段で増えたもの・変わったもの:

- `ffmpeg` の試験に、変換先の形式の写し (9 形式) が 1 つ増えた。router の `CONVERT_FORMATS` (12 形式) とは食い違う。1 か所にする案は RN13
- feature の合成が変わった: `zip` が落ちて、`flate2` の `zlib-rs` が外れた。`ai_router_image` の png・tiff の圧縮は `miniz_oxide` になる。動きは同じで、差は速さだけ

持ち越しは、方針の段 RN13 にまとめた (上の残したものと、下の名残)。`BackendConfig` を消すときに `inode.rs` も一緒に消える。

ほかに見つけた、一覧に無い RAG-System の名残 (直していない):

- `core/src/http.rs`: `internal_api_token_from_env` (`FS_INTERNAL_API_TOKEN`)・`INTERNAL_TOKEN_HEADER`、番人の一覧 `AI_SERVICE_FILES` の RAG-System のファイル (`src/workers/rag_index_worker/…` ほか)
- `core/src/converter.rs`・`convert_broker.rs`・`bin/rag_convert_run.rs` の注の、インデックスのワーカー (`rag-index`)。利用者の名前は RN6
- `core/src/arbiter/models.rs` の試験の持ち主の名前 `rag-index-worker`
- `core/src/lib.rs` と `core/Cargo.toml` の冒頭の注 (「バックエンド (fs のクレート) が `fs::common::*` で読み直す」)
- `docs/ai-service-protocols.md` の次の行 (フォルダに保存する楽譜の `X:` より前を、バックエンドが落とす): AI-Router はしていない。RN10
- `setup/container/60-builds.sh` の注の `image_upscale::installed`: そういう関数は、消す前から無い
- `apps/chat-ui/src/chatAttachments.ts` の注の `media_types.rs`: RAG-System のバックエンドのファイルを指す。チャットの側
- `ffmpeg::output_format_args` は mkv・m4a・opus も書けるが、記述子に書く試験はこの 3 つを流さない (前から)。チャットの変換の道具 (`router/src/turns/media.rs` の `CONVERT_FORMATS`) は 12 形式を出す
- `docs/ai-features.md` の「画像と音楽の生成」「楽譜を見る」(楽譜が方言として読めないと `warnings` で知らせる・`/api/fs/music/score/render`): RAG-System の動き。RN10
- `http.rs` の `Clients::from_env`・`Clients::backend`・`Clients::office` (`FS_COLLABORA_ACCEPT_INVALID_CERTS`)、`util::cookie_signing_secret` (`FS_SHARE_COOKIE_SECRET`)、`data_dir::system_config_db_path` (`FS_SYSTEM_CONFIG_DB`)・`metadata_db_path` (呼ぶのは `hide_from_converters` だけ)
- AI-Router のコードが読む `FS_` の環境変数 (`FS_CONVERTER_TASKS_MAX`・`FS_CONVERTER_MEMORY_MAX`・`FS_LOG_FORMAT`・`FS_MEDIA_JOB_SLOTS`)。RN4 の `RAG_*` の対象外
- `apps/backend-rs/Cargo.toml` の `rust-version` の理由の注 (`sevenz-rust2` 0.22 が 1.93 を要る) が古い。`sevenz-rust2` は、消す前の `Cargo.lock` にも無い

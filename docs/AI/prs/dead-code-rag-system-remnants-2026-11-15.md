# 呼ぶ所の無い RAG-System の名残を消す (2026-11-15)

きっかけ: [dead-code-after-chat-split-2026-11-15.md](dead-code-after-chat-split-2026-11-15.md) の「見つけたが、この段の外」と、[ai-router-rag-remnants-remaining-2026-11-15.md](../plan/open/ai-router-rag-remnants-remaining-2026-11-15.md) の RN13 (①〜⑩)。AI-Router のコードに残る、RAG-System (ファイル・写真・索引・認証・Drive・FUSE・メディアジョブ) のための部品を、**本番の呼び手・設定の読み手が無いことを 1 つずつ `rg` で確かめて**消した。利用者の指示 (2026-11-15): 互換のコードは書かない・dev の DB は作り直してよい。

## 消したもの (4 つのコミット)

### 1. 設定の表 (684bebc)

- `core/src/settings.rs`: `Settings`・`SettingsLayer`・`Environment`・`SETTINGS`・`SettingValue` と `FS_*`・`PHOTO_*`・`ai_index_*`・`oidc_*`・`ai_router_url` ほか約 40 の行、`validate`・`in_effect`・`public`、その試験。読み手は表の中と試験だけだった。**残したのは `Invalid` (6 つの理由) と `SettingError` だけ** (エンドポイントの表と束の検査が使う)。ファイルの冒頭を書き直した。
- 表だけが読んでいたもの: `audit.rs` (`AuditLevel`)・`external_services.rs`・`language.rs`・`inode.rs` (`Permission`)・`util.rs` (パスワードのハッシュ・Cookie・共有の鍵・`unix_now_secs` ほか。**`util.rs` は丸ごと誰も呼んでいなかった**)・`config::{BackendConfig, BackendType, StoragePool}`・`converter_sandbox::hide_from_converters`・`data_dir::{system_config_db_path, metadata_db_path}` (と `FS_SYSTEM_CONFIG_DB`)。
- `core/Cargo.toml` から使い手の無くなった `argon2`・`hmac`・`subtle`・`rand`・`hex` を外した (`Cargo.lock` の 53 行)。
- 管理画面に出す行の鍵の伏せは `SettingValue::redacted` から `config::redacted` へ (`router/src/admin.rs`)。

### 2. 用途の割り当て (15b03d3)

- `AiAssignments`・`Purpose`・`rows_for`・`assigned`・`ServiceTraits.purposes`/`serves`・`LlmModel` の `caption`/`chat_default`・`default_chat_model`・`caption_models`・`llm_models` の第 2 引数・`llm_bundles::chat_target`/`ChatTarget` (本番の呼び手は無かった。呼び手のアプリが持つ概念で、ルーターには無い)。
- **本当の使い手を確かめた結果**: `llm_models` は全部の呼び手が `&Default::default()` を渡していた。つまり割り当ては一度も効いておらず、効いていたのは次の 1 点だけ。割り当てが無いとき、**最初の「公開 API でない」LLM の行が「キャプションの行」とされ、`LlmModel::wire` が `images` を `Some(true)` にしていた** (サーバーが画像を言わないときの代わり)。`router/src/row_facts.rs` の `as_written` は、この差を打ち消すために `row.images` へ戻していた。割り当てを消したので、`wire` は書かれたとおりの `images` を返し、`as_written` は要らなくなって消えた。**振る舞いの差**: サーバーが画像の可否を答えない最初の地元の行は、「画像を受ける」でなく「分からない」になる (Ollama・llama-server は答えるので、dev の通常の行には影響しないはず)。
- `apps/ai-types/src/aiSettings.generated.ts` から `AiAssignments`・`Purpose`・`purposes` を手で外した。**このファイルを作る試験はもう無かった** (ヘッダが「`settings.rs` の試験が作る」と言っていたのは嘘だった) ので、ヘッダを「手で保つ」に直した。

### 3. GPU の排他の持ちと、ほかのプロセスへ枠を貸す道 (22035f3)

- `GpuGroups` の `acquire`・`hold`・`renew`・`release`・`release_holder`・`wait_free`・`share`・`GpuHold`・`SharedUse`・`Group`/`Hold`/`Waiting` と、そのクラスの順の試験 5 つ。`GpuGroups` は `ModelTable` だけを持つ。
- `arbiter/protocol.rs` ごと (`GpuClient`・`GpuRequest`・`ModelRequest` ほかの要求の型・`path`・`MAX_*`) と、`impl GpuClient for GpuGroups`、`models.rs` の `release_holder`・`release_model_holder` と `GpuClient` 越しの試験。
- `arbiter/media.rs`: `use_backend_gate`・`RemoteGate`・`BorrowedSlot`・`LeaseTable`・`leases()`・`LEASE_*` と、それらの試験 4 つ。`Slot` は地元の枠だけになった。
- `loopback_owner.rs` は `loopback.rs` へ (`is_loopback_url` だけ)。`require_listener_owner` と `/proc/net/tcp` の読みは、その道のためだった。
- `row_choice::held_groups` (他者が排他で持つグループを数えていた。誰も持たないので常に空)・`Arbiter` の `local_group`・`read_local_group_from`・`wait`/`lease` の補助。
- ダッシュボード: `GpuGroupSnapshot` から `holder`・`shared`・`waiting`、`HolderSnapshot`。`arbiter.generated.ts` は `AI_ROUTER_WRITE_GENERATED=1` で作り直した。管理画面の「占めている相手」の欄と訳 (`holder`・`heldBy`・`free`)、`docs/ai-router.md` の「保持者」を外した。

**緊急度の順が守られていること**: 排他の待ち行列の試験が見ていた「クラス (緊急度) → 到着順」は、`ModelGroup::step` の規則 3 (`(class, seq)` の順) として `ModelUse` の経路が持つ。その試験 (`other_models_wait_in_class_order`・`a_new_use_queues_behind_a_waiter_that_is_ahead_of_it`・`the_embedding_models_use_is_queued_by_class_like_any_other`・`an_interactive_embedding_takes_the_room_before_a_batch_waiter`・`batch_work_is_asked_to_yield_to_a_more_urgent_model`) と、窓の試験 (`router/src/windows/tests.rs` の `yield: urgent`・`yield` が drained/urgent)、`size_book`・`vram` の大きさの試験 (E7) は、全部そのまま通った。**残したもの**: `use_model`・`use_model_leased`・`renew_model`・`release_model` (窓が使う)・`ModelRenewed`・`Evictor`・モデルの載せ下ろし。

### 4. そのほか (fde19b9)

- `core/src/http.rs`: `Clients` の `backend`・`office`・`identity`・`from_env`、`internal_api_token_from_env`・`INTERNAL_TOKEN_HEADER`・`internal_token_headers`・`drive_client`、`Clients::new` の引数 (全部 `None` だった。呼び手 約 50 か所を `Clients::new()` に)。番人の名簿 `AI_SERVICE_FILES`・`BOUNDED_READ_FILES`・`NO_REPLY_READ`・`FILE_DOWNLOADS` から、この写しに無い `src/…` (RAG-System のファイル) を全部外した (ファイルがあることを確かめる試験は、全部の項目を見るようにした)。プロキシの試験の数 (7 → 3)・試験の名前を直した。**指紋のある 2 つの試験 (`a_capped_read_keeps_to_its_limit_and_says_so`・`a_body_is_read_only_up_to_its_limit`) の本体は 1 文字も変えていない** (`guards::` の試験が通る)。
- `core/src/transcription.rs`: `media_transcription_payload`・`transcription_from_stored`・`moment_for_query_ms`・`extract_audio_for_transcription`・`MOMENT_TOKENS_MAX` と試験。`text_tokens.rs` ごと。`extract_audio_section_wav` (ルーターが使う) は残した。
- `core/src/env.rs`: `environment_names`・`env_url`・`env_opt_out`・`env_u64`・`env_optional_f64`・`env_optional_u64` (本番の読み手が無い。試験だけ)。
- `core/src/gpu_group.rs`: `TOOL_MODEL_WAIT`・`CHAT_MODEL_WAIT`・`JOB_MODEL_WAIT`・`use_key`・`use_endpoint`・`use_llm` (ルーターは `*_in` を使う)。`core/src/config.rs`: `endpoints_for_service`・`endpoints_for_family`・`LlmModel::same_origin`。
- 注: `core/src/lib.rs`・`core/Cargo.toml` の冒頭 (「バックエンド (fs のクレート) が読み直す」)、`ai_service_client/mod.rs` (写真の索引・RAG の索引)、`whisper_service/runtime.rs`、`row_choice.rs`、`config.rs` の割り当て・チャットの言い方。

## 残したもの (理由)

- **`converter_sandbox::hidden_for` の引数の形** (マウント・データのフォルダ・フォルダ・DB の 4 つ): `converter.rs` の指紋のある試験 `the_data_directory_is_out_of_the_converters_reach` が 4 つの引数で呼ぶ。引数の数を変えると指紋が変わり、チャットの側の写しと食い違う。3 つ目の型だけ `BackendConfig` から `&[PathBuf]` に変えた (`&[]` の呼び方はそのまま)。マウントの扱い (FUSE の親を隠す) も同じ理由で残る。
- **`converter.rs`・`converter_sandbox.rs`・`ffmpeg.rs`・`process.rs`・`scratch.rs`・`convert_broker.rs` の注にある FUSE・インデックスのワーカーの言い方と、呼び手の無い補助 (`sweep_workspaces`・`can_start`・`ffmpeg_in` ほか)**: チャットのサーバーの写しと一語一句そろえて持つ部品 (`guards.rs`)。注だけの変更でも写しがずれるので、ここでは触らない。ずれの扱いは `repo-split-2026-11-02.md`。
- **`arbiter/media.rs` の `MediaJobClass` の 6 つの階級** (`Thumbnail`・`Preview`・`Storyboard`・`Index` は名前が RAG-System の道のもの): ルーターが使うのは `ConvertMedia` だけだが、階級の順と「変換は枠の半分まで」(SD-19) は枠の規則そのもので、`process.rs`・`converter.rs` (チャットと共有) が階級を引数に取る。階級を畳むのは規則の変更なので、この段では行わない。`Arbiter::snapshot`・`ArbiterSnapshot`・`MediaJobSnapshot` も、読むのは試験と型の生成だけだが、同じ理由で残した。
- **`FS_CONVERTER_TASKS_MAX`・`FS_CONVERTER_MEMORY_MAX`・`FS_LOG_FORMAT`・`FS_MEDIA_JOB_SLOTS`** (RN13 の ⑦): AI-Router が今読んでいる設定で、名前だけが昔のもの。運用者が書いているかもしれず、名前を変えるのは互換を切る変更 (別の決め)。`FS_COLLABORA_ACCEPT_INVALID_CERTS`・`FS_SHARE_COOKIE_SECRET`・`FS_SYSTEM_CONFIG_DB`・`FS_INTERNAL_API_TOKEN` の読みは消えた。
- **`contract/src/ai_services.rs` の `Offered`**: ルーターは使わないが、契約のクレート (呼び手が取り込む) の型で、呼び手が読んでいるかこの写しからは確かめられない。コメントの「`Settings::in_effect`」だけ直した。
- **admin の `namePlaceholder` の「例: RAG-System」・e2e のトークン名 `rag-system`**: 呼び手の名前の例で、コードの名残ではない (番人 `ai_router_says_nothing_of_the_app_that_calls_it` の対象外)。
- **`docs/ai-features.md` の前半 (呼ぶ側の実装の説明)・`docs/ai-service-protocols.md` の呼び手の仕事** (RN13 の ⑪⑫)・**`ffmpeg` の変換先の表** (⑧)・**注の `rag-index`** (⑨、番人が今は通る): 文書の移し替えは RAG-System のリポジトリの変更を伴うので、この段では行わない。`ai_assignments` の言い方が `docs/ai-features.md` に残るが、呼び手のアプリの設定の説明 (ルーターの設定ではない)。
- `core/src/ai_backends.rs` の `all_traits`・`config.rs` の `default_ai_endpoints` (`#[cfg(test)]`): 試験が使う。`native_binaries` の `resolve_whisper_binary`・`warm_resolution_cache` ほか: RAG-System でなく汎用の部品。

## dev の DB と設定への影響

- **`router.db` の作り直しは要らない。** スキーマ (`router/src/schema.sql`) もデータベースに入る形 (`AiEndpoint`・`ModelBundle`・トークンの方針) も、この段で変えていない。消した `AiAssignments` と設定の表は、`router.db` に入っていなかった (RAG-System の設定のデータベースの形で、ルーターは読まなかった)。スキーマの版は上げていない。
- 作り直しの手順 (もし必要になったとき。`docs/ai-router.md` の通り): ルーターを止め、`router.db` と `-wal`・`-shm` を消して、起動し直す。
- `ai-router-dev.toml` (git の外) は読んだだけ。書かれているのは `PUBLIC_BIND_ADDRESS`・`AI_ROUTER_APP_TOKENS`・コンテナの名前・ポート・公開 URL で、**消した欄は 1 つも無い**。`deploy/*.toml`・`ai-router-deploy.toml.example`・`setup/host/10-settings.sh` の設定の表にも、消した設定 (`FS_*`・`PHOTO_PREVIEW_*`・`AI_INDEX_*`・`ai_assignments`・`FS_INTERNAL_API_TOKEN` ほか) は無く、`check-settings-example.py` が通る。`deny_unknown_fields` で消えた欄を断る設定は、この段では増えていない (設定の表が読まれていなかった)ので、運用者向けの案内の足しも要らない。`chat_removed.rs` の「廃止した欄を断つ」は触っていない。
- dev の振る舞いが変わる点は 1 つ: 上の `images` の代わり (サーバーが画像を言わない最初の地元の LLM の行)。

## 検証

`cargo test --workspace --offline --no-fail-fast` 全部通る (core 368・router 427・ほか。消した試験の分だけ数は減った)・`cargo clippy --workspace --all-features --all-targets -- -D warnings` 0 件・`check-settings-example.py`・`check-doc-links.py`・`check-code-doc-refs.py`・`check-pack-crates.sh`・`python3 -I -m unittest discover -s scripts/tests` 通る。arbiter の規則の試験 (クラスの順・窓の `yield`・載せ下ろし・大きさの記憶) は消した試験以外すべて通った。まとまりごとのコミットは 4 つで、中間のコミットごとにはテストを流していない (最後の 1 回が先頭を確かめる)。管理画面の `typecheck`・`lint`・`vitest` (12 ファイル 61 件)・`vite build` と `ai-types` の `typecheck` も通る。

## 見られなかったこと

- dev のコンテナでの動作 (写しの中だけの作業)。dev の `/v1/capabilities` で、最初の地元の LLM の行の `images` が変わらないかは、親が見る。
- 中間の 3 つのコミットそれぞれのビルド・テスト。

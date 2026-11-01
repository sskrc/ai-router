# RAG-System から AI の部分を消す (段 C5、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/open/ai-router-2026-11-01.md) の C5。**この文書は 1 回目 (バックエンド `fs` の AI の使用と番人・環境依存の試験)。C5 は全部は済んでいない。「残り」を見る。**
画面側 (管理画面への行の編集の部品の移動・`@rag-web` の廃止・ダッシュボード) は [web-without-ai-rows-2026-11-01.md](web-without-ai-rows-2026-11-01.md)。

## 何を消したか (`apps/backend-rs/src`、fs)

- **GPU の順番待ちの使用**: `/api/v1/worker/arbiter/*` の GPU・モデルの 10 本 (media の 3 本は残す: 索引ワーカーの ffmpeg の枠)。動画の変換の NVENC の `arbiter.gpu.share` (AI-Router が VRAM の余白 `[arbiter] margin_mb` を取る)。チャットの「入力中の待機」(`note_typing`・`GpuPriority`。ルート `/ai/chat/activity` は、画面の ping が失敗しないよう 200 を返すだけにした)。`AppContext` の `llm_models`・`llm_slots`・`row_choice` (ループは試験のときだけ動く。`ServerChat::new` が空の物を渡す)。`/api/fs/tasks` の `resources` は media の負荷だけ (`QueueResources`)。
- **ベンチマーク** (`benchmarks/`・起動時と設定保存時の実行・`/ai/status` の `benchmarks`)・`services/model_answers.rs`・`make_llm_ready` (`/api/v1/worker/llm/ready`)・`common/embedding_native.rs` (ローカルの `llama-embedding` の道)・`common/code_sandbox.rs` (`run_code` の入れ物の掃除の worker・起動時の掃除・`/config/code-sandbox`。入れ物の試験 19 件は `harness/src/code_sandbox_tests.rs` へ移した)。
- **AI の行の死活** (`services/liveness.rs`): 巡回の対象は Collabora・Qdrant・AI-Router だけ。`ServiceHealth` から `group`・`models`・`busy`・`resident`・`loaded`・`music` を消した。`Liveness::answers` は AI-Router の答えだけで決める (試験のための `found` だけ cfg(test) で残る)。
- **`/ai/status`**: `mcp`・`benchmarks`・`web_search`・`resource_policy`・`models.embedding/ocr/transcription` を消した。ツールの一覧は、ハーネスの 8 つを AI-Router の `capabilities.tools` (提供元・`off`) と RAG-System の方針で決め、`task` は AI-Router の LLM の行が 2 本以上のときだけ出す。声の入力は AI-Router の `transcribe` (`interactive`) で動く (`voice.rs`。RAG-System の whisper の行選び・GPU の枠は無くなった)。
- **`/config/ai-backends`**: `{ purposes, models, pinned, router }` だけ (`rows`・`AiBackendRow`・`AutoAnswers` は無い)。
- **ファイルのジョブ**: `user_jobs/generation.rs`・`image_job.rs`・`music.rs`・`output_check.rs`、`Work::Image/Music`、`JobKind::ImageGeneration/MusicGeneration` と `fsops::Source` の同名 (チャットの生成は AI-Router のツールで、エクスプローラーに生成のジョブは無い)。`upscale.rs` のローカルの realesrgan の道 (ベンチマークだけが使っていた)・`beside_turn` (全部)。ジョブの AI-Router への class は、動画の吹き替えが `interactive`、ほかは `user_job` (`runs_on_router!` の第 2 引数)。
- **`embedding_profile`**: テキストのモデルは、索引の記録 (なければ AI-Router の埋め込みの行) のモデル名で読む (`index_router::embedding_model`)。画像 (CLIP) の `PHOTO_IMAGE_EMBEDDING_MODEL` は env のまま (残り)。

## 番人の名簿 (HEAD で落ちていた 11 件)

名簿を足して通さず、趣旨を読んだ。
- `layering`・`the_tree_changes_only_through_file_ops`・`save_inode_is_only_called_where_inodes_are_made` (`router_tests.rs`): 番人は本番のコードを見る。`#[cfg(test)] mod x;` で宣言された**ファイルごと試験のモジュール**を、`rust_sources()` が読んでいた。`core/src/source_scan.rs` の `rust_sources()` は、そういうモジュール (とその下) を外すようにした (`rust_sources_all()` で全部も読める)。`router_tests.rs` の `link_child` は試験の準備で、本番ではない。
- `api_errors_are_app_errors` (`fake_turns.rs`): 本物の AI-Router の代役で、アプリが客として受ける。除外に理由を書いた。
- `chat_files_of_the_server`: 名簿を今のファイルに合わせた (試験専用は名簿の外)。
- `duplicate_functions` (`server_ports.rs`): 同じ文言を 2 度書いていた。定数 1 つにした。
- `converter::only_yt_dlp_keeps_the_network`: yt-dlp は AI-Router のもの (`router/src/guards.rs` に同じ番人がある) なので、バックエンドは 0 件であることを見る。`http` の 2 件・`logging`・converter の一覧: 消えたファイルを名簿から外した。
- `harness/src/guards.rs`・`router/src/guards.rs` は rag-core の消した部品を名指ししておらず、直さなかった。
- `disk_floor` の番人の名簿から `upscale.rs` を外した (出力の枠は `user_jobs/mod.rs` が開始のとき取る。ローカルの写しの枠は無くなった)。

## 環境依存の試験

- `converter_sandbox::a_directory_holding…` (mount namespace が無い): `skipped` で理由を出して戻る。
- `a_child_cannot_read_the_workers_environment`: 落ちた本当の原因は、日本語のロケールでエラーが「許可がありません」になること。`LC_ALL=C` を渡して直した。読めない環境では skip。
- `pdftotext_and_soffice…`: この soffice は壊れたファイルを黙って空にする (版の振る舞い)。その確認だけ skip。
- `a_job_reserves_the_disk…`: 空きの 4 分の 1 が出力の割り当て (1 人の上限) を超えていた。1 GiB までにした。

## 確かめたこと

- `cargo test --workspace`: すべて通る (ai-router 300・fs 1,521 (1 ignored)・rag-core 524・ai-harness 63・client 8)。`cargo clippy --workspace --all-targets -- -D warnings`: 0 件。生成された型は `RAG_WRITE_GENERATED=1` で作り直した。
- 画面側は上の文書。

## 残り (C5 は ✅ にしない)

1. **設定**: RAG-System の `Settings` の AI の行を消す。`ai_endpoints`・`ai_model_bundles`・`ai_chat_max_parallel_*`・`ai_chat_http_*`・`code_sandbox_enabled`・`ai_llm_slot_wait_seconds` は、AI-Router のハーネスが `Settings` を運び役に読む (`router/src/turns/settings.rs`) ので、行は D2 まで rag-core に残る。RAG-System からは読まれない。セットアップの表 (`setup/host/10-settings.sh`)・`settings-registry-allow.txt`・`docs/settings-reference.toml` から外す仕事 (と `ai_chat_ytdlp_enabled`・`ai_services_declined`・`default_ai_endpoints` の合わせ込みの削除) が未。
2. **rag-core の整理**: RAG-System だけが使っていた物 (`embedding_server.rs` の fs 側・`AiAssignments::rows_for`・`row_choice`/`llm_slots`/`LlmClient` の RAG 側の呼び手) の洗い出しは未。AI-Router が使う物 (`arbiter::gpu`・`gpu_group`・`llm*`・`ai_services`・`ai_service_client`・`ollama`・`thinking`・`tool_policy`・`row_choice`) は D2 まで残す。`common::ai_unit_storage` は RAG-System のデータを AI のユニットから隠す仕組みなので残した。
3. **セットアップ** (`setup/`・`deploy/`・nftables・メインノードの AI ワーカー導入): 未。
4. **文書** (`docs/setup.md`・`ai-features.md`・`AI_Chat.md`・`architecture.md`) と記憶 `MEMORY.md`: 未 (画面側の `ai-features.md`・`ai-router.md` の分は済み)。
5. **dev のセットアップを流し直しての実物の確かめ**: 未。
6. `/ai/status` の `tools` は、AI-Router の `[turns]` の `code_sandbox`・`http_request` を答えが持たないので、提供元が on なら出す (実際は off のことがある)。AI-Router の `capabilities.tools` に提供されるツールの名前を足すのが筋。**決めてほしい**。
7. `/ai/chat/activity` (入力中の ping): chat-ui を直す段 (F6d) で消す。`apps/chat-ui/src/useChatJobs.ts` の `JobKind`・`aiChatElement.test.tsx` の `mcp: null` も F6d の側で直す (frontend-web の `tsc` はそこだけ落ちる)。
8. `PHOTO_IMAGE_EMBEDDING_MODEL` (CLIP のモデル名) は RAG-System の env のまま。AI-Router の答えで読む形にする。

## 続き (2 回目): ツールの一覧・設定の行・文書の一部

- **`/ai/status` の `tools`**: AI-Router の `capabilities` に `tools.names` を足した (`router/src/turns/mod.rs` の `offered_tool_names`。ハーネスの 8 つを `[turns]`・`[harness]` の on/off・方針・行の数で、AI-Router 自身のツールをトークンのサービスと機械で絞る。ターンが作る一覧と同じ規則)。`ai-router-client` の `ToolsInfo.names`・`docs/ai-router.md`・試験 (`the_tools_named_are_the_ones_a_turn_would_offer`: 提供元がトークンのでも、機械の `code_sandbox`・`http_request`・yt-dlp が off なら出ない) を足した。RAG-System は files のツールと `names` を読み、`ai_tool_policy` で絞るだけ (自前のスイッチを見ない)。
- **設定の行**:
  - `Kind::Carried` を足した。AI-Router のハーネスが `Settings` の欄として読む行 (`ai_endpoints`・`ai_model_bundles`・`code_sandbox_enabled`・`ai_chat_http_*`・`ai_llm_slot_wait_seconds`・`ai_chat_max_parallel_*`) に付け、環境を読まず、セットアップの表・`backend.env`・`settings-reference.toml`・設定の画面に出さない。値は AI-Router の `[turns]` から入る。**運び役が本当に要るかを確かめた**: ハーネスは `Settings` の欄を直に読み (12 か所)、`MemorySettings` で試験される。欄を `[turns]` の値だけの別の型にするとハーネスの全部の読み手と試験が変わるので、行は D2 (ハーネスの移動) まで残す。
  - `ai_chat_max_parallel_reads`・`ai_chat_max_parallel_subagents`・`ai_llm_slot_wait_seconds` は、AI-Router が設定しておらず既定のままだった (C3 の文書の「`[turns]` の TOML にある」は誤り)。`[turns] parallel_reads`・`parallel_subagents`・`slot_wait_seconds` を足し、`turn_settings` が運ぶ (ハーネスの範囲に丸める。試験あり)。
  - 消した: `ai_chat_ytdlp_enabled` (誰も読まない)・`ai_services_declined`・`Environment::resolve` の既定の行の足し込み・`settings_store::save` の declined の書き込み・`config::services_left_out`。`default_ai_endpoints` は試験だけ (AI-Router の最初の表とセットアップのシェルの照合用) にし、`AI_INSTALLED_SERVICES` は `backend.env` から外した。
  - セットアップの表から 11 行 (上の行と `AI_INSTALLED_SERVICES`) と、誰も読まなくなった 8 行 (`AI_CHAT_TYPING_STANDBY_SECONDS`・`AI_CHAT_VIDEO_FRAMES_MAX` ほか・`RAG_STARTUP_BENCHMARKS`) を外し、`settings-registry-allow.txt` に運び役の行の理由を書き、`docs/settings-reference.toml` を作り直した。`scripts/check-settings-registry.sh` は (a)(b)(b2)(e)(f) OK、(c) は前からの 16 件。
- **文書**: `ai-features.md` (入力中のスタンバイ・ベンチマーク)・`AI_Chat.md` (消えた設定の名前)・`rag-deploy.toml.example` (エンドポイントの表の例を消す) を直した。`setup.md` ほかは残り。
- 試験: `cargo test --workspace` を流し、fs は 1520 件 (落ちるのは無し)。rag-core の `setup_script::the_tree_is_one_pnpm_workspace…` は、別の担当の `apps/ai-router-sdk-ts` (まだ追跡されておらず、`pnpm-lock.yaml` に入っていない) で落ちる。この段の外。

## 続き (3 回目): ルート・setup・文書・記憶・rag-core の整理・dev

- **ルート `/api/fs/ai/chat/activity`** を消した (F6d が画面の ping を外した後。`192ade50`)。
- **loopback の番** (`setup/container/90-loopback-guard.sh`): AI のサービスの口と Ollama の口に繋げるのは root (AI-Router) だけにした。索引ワーカー (`rag-index`) は AI-Router の口 (8700) の客で、AI のサービスの客ではなくなったため。試験 (`only_the_callers_of_the_ai_services_may_connect_to_them`・`ollama_is_reached_for_inference_by_its_own_clients_only`) を合わせた。`converter_sandbox::Hidden` への AI-Router のデータの置き場は、C1 の `hide_data_dir_from_converters` を AI-Router が起動時に呼んでおり、済んでいた。
- **メインノードの AI ワーカーの導入** (`INSTALL_AI_*`): 1 台に両方入れる既定のまま、導入の分岐は AI-Router のノードの役割 (`92-ai-router.sh`・`ai-services.sh`) が持つ形で、R7 から変わっていない。RAG-System のノードが書くのは `AI_ROUTER_URL`・`AI_ROUTER_TOKEN` だけ (`backend.env` から `AI_INSTALLED_SERVICES` と AI の表の行を外した)。AI のサービスの導入そのものを RAG-System のセットアップから切り離す (別リポジトリ化) のは D2。
- **文書**: `docs/setup.md` (LLM の行は AI-Router の管理画面か `ai_router endpoints import`・RAG-System は割り当てだけ)・`docs/architecture.md` (GPU の調停は AI-Router・調停役は media の枠だけ・死活は office・qdrant・AI-Router・`/ai/status`)・`ai-features.md`・`AI_Chat.md`。
- **記憶**: `ai-removed-from-rag-system.md` を足し、`MEMORY.md` の索引と、古くなった記憶 (`registry-driven-service-monitoring`・`chat-code-sandbox`・`llm-provider-openai-compat`・`task-queue-and-stage-batching`) の先頭に「11-01 に置換」と書いた (事実は消していない)。
- **rag-core の整理**: 本番でも試験でも誰も呼ばない `transcribe_bytes`・`transcribe_via_whisper_service` (とその試験)・`LocalGpu`/`local_gpu`・`launcher_selection_from_env`・`selected_backend_label_from_env`・`default_chat_group`・`widest_row`・`ffprobe_in`・`image_upscale_native_model_name`・`image_upscale_offered`・`Settings::to_layer` を消した。試験だけが使うもの (`to_endpoint`・`use_endpoint`・`for_tool`・`active_pull`・`same_melody`・`is_configured` ほか) と、AI-Router が使うもの (`arbiter::gpu`・`gpu_group`・`llm*`・`ai_services`・`ai_service_client`・`ollama`・`thinking`・`tool_policy`・`row_choice`) は D2 まで残す。`GpuClient` と GPU の通信の型 (`arbiter/protocol.rs`) は fs からも索引ワーカーからも呼ばれないが、`GpuGroups` が実装している trait なので、D2 で AI-Router へ一緒に移す。
- **dev** (`42a0f727`): HEAD を `git archive` で `clean-src` に展開し、`fs`・`rag_index_worker`・`ai_router`・`ai_router_image`・`rag_parse` を release で作り直した (3 分 28 秒)。`apply-config --dev` (loopback の番と env の変更を当てた) のあと `rag-ai-router`・`rag-backend`・`rag-index-worker` を再起動。`/api/fs/system/version` が `42a0f727`・`dirty: false`。実物で確かめた: `/ai/status` (chat のモデルは AI-Router の行・`voice_input`・`speech_output` が true・`tools` に files のツールと AI-Router の `tool_search`)・`/config/ai-backends` (`{purposes, models, pinned, router}`)・`/system/services` (office・qdrant・ai-router の 3 行)・チャットの 1 ターン (89 の出来事・`done`)。索引ワーカーのログに、古い版が出していた `ai_chat_ytdlp_enabled` の警告は、再起動のあとは無い。**未**: 設定の画面を dev の実ブラウザで開く・音楽と画像の生成・`./async-setup.sh --dev` の全体 (コンテナを作り直す道)・`60-builds.sh` の実際の組み立て。

## 残り (4 回目に回す)

- CLIP のモデル名 (`PHOTO_IMAGE_EMBEDDING_MODEL`) を AI-Router の答えで読む形に (AI-Router の `/v1/engines` に clip の欄を足し、`photo_embedding::model_id` の呼び手 8 か所を答えから読む。env を消す)。
- 設定の `Settings` の運び役の行を、AI-Router へ移す (D2) まで残している (`Kind::Carried`)。
- `./async-setup.sh --dev` の全体と、設定の画面の実ブラウザでの確かめ。

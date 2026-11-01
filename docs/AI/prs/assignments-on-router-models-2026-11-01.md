# 用途の割り当てを AI-Router のモデルの id に (段 C5a、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/open/ai-router-2026-11-01.md) の C5a。前の段は [index-on-ai-router-2026-11-01.md](index-on-ai-router-2026-11-01.md) (C2。「残り」の最後の項目)・[chat-on-ai-router-2026-11-01.md](chat-on-ai-router-2026-11-01.md) (C3)・[ai-router-engine-info-2026-11-01.md](ai-router-engine-info-2026-11-01.md) (R8。「決めてほしいこと 1」)。束は [llm-bundles-2026-11-01.md](llm-bundles-2026-11-01.md) (B2)・[chat-bundles-in-menu-2026-11-01.md](chat-bundles-in-menu-2026-11-01.md) (F5)。使い方は [docs/ai-features.md](../../ai-features.md) の「LLM の束」の前の節。

## 何が起きていたか

呼ぶ所は C2・C3・C4 で AI-Router に替わったが、**どのモデルに頼むか**の設定 `ai_assignments` (キャプション・字幕の翻訳と吹き替えの訳・チャットの既定) は、RAG-System の `ai_endpoints` の表の `id` を持っていた。呼び手は「RAG-System の表と AI-Router の表が同じ `id` の行を持つ」ことに頼って、その `id` を AI-Router に送っていた (C2・R8 の担当の指摘)。C5 で RAG-System の表を消すと成り立たない。束 (`ai_model_bundles`) も RAG-System の設定として持っていて、AI-Router の束 (`router.db`) と二重だった。

## 何を変えたか

用途の割り当ての値を、**AI-Router の `GET /v1/models` の `id`** (行の `id` か束の名前) にした。要求は `model` にその `id` をそのまま入れ、行・束の解決 (束の行選びは AI-Router の `choose_member`) は AI-Router がする。RAG-System の表の `id` は割り当てに使わない。

| 何 | どこ |
| --- | --- |
| **割り当ての読みを 1 か所に**: AI-Router が言ったモデル (`capabilities` の LLM の行と束) の一覧 `models`、用途ごとの行き先 `effective`、チャットの既定 `chat_default`、仕事を出すときの「落ちていない最初の 1 つ」`first_answering`、答えがまだ無いときの `for_work`。保存した `id` が AI-Router に無ければ飛ばし、残りが無ければ既定に戻る | `src/services/assignments.rs` (新規) |
| チャットの既定: `ai_assignments.chat` の `id` を (行でも束でも) そのまま。落ちている・AI-Router に無いときは、答えている最初の束、無ければ最初の行 | `ai_chat/provider.rs` の `default_router_model` |
| キャプション: `ai_assignments.caption` のモデルのうち、落ちていないと AI-Router が答え、画像を読めるものを、窓の頼みごとの `model` に (束の `id` も通る。窓が束の行を 1 つ選び、窓の `row` がそれ)。`RemoteFlags::caption_candidates` (RAG-System の表の行) を廃した。`[]` は「付けない」のまま。割り当てが無く既定の行も無い (公開 API の行だけ) ときは、タスクをキューで待たせる | `workers/rag_index_worker/{stages,config,captions}.rs`・`workers/rag_index_state.rs` (`captions_off`) |
| 字幕の翻訳と吹き替えの訳: `translation_models` / `translation_model` (AI-Router のモデルの `id` を `Translator` に)。RAG-System の `row_choice`・`LlmModel`・「AI-Router の表にある行だけ」の突き合わせを消した | `services/subtitle_translate.rs`・`api/subtitle_translate.rs` |
| 設定の画面の報告 `GET /api/fs/config/ai-backends`: `models` (AI-Router の行と束。落ちている行も載せ、`purposes` で受けられる用途を言う) を足し、`purposes[].rows` を `purposes[].models` に (ids)。`/ai/status` の管理者の「キャプションのモデル」も AI-Router のものから | `api/ai_backends.rs`・`ai_chat/status_payload.rs`・`api/response_types.rs`・`ai-types` の `aiApi.generated.ts` (`AssignableModel`・`ModelKind`) |
| 画面 (`Config/AiBackends/UsageAssignments`・`aiAssignments`): 選択肢を報告の `models` から出す (行の後ろに束。束は「束 · N 行 (動いているのは M 行)」)。保存した `id` が一覧に無ければ、そのまま出して「AI-Router にありません」。届かないとき (設定していない・届かない・使えるモデルが無い・セットアップの画面) は、保存した値をそのまま出し、理由を 1 行言う。キャプションに公開 API の行を選ぶと課金の警告。RAG-System の表の行を消す・サービスを替える操作が割り当てに触る処理 (`withoutRow`・`purposes_dropped`・`eligibleRows`) を消した | `apps/frontend-web/src/components/Config/` |
| 束の編集: RAG-System の `ai_model_bundles` はもう読まない (チャットの既定の束の判定 `chat_default_bundle` を使う所が無い)。束は AI-Router の管理画面 (F7) で編集する。RAG-System の画面は束を「選ぶ」だけ (これまで編集する画面は無かった) | 上の表 |
| 管理画面 (`ai-router-admin`) の `isLlmService` は RAG-System の `types/config.ts` から借りていた (これまで割り当ての処理が使っていた) ので、管理画面の中に移した | `ai-router-admin/src/screens/bundles/bundleDraft.ts` |
| 利用者向けの文書・設定の説明 | `docs/ai-features.md`・`docs/AI_Chat.md`・`docs/ai-router.md` (「用途の割り当て (段 C5a)」)・`docs/setup.md`・`rag-deploy.toml.example`・`setup/host/10-settings.sh`・`docs/settings-reference.toml` |

## 判断

- **既定の「公開 API を避ける」は `external` で見る。** これまで、キャプションの既定は公開 API の行を避け (画像を全部送り、1 枚ごとに課金されるため)、字幕の翻訳の既定は「この機械の行」だけだった (書き起こしを頼まれずに外へ送らないため)。AI-Router の `capabilities` は行の `external` (公開 API) は言うが、「この機械か別のノードか」は言わない (RAG-System と AI-Router が別の機械になりうるので、「この機械」はもう意味が無い)。字幕の翻訳の既定の根拠は「公開 API に出さない」に狭まる。別のノードの AI-Router の行は、管理者が AI-Router のトークンの方針で RAG-System に見せた行なので、RAG-System が使ってよい行とみなす。`router/` に足す必要は無いと判断した。
- **束は、書いたときだけ。** `capabilities` は束の中の行を言わない (公開 API の行が混ざるか分からない) ので、キャプションと字幕の翻訳の既定には束を使わない。束を使いたい管理者は、割り当てに束の名前を書く (複数の機械へ振り分けるには束が要る)。
- **複数書いたときは「落ちていない最初の 1 つ」。** これまで RAG-System が `row_choice` (同じグループの仕事が少ない行) で選んでいたが、グループは AI-Router の持ち物で、RAG-System は知らない。振り分けは束 (AI-Router の `choose_member`) の仕事にした。画面の複数選択は、選んだ順でなく一覧の順に保存する (一覧は AI-Router の並び)。
- **AI-Router に届かないとき**: 設定の画面は保存した値を出し、届かないと言う。バックエンドは、AI-Router が一度も答えていない間は、キャプションと字幕の翻訳を始めない (行き先が分からない。キャプションは `Down` でキューに待たせ、翻訳は 503 `unavailable`)。前の答えは、一時の失敗の間は残る (C1 の `RouterState`) ので、AI-Router の再起動で割り当てが外れることは無い。
- **古い値は書き換えない。** 前の形 (RAG-System の表の `id`) の値は、AI-Router に同じ `id` の行があればそのまま使え、無ければ既定に戻る。保存し直しもしない (移行のコードは書かない)。dev の DB は、`id` が同じだったので、そのまま動く。
- **`rag-core` は変えなかった。** `AiAssignments` (`rows_for` ほか、RAG-System の表に照らす読み)・`Settings::llm_models()` が割り当てから決める `caption`/`chat_default` の印・設定の行 `ai_model_bundles` とその検査・`row_choice`・`llm_bundles`・`LlmClient` は、そのまま残してある。使う所が本番の RAG-System の中に残っているのは下の「C5 に回す」だけ。**`ai_model_bundles` の設定の行は、C5 でも消せない**: AI-Router の `router/src/turns/settings.rs` が、ハーネスに渡す `Settings` の `ai_model_bundles` に自分の束を詰め、`harness/src/llm_calls.rs` が読む。AI の部分を AI-Router のリポジトリへ移す (D2) ときに、RAG-System の設定から外れる。それまでは「RAG-System では使わない」と設定の説明に書いた。
- **タイトル付け・RAG の回答**: 依頼の例に挙がっていたが、本番のコードに RAG-System が LLM を呼ぶ所は無い。会話の題名づけ (`persistence::name_first_turn`) は `#[cfg(test)]` だけ (C3 でターンが AI-Router に移ったときから、本番では呼ばれず、題名は最初の発言から作る)。`search_rag` は文章を探して返すだけで、LLM を呼ばない。

## grep の結果: RAG-System の中で LLM の行を選ぶ所

本番の `apps/backend-rs/src` を `row_choice`・`llm_bundles`・`LlmClient`・`for_row`・`llm_slots`・`llm_models`・`rows_for`・`chat_default_bundle`・`caption_models` で洗った。

- **この段で AI-Router の `id` に替えた**: チャットの既定 (`provider.rs`)・キャプション (`rag_index_worker/stages.rs`・`rag_index_state.rs`)・字幕の翻訳と吹き替えの訳 (`subtitle_translate.rs` の 2 つ)・設定の画面の報告 (`ai_backends.rs`)・`/ai/status` のキャプションのモデル (`status_payload.rs`)。
- **C5 に回す (消す・移す) もの**: どれも割り当ては読まない。
  - `benchmarks/mod.rs`・`benchmarks/heavy.rs`: RAG-System の表の行のベンチマーク (`LlmClient`・`AiService::for_row`)。ベンチマークは C5 (方針の行)。
  - `services/model_answers.rs`・`api/ai_backends.rs` の `rows` (`auto`): RAG-System の表の行のサーバーに尋ねた答え。行の編集 (これも C5 で AI-Router の管理画面に移る)。
  - `api/ai_chat.rs` の `make_llm_ready` (`/api/v1/worker/llm/ready`): インデックスのワーカーがモデルを取り寄せるための入口。窓の方式にしてから、ワーカーは呼んでいない。C5 で消す。
  - `ai_chat/voice.rs`: 声の入力の whisper の行選び (`row_choice`)。LLM でなく whisper の行で、AI-Router の音声の API に替える仕事 (C5)。
  - `services/context.rs`・`app/build.rs`・`ai_chat/context.rs` の `llm_slots`・`row_choice`・`llm_models`、`services/liveness.rs` の `RowLiveness` の実装、`services/user_jobs/mod.rs` の `separation_served`・`upscale_served` が受ける `RowLiveness`: 上の持ち物。C5 の「GPU の順番待ち・エンドポイントの表」と一緒。
  - `ai_chat/status_payload.rs` の `offered_tool_names` の `delegable_rows(models, default_chat_model(models), …)`: 画面のツールの案内に `task` を出すかを、RAG-System の表の LLM の行 (2 本以上) で決めている。サブエージェントは AI-Router のハーネスで動くので、数えるのは AI-Router の行にすべき (C5 の「`/ai/status` の `mcp` の節」と同じ扱い)。
  - `core/` の `AiAssignments::rows_for`・`llm_bundles`・`row_choice`・`LlmClient` ほか: C5 (AI-Router へ移す分は D2)。

## どう確かめたか

`cargo test` は、`fs` の本体と並べて、割り当ての試験を足した。

- **新規の試験** (`cargo test -p fs --lib`): `services::assignments` 5 件 (AI-Router の行・束の一覧と受けられる用途・チャットの既定が行・束・古い `id`・落ちた行・キャプションと字幕の翻訳が保存した順・古い `id` を飛ばして既定・`[]` は付けない・字幕の `[]` は未設定・公開 API を既定にしない・束は書いたときだけ・最初に答えるもの)。`api::subtitle_translate` に「割り当てた `id` が、保存したまま `model` に載る (束 `pair` も)。古い行の `id` は最初に答えるモデル」。`ai_chat::router_tests` に「モデルを選ばないターンは、割り当てたモデルを `model` に載せる (行・束・古い `id` は AI-Router の既定)」。`rag_index_worker::stages` の書き直し (束も窓の `model` に・古い `id`・公開 API だけ・`[]`)。`services::subtitle_translate`・`api::ai_backends`・`api::jobs` を、AI-Router の `capabilities` の行で組み直した。
- `cargo clippy --workspace --all-targets -- -D warnings`: 0 件。
- 画面: `tsc` 0 件・ESLint (`Config`)・`vitest` の `Config`・`locales`・`__tests__` 全部 (240 件) が通る。新規は `aiAssignments` 4 件・`UsageAssignments` 5 件 (一覧は報告の `models`・束も行と同じに選べる・保存した `id` が一覧に無いときの表示・届かないときの 4 つの言葉・公開 API の課金の警告)。`ai-router-admin` の `tsc`・ESLint・`vitest` 27 件。
- e2e の場面を足して (`settings-ai-usage-away`: 届かないとき)、`settings-ai-usage`・`settings-ai-usage-bundle` の模擬を AI-Router のモデルにし、暗い・明るいで撮って目で見た (一覧の束の項目・「停止中」・届かないときの注意と保存した値)。
- 設定の表の検査 `scripts/check-settings-registry.sh` の (a)(e)(f) は OK、`docs/settings-reference.toml` は `async-setup.sh settings --toml` で作り直した。

## 見つけたこと (この段の外)

**この作業ツリーの `target/` の `rag-core` は、`c4tree` (C4 の担当が作った `git archive` の写し、`/tmp/claude-…/scratchpad/c4tree`) のパスで組まれたものが残っていた**。`rag-core` の `source_scan::BACKEND_DIR` は `CARGO_MANIFEST_DIR` を実行ファイルに埋めるので、番人の試験 (`rust_sources`) と生成物の書き込み (`RAG_WRITE_GENERATED`) が、作業ツリーでなく `c4tree` のファイルを見て・書いていた。`cargo clean -p rag-core` は `target/` の root 所有のファイルで途中で止まったが、`rag-core` の成果物は消えたので組み直され、今は作業ツリーのパスになっている。

そのために、**HEAD の番人が 11 件落ちる** (この段の変更は関係ない。どれも C3 の続きで入った `router_tests.rs`・`fake_turns.rs`・`media.rs` の削除などに、番人の名簿が追随していない):

- `fs`: `api::error::tests::api_errors_are_app_errors` (`fake_turns.rs` の `StatusCode`)・`chat_files_of_the_server::every_file_of_the_chat_has_a_place` (`chat_file_jobs` が名簿に無い)・`duplicate_functions` (`server_ports.rs` の `check_save`/`save`・`copy_bytes`/`copy_thumbnail`)・`layering` (`router_tests.rs` が `crate::api::test_support`)・`fsops::tests::the_tree_changes_only_through_file_ops` (`router_tests.rs` の `link_child`)
- `rag-core`: `converter::only_yt_dlp_keeps_the_network` (yt-dlp の使い手が 0 になった)・`http::replies_of_ai_services_are_read_through_the_bounded_readers` と `the_scan_keeps_the_code_after_the_tests_of_the_real_files` (`src/ai_chat/media.rs` が無い)・`logging::source_tree_logs_through_tracing_not_the_console` (`ai_chat/util.rs`)・`metadata::save_inode_is_only_called_where_inodes_are_made` (`router_tests.rs:43`)・`converter_sandbox` の 1 件 (前から)
- 名簿は `rag-core` の試験 (`core/src/http.rs`・`logging.rs`・`metadata.rs`・`converter.rs`) にある。この段は `rag-core` を変えないので、直していない (報告のみ)。

これらのほかに、前から落ちる 3 件 (`pdftotext_and_soffice…`・`a_job_reserves_the_disk…`・`a_child_cannot_read_the_workers_environment`) が落ちる。

## dev での確かめ

`7739abec` の `git archive` を dev の `clean-src-c5a` でビルドし (`--workspace --bins`、3 分 24 秒)、`rag-ai-router`・`rag-backend`・`rag-index-worker` を入れ直した (`/system/version` が `7739abec`・`dirty: false`)。スキーマの変更は無い。本物の Ollama (`gemma4:e4b`)・本物の `rag-ai-router` で確かめた。

| 確かめたこと | 結果 |
| --- | --- |
| 設定の報告 `GET /config/ai-backends` | `models` に AI-Router の行 1 つ。束を足すと (`ai_router bundles set`) 行の後ろに `kind: bundle` で出る (`rows: 1`・`up: 1`)。`purposes[].models` が AI-Router の id になった (前は RAG-System の表の行の id) |
| 割り当てを束で保存 (`PATCH /config`) | `chat`・`caption`・`subtitle_translation` に束 `c5a-pair`。`/ai/status` の既定が束になり、報告の `purposes` も束 |
| チャット | モデルを選ばず会話に送ると、束で動き、答えたメッセージの `row_id` は束が選んだ行 |
| 字幕の翻訳 | 束を割り当てた翻訳が通った (前の形では、束は RAG-System の表に無いので動かなかった) |
| キャプション | 束を割り当て、新しい画像を 1 枚上げると、インデックスのキャプションが付いた (`gemma4:e4b`)。前の形では、窓の行を表の id で探して束は見つからず、待つだけだった |
| 旧い値 | 束を消し、割り当てを AI-Router に無い id (`old-row-id`) にすると、報告・チャットの既定・翻訳が既定の行に戻り、翻訳は通った |
| AI-Router を止めて、バックエンドを起こし直す | `router.reach: down`・`models: []`・`purposes[].models: []`・`assigned: true`、`GET /config` は保存した値を返す。字幕の翻訳は 503 `unavailable`。起こし直すと戻る |

後片付け: 割り当てを `{}` に、束を `[]` に戻し、上げた画像 (`c5a-caption-test.png`) を消した。キャプションの試験のために、写真 `青い髪の少女-アニメ風.png` の `rag_index_state`・キャプションの行を消したが、reconcile が状態を `ok` で採り直しただけで、**この写真のキャプションは dev で無いまま** (再インデックスで戻る。dev のデータ)。

## 残したこと

- 設定の画面を dev の実ブラウザで開いての確かめ (e2e の模擬では確かめた。ホストから dev の Caddy の口 (コンテナの eth0) に届かず、headless Chrome が開けなかった)。
- AI-Router に届かないときの字幕の翻訳の 503 の文は「モデルが無い」のまま (届かないと言う文にもできる)。
- C5 に回すもの: 上の「C5 に回す」。`ai_model_bundles` の設定の行は D2 まで残る。

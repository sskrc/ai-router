# AI-Router の仕上げ (列「後」の最後、2026-11-02)

方針は [ai-router-2026-11-01.md](../plan/done/ai-router-2026-11-01.md)、残りは [ai-router-remaining-2026-11-02.md](../plan/open/ai-router-remaining-2026-11-02.md)。

## 1. 広いトークンに黙って戻る道を塞いだ

### 何が起きていたか

- チャットのターン (`ai_chat/router_turn.rs` の `router_line`) は、AI-Router に利用者ごとの短いトークンを作らせて使う。AI-Router が作らなかったとき (トークンの方針が許さない・古い AI-Router・上限)、**警告を 1 行ログに出して、このサーバー自身の広いトークンと、要求に書いた `end_user` で続けていた**。
- 短いトークンのファイルの持ち主は `token/end_user` になった (`the_files_of_a_short_token_are_its_users`)。広いトークンで預けたファイルは持ち主が `token` だけで、その `end_user` のターンから見えない。逆に、広いトークンはチャットのツールと MCP も呼べるので、利用者のターンが必要以上の権限で動く。どちらも、利用者には何も知らされない。
- 同じ道が声の入力 (`ai_chat/voice.rs`) と画像の説明 (`ai_chat/router_vision.rs`) にもあった。声の入力の試験は、AI-Router の模擬に短いトークンの口が無いまま通っていた。つまり**この道に乗って通っていた**。
- インデックスのワーカーのトークン `worker_router_token()` は、専用の `ai_router_worker_token` が空のとき `ai_router_token` に戻った。しかもワーカー (最も信用しない uid で、ファイルを読む) は、バックエンドの `/api/v1/worker/config` から設定を丸ごと受け取っていたので、専用のトークンを作っても、アプリのトークンがワーカーの手元にあった (RS-12 の分離が、この道で破れていた)。

### 直したこと

| 何 | どこ |
| --- | --- |
| `router_line` は短いトークンだけを返す。作れなかったときは、ターンも声も画像の説明も始めず、**AI-Router の誤りのコードを入れた文** を返す。`session_token_not_allowed` (トークンの方針が許さない)・`too_many_session_tokens` (上限)・`invalid_end_user`・`invalid_ttl`・`narrowing_widens`・`invalid_session_token_request`、届かない・混んでいる・トークンが断られたは `router_trouble` の文、コードの無い答え (古い AI-Router) は `session_token_unavailable`、作れたが使えないトークンは `session_token_unusable`。型 `RouterLine` と `TurnShape.end_user` は消えた (ターンの本文に `end_user` を書く道は無い) | `src/ai_chat/router_turn.rs`・`router_vision.rs`・`voice.rs` |
| `worker_router_token()` は `ai_router_worker_token` だけを返す。無ければ空で、ワーカーは AI-Router を呼ばず、インデックスは待つ。起動のときに、AI-Router と RAG-System のトークンがあって、ワーカーのトークンだけが無いと警告を 1 行出す | `core/src/settings.rs`・`src/app/startup.rs` |
| ワーカーが受け取る設定 (`/api/v1/worker/config`) から、アプリのトークンを外す (`Settings::for_index_worker`)。管理者の `/api/fs/config` は今までどおり | `core/src/settings.rs`・`src/api/config.rs`・`src/api/mod.rs` |
| セットアップの表と注釈の文を直した (「トークンが無ければ `AI_ROUTER_TOKEN` を使う」を消した) | `setup/host/10-settings.sh`・`setup/container/92-ai-router.sh` |

### 判断

- **ワーカーの予備は塞いだ。** 「最小の予備」としては広すぎる。ワーカーに渡す予備のトークンが、チャットのツールと MCP を呼べる (`ai_router_token` の方針は運用者が決めるが、`rag-system` の方針はチャットのために広い)。セットアップは `rag-index` のトークンを必ず作り (`make_first_ai_router_tokens`、`apply-config` も足りなければ作る)、別の機械の AI-Router を使う運用者は `AI_ROUTER_WORKER_TOKEN` を書く。予備が効くのは、手で組んだ構成だけだった。不便より、広い権限に黙って戻らないことを取る。
- **写真のインデックス (`photo_index_worker`) は、バックエンドの中で動く** ので、アプリのトークンを持っていても権限は増えない。それでも `worker_router_token()` を使うので、同じ規則 (専用のトークンだけ) に揃った。1 つのことを 1 か所で決める。
- **アプリが自分のトークンで直接呼ぶ所は、予備ではないので変えていない**: ファイルのジョブ (`user_jobs/router_job.rs`)・検索の問い合わせの埋め込み (`index_router::embed_queries`)・CLIP の問い合わせ・埋め込みのモデルの記録 (`api/embedding_index.rs`)・capabilities の巡回。どれも利用者のファイルを AI-Router に預けず、`end_user` も名乗らないので、持ち主が `token` のファイルをこのサーバー自身が読む。
- **アプリのトークンに `end_user` ごとの読み取りは許さない** (`the_files_of_a_short_token_are_its_users` のまま)。

### 試験

- `ai_chat::router_tests::a_router_that_will_not_make_the_short_token_is_not_asked_for_the_turn` (新規): 偽の AI-Router が短いトークンの作成を 403・429・400・404 (コード無し) で断ると、ターンは始まらず (`POST /v1/turns` が 0 件)、ファイルも預けず、画面に断ったコードの入った文が出る。
- `…::the_short_token_is_the_only_way_to_the_user_scoped_calls_too` (新規): 画像の説明も、短いトークンが作れなければ AI-Router に聞かない。
- `ai_chat::voice::tests::a_router_that_will_not_make_the_short_token_is_not_asked_to_transcribe` (新規)・`a_short_recording_comes_back_as_words…` (短いトークンで呼ぶことを確かめる。声の試験の模擬の AI-Router に、短いトークンの口 (`/v1/session-tokens`) と、短いトークンの認証を足した。`services/fake_router.rs`)。
- `api::config::tests::the_index_worker_is_not_given_the_apps_router_token` (新規)・`settings::tests::the_router_rows_are_a_url_and_a_secret` (ワーカーのトークンは専用だけ・予備なし・ワーカーへの設定からアプリのトークンが消える)。
- `cargo test -p fs --lib -- ai_chat api:: workers:: services::` 1,019 件通る。`cargo test -p rag-core --lib settings` 20 件通る。`settings.generated.ts` を `RAG_WRITE_GENERATED=1` で作り直した (注釈の文だけの差)。

## 2. ストレージの PDF・Office を `read_file`・`open_original_file` が文字で読む

### 何が起きていたか

- A5 ([chat-document-text-2026-11-01.md](chat-document-text-2026-11-01.md)) は、チャットの添付と `chat:<id>` だけを直した。ストレージのファイルの `read_file`・`open_original_file` は、PDF・docx などをバイト列のまま UTF-8 として読んで文字化けを返していた (`ai_chat/fs_helpers.rs` の `read_file_content`・`analyze_original_file`)。

### 直したこと

- `fs_helpers::read_document_words(name, path, max_chars)` を 1 つ作り、ストレージの 2 つの読み方 (`read_file_content`・`analyze_original_file`) と会話のファイルの読み (`chat_files::read_text`) が同じ関数を通る。中は読める上限 (`AI_READ_TOOL_MAX_FILE_BYTES`、既定 16 MiB) までを `read_capped` で読み、`document_words` (A5 の取り出し) に渡す。
- 上限を超える文書は、切らずに断る (バイト列の頭だけでは本文にならない)。文字が取り出せなかった文書は、バイト列を返さずにエラー。どちらも `Failure::Final` (同じ呼び出しを繰り返さない)。誤りの文は A5 と同じ (「`<名前>` から文字を取り出せませんでした…」)。
- 判定は拡張子の表 (`media_types::is_document_extension`) で、文字の判定より前。`read_file_content` と `analyze_original_file` の戻りの型を `Result<_, ToolError>` にした (呼び元は `?` のまま)。
- 利用者向けの `docs/AI_Chat.md` を直した。

### 試験

- `ai_chat::operations::document_read_tests::a_document_of_the_storage_is_read_as_its_words` (新規): txt・docx のストレージのファイルを `read_file`・`open_original_file` で読むと本文が返り (バイト列は出ない)、壊れた docx は「文字を取り出せませんでした」で `Failure::Final`。
- `…::a_pdf_of_the_storage_is_read_as_its_words` (新規): PDF (`common::document_text::pdf_saying` を試験用に共有した)。`pdftotext` が無いホストでは飛ばす。このホストでは `pdftotext` があり、通った。

### 残したこと

- 読んだ記録 (`record_text_read_for_edit`) は変えていない。docx・PDF は UTF-8 でないので記録されず、RTF は UTF-8 の文字として記録される (前から)。気づいたこと: **削除前の「読んだか」の確認 (`verify_before_destructive`) は、バイナリのファイルでも記録を要求するが、記録するのは UTF-8 のファイルだけ**なので、PDF・画像などを読んだあとでも削除の確認に通らない (前から。設計の判断が要る)。

## 3. 持ち越しの小さいもの

- **`traceTimeline.ts` の並び** (`chat-parallel-reads-2026-11-01.md` の「画面の細かい揺れ」): 終わった呼び出しの行を、結果の位置ではなく開始の位置に置いた (`callEntries`)。同じ返信で並べて走らせた読むツールが、一部が終わった途中でも、呼び出した順に並ぶ。`parallelToolTrace.test.ts` に 1 件足した (後の呼び出しが先に終わる場合)。`traceTimeline.test.ts` は変わらず通る。
- **確かめて済んでいたもの**: `useJobRows` が `isActiveState` を読むのは `./jobState` (F6c 後は `apps/chat-ui/src/jobState.ts`)。カードを押したあとの置いたファイルの描画 (`useOperationApprovals.ts` が結果の `generated` を読む)。設定の画面の `embedding`・`image-gen` の訳は `translation.json` にある。
- `TODO`・`FIXME` の類をこの計画に関わる所で `grep` した: 無かった (見つかるのは試験の文字列と、古い 3D の取り込みのライブラリだけ)。

### 直さずに一覧にしたもの

設計の判断や実機が要るので、直していない。まとめは [ai-router-remaining-2026-11-02.md](../plan/open/ai-router-remaining-2026-11-02.md) の「ほかの持ち越し」。

## 4. 文書の整理

CLAUDE.md の「一部だけ済んだら分ける」に従った。方針は、D2 (許可待ち)・C3 と C5 の実機の確かめ・段 S の残りが済んでいない、一部だけ済んだ文書だった。

| 文書 | 行き先 | 理由 |
| --- | --- | --- |
| `plan/open/ai-router-2026-11-01.md` | 元の名前のまま `plan/done/` | 設計と、済んだ段 (A・B・R・C・F・D1・D3) の記録。コードのコメントが指すのは、この設計 |
| 残り | `plan/open/ai-router-remaining-2026-11-02.md` (新規) | D2 (許可待ち。手順を今のツリーのパスで具体的に書いた)・C3 と C5 の実機・段 S は別の文書への案内・設計の判断が要る持ち越しと、実機が要るものの一覧 |
| `plan/open/ai-router-sonnet-prompts-2026-11-01.md` | 元の名前のまま `plan/done/` | 方針の補助。D2 の手順は残りの文書に移した |
| `research/open/ai-router-current-state-2026-11-01.md` | 元の名前のまま `research/done/` (`-remaining` は作らない) | 事実だけの調査。そこから出た修正は全部入り、残るのは調査の事実でなく修正の仕事 (D2・実機) で、方針の残りが持つ。先頭に理由を書いた |

- 段 S の文書 (`ai-router-security-fixes-remaining-2026-11-02.md`・`ai-router-security-review-remaining-2026-11-02.md`) は、別の担当が分け済みなので、内容は触っていない。
- `docs/AI/README.md` の索引を直し、動かした 3 つの文書へのリンク (`prs/`・`docs/`・`research/` の約 55 文書。パスの `open` を `done` に直しただけ) を直した。方針の中の、元の `../open/` (動いた先の `done/`) と段 S の残りへのリンクも直した。
- **`scripts/check-doc-links.py` が、前から 34 件のリンク切れを出していた** (1 件は今回の移動、32 件はこの計画より前の移動や削除。`AIChat/` を `apps/chat-ui/` へ移した F6c などで、古い文書が指す `apps/frontend-web/src/components/AIChat/…`・`schema.rs`・`prompt.rs`・`embedding_native.rs` などが無くなった)。古い文書の、存在しないソースへのリンク 31 件はリンクを外して `コード` の書き方にし、`docs/ai-router.md` の見出し `高解像度化 (`upscale`)` は、リンクの検査の切り方に合わせて `高解像度化 (upscale)` にした。0 件になった。
- `scripts/check-code-doc-refs.py` は、この計画の外の 2 件を出す (`webvensimEmbed.ts` が指す `docs/EMBEDDING.md` は、別のリポジトリ (WebVensim) の文書。`sqlite_preview.rs` が指す `PA-12` は `security-review-2026-10-07.md` に無い)。どちらも前からで、直していない。

## 5. 最後の通しの検証 (2026-11-02、HEAD `4673fbd4`)

| 確かめ | 結果 |
| --- | --- |
| `cargo test --workspace` | 全部通る (fs 1,527・rag-core 523・ai-router 323 ほか)。前から落ちていた 3 件 (`a_child_cannot_read_the_workers_environment`・`pdftotext_and_soffice`・`rag_index_worker` の `/proc/<pid>/environ`) も、今回は通った |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 件 |
| 画面 (frontend-web) | tsc 0 件・ESLint エラー 0 件 (警告 103 件は前から)・vitest 220 ファイル 1,813 件 |
| chat-ui・ui-kit・ai-types・管理画面・SDK | tsc 0 件・ESLint 0 件 (ai-types は tsc だけ)・vitest 309・211・46・71 件 |
| e2e の台本 (`checks.mjs` の 5 組) | chat 24 件・explorer・photos・preview・simulation 計 68 件、全部通る (`checks.mjs` を 1 本で流すと explorer の途中で 25 分の上限に当たるので、explorer 以降は 1 組ずつ流した) |
| `pnpm check:example` | chat-ui の例 8 件・`example-minimal-chat` 15 件 (本物の `ai_router` を使い捨ての DB で起こす) 全部通る |
| 管理画面の e2e (`apps/ai-router-admin/e2e`) | **最初は 7 件落ちた**。下の「見つけて直したこと」 |
| `scripts/check-settings-registry.sh` | 全部 OK (前から (c)(f) が落ちていた。下) |
| `scripts/check-doc-links.py` | 0 件 (前から 34 件。4 を参照) |
| `bash -n async-setup.sh` | 通る。`shellcheck` はホストにもコンテナにも無く、`scripts/check-shell.sh` は流せなかった |

### 見つけて直したこと

- **AI-Router の管理画面の書き込みが 403 `origin_not_allowed` で全部断られていた** (`router/src/api.rs` の `authenticate`)。段 S の CORS の直しが、`Origin` を付けた要求をトークンの `cors_origins` と照らし、挙げていなければ断る。ブラウザは**同じ出どころの書き込みにも `Origin` を付ける**ので、AI-Router が配る管理画面からのトークンの作成・方針の変更・表と束の保存が、`cors_origins` の無いトークンで全部断られた (読む GET は `Origin` が付かないので通っていた)。管理画面の e2e が落ちて分かった。dev に管理画面は入っていなかったので、実機では出なかった。`Origin` が要求の `Host` と同じ (スキームは見ない) なら AI-Router 自身の出どころとして通す (`cors::is_own_origin`)。別の出どころは今までどおり断り、自分の出どころには CORS のヘッダを付けない。試験 `the_routers_own_origin_is_not_another_origin`。`Host` を書き換えて中継するプロキシの後ろでは、画面の出どころを `cors_origins` に挙げる (`docs/ai-router.md` に書いた)。
- **`scripts/check-settings-registry.sh` の (c) 16 件**: 別の担当の `ai_chat/deployment_env.rs` の `seconds(name, ..)` が env を読むヘルパと見なされ、同じ名前の別の関数 (`wav::seconds` ほか) の呼び出しが「名前を決められない env の読み」になっていた。ヘルパを `env_seconds` に改名した。(f) の 1 件は `AI_ROUTER_BIN` (例の確かめが使う node の道具の変数) を許可リストに載せた。`docs/settings-reference.toml` を表に合わせて作り直した (2 行の説明が足りなかった)。

### dev (HEAD から作り直して確かめた)

- HEAD を `git archive` → dev の `clean-src` で `fs`・`rag_index_worker`・`rag_parse`・`ai_router`・`ai_router_image` を release で作り (3 分)、`rag-backend`・`rag-index-worker`・`rag-ai-router` の順に入れ直し、`apply-config --dev` を当てた。`GET /api/fs/system/version` が `4673fbd4`・`dirty: false`。
- `apply-config --dev` が「AI-Router のトークンにセットアップの方針を当てる」ので、dev の `rag-system` トークンに `tools` が入り、`/ai/status` の `tools` に `media_transcript`・`view_image`・`ask_user`・`web_search` などが出た。**管理者のトークンを作る操作は要らなかった** (C3 の未の項目の手順は不要だった)。
- 実の `gemma4:e4b` で: チャットの 1 往復 (`list_files` を呼んで答える)・`search_rag` (AI-Router の埋め込みで問い合わせ、候補が返る)・`ask_user` (質問のカードが出て、ターンが答えを待つ)・読み上げ (`POST /ai/speech` が `audio/wav` 79 KB)・写真検索 (CLIP、1 件)。`/config/ai-backends` が、埋め込みのモデルの記録と AI-Router の行が `compatible`。`rag-index` のトークンは `live`。
- **確かめられなかったこと**: インデックスのワーカーが専用のトークンで動くことの実物での確認 (ワーカーの設定の取得を、同じ uid の `curl` で再現しようとしたが、`Workers only` と断られた (principal の決め方)。専用のトークンだけで動くことは試験で確かめた)。画面を開いての確認 (ホストから dev の Caddy に届かない)。

### 片づけ

- dev の `/var/lib/rag-system/dev/` の、この計画の担当が作った展開木 (`clean-src-b5b`・`-b5c`・`-c3`・`-c4`・`-rs`) とログ (`build-*.log` 9 本)、コンテナの `/root` の展開用の tar 10 本を消した。`clean-src` は、手順 (`dev-env-drift-on-deploy.md`) が使う場所で、今回の HEAD を展開してある。`agent-c-target`・`test-target`・`backend-test-target` はこの計画のものか分からず (10-23〜24 の日付)、残した。
- ホストの作業用の置き場 (`c2target` 15 GB・`c2tree`・`c2btree`・`c4tree` ほか) と `e2e/out/`・`examples/out/` の撮ったものを消した。`apps/backend-rs/target` (共有の cargo の出力) は 114 GB で、ホストのディスクの空きは 58 GB。必要なら `cargo clean` で空く (次のビルドが長くなる)。

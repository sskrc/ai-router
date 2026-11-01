# RAG-System を AI-Router につなぐ: クライアントと設定と「使える機能」(段 C1、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/done/ai-router-2026-11-01.md) の C1 (設計は §5・§10)。前の段は [ai-router-setup-2026-11-01.md](ai-router-setup-2026-11-01.md) (R7: トークンの置き場と `AI_ROUTER_URL`・`AI_ROUTER_TOKEN` の設定の置き場)・[ai-router-vram-self-report-2026-11-01.md](ai-router-vram-self-report-2026-11-01.md) (R7b)・[ai-router-turn-api-2026-11-01.md](ai-router-turn-api-2026-11-01.md) (R6)。利用者向けの文書は [docs/ai-router.md](../../ai-router.md) の「RAG-System からつなぐ」と [docs/setup.md](../../setup.md)。

## 何が起きていたか

AI-Router (R1〜R7) は動くが、RAG-System はそれを知らなかった。RAG-System が「AI の何が使えるか」を決める道は、エンドポイントの表の行 (`Settings::has_service`・`family_rows`) と、その行のサーバーを調べる死活の巡回 (`Liveness::answers`) だった。AI-Router に AI の機能を分けるなら、この判断が AI-Router の答え (`GET /v1/capabilities`、トークンで使えるもの) に替わらなければならない。呼ぶ所を載せ替える (C2〜C4) 前に、判断だけを先に替える段。

## 何を変えたか

### クレート `ai-router-client` (`apps/backend-rs/router/client/`)

AI-Router の API の型つきのクライアント。`rag-core` だけに頼り (番人 `guards.rs`)、HTTP のクライアントは作らず呼び手の `Clients` の `ai` を使う (`RouterClient::of(&clients, url, token)`。アドレスかトークンが空なら `None`)。呼び手が C2〜C4 で要る道を、型で包んだ。

- `capabilities`・`embed` (base64 で受けて `f32` に戻す)・窓 (`open_window`・`renew_window`・`close_window`。更新で窓が無いのは `None`)・ファイルの仮置き・ジョブ・`transcribe`・`speech`・`generate_images`・`ocr`・`faces`・`clip_images`・`clip_text`・ターン (`start_turn`・`follow_turn`・`answer_host_call`・`decide`・`stop_turn`。`TurnStream` が SSE を `TurnEvent {seq, kind, data}` に読む)・`create_session_token`
- 呼び出しごとの指定は `CallOptions {class, window}` (`X-AI-Priority`・`X-AI-Window`)
- 失敗は `Error` (`Unreachable`・`Status {status, code, retry_after_seconds}`・`Unreadable`)。判断は `code` と `is_temporary()`・`is_invalid_token()`。接続の失敗の文には AI-Router の URL を入れない。トークンは `Debug` に出ない (短いトークンも)
- ターンの本文と出来事は、ハーネスの JSON のまま (`impl Serialize`・`serde_json::Value`)。ハーネスの型に読むのは C3 の側。`ai-router-client` は `ai-harness` に頼らない

**型の共有**: 答えの型 (`Capabilities` ほか・`Reach`・`Concurrency`) はクライアントに 1 つ書き、`ai-router` が使う (向きは `ai-router` → `ai-router-client` → `rag-core`)。`ServiceKind` は `rag-core` の `ai_services` に移した (`Offered` と `Settings::in_effect` が読むため)。系統の名前の対応は、マニフェストの `family` から引く (`ServiceKind::of_service`。LLM の名前を `rag-core` の `llm.rs` の外に書かない番人があるため、名前の直書きをやめた)。`policy.rs`・`liveness.rs` は同じ名前で再エクスポートしているので、`ai-router` の呼び元は変わらない。

**試験** (`router/src/client_tests.rs`): `ai_router` の本物の `api::router` を TCP で立て、クライアントで呼ぶ。偽の AI ワーカー・エンジン・埋め込みサーバー・チャットのサーバーを後ろに置く。8 件: capabilities (方針で切れる・巡回に従う・401 と届かないの区別)・窓・ファイル・埋め込み (16 件ずつ・窓の下だけ)・各サービス・ジョブ・ターン (流れの読み・`after` の続き・コード)・短いトークン。

### 設定 `ai_router_url`・`ai_router_token` (`core/src/settings.rs`)

`settings!` の 1 行ずつ。URL は空か `http(s)://` (検査 `http_url_or_empty`)、トークンは `[Secret]` (設定画面とセットアップのページには出ず、空欄で保存すると設定済みのものが残る)。R7 のセットアップが作った `AI_ROUTER_URL`・`AI_ROUTER_TOKEN` と名前と読み先を揃えた:

- `AI_ROUTER_URL` の既定は、設定の表の `!code` にした (表の既定が `$AI_ROUTER_LISTEN_PORT` を含み、`settings!` の既定と突き合わせる試験が合わないため)。`20-config.sh` が、同じ機械に AI-Router を入れるなら `http://127.0.0.1:<AI_ROUTER_LISTEN_PORT>` を入れる。入れないなら空 (AI の機能なし)
- `AI_ROUTER_TOKEN` は、書かなければ、コンテナの `/etc/rag-system/ai-router-tokens/rag-system` (root の 0600) の中身を、`write_backend_env` が `backend.env` に書く (`ai_router_token_for_backend`。バックエンドは root でないので、ファイルを直には読めない)。最初の入れ方ではトークンはユニットが動いたあとに作るので、`make_first_ai_router_tokens` が作ったあとに `--phase config` を流して、`backend.env` を書き直し、バックエンドを起こし直す
- `docs/settings-reference.toml` を作り直し、`scripts/check-settings-registry.sh` の (a)(b)(e)(f) は OK。(c) の 14 件は前から

### 「使える機能」を AI-Router の答えに (`services::ai_router`・`services::liveness`)

死活の巡回が、ほかの対象と並行に `GET /v1/capabilities` を読む (2 秒で切る)。答えは `RouterState` (`Liveness::router()`) が持つ。

- **出すか** (トークンがその系統の行を使ってよいか): `Settings::in_effect(&Offered)` と `rag_stages(settings, &offered)`。`Offered` は `rag-core` の型 (トークンが使える系統の集合)。バックエンドは `SettingsStore::in_effect()`/`offered()` で読む (巡回が `set_offered` で置く)。インデックスのワーカー (別のプロセス) は、バックエンドから読んだ設定のアドレスとトークンで、自分で AI-Router に尋ねる (`ai_router::offered_by`、`RemoteFlags.offered`)。写真の `PhotoIndexSwitches::from_settings` は効いている設定を受けるだけにし、読む所 (`photo_event_worker`・`photo_index_worker`・`photo_reconcile`・設定の保存・`benchmarks`・写真の検索) が `in_effect` を通す
- **今使えるか** (`Liveness::answers`): ツールの出し分け (`Offer::serves`・`HostSwitch`)・読み上げ・マイク・音源の分離・生成・チャットのモデルの一覧は、みなこの 1 つを通る。AI-Router が届き、そのエンジンを使えると答え (系統と、そのエンジンの行が落ちていない。LLM の行は系統だけを見る)、行自身のサーバーも落ちていないときだけ真。AI-Router に届かない間はどれも出ない。**LLM を系統だけで見る理由**: dev で、AI-Router の表に無い外部 API (Anthropic) の 2 行がチャットのモデルの一覧から消えた (3 行 → 1 行)。チャットが AI-Router のモデルで動くのは C3 からで、それまでの一覧は RAG-System の表のものだから、系統が使えるあいだは消さない
- 前の答えは、届かない間 (一時の失敗) は残す。**出す**は前のままなので、インデックスの仕事は待ち行列で待つ。トークンを AI-Router が知らない (401)・別のアドレスになった・設定を消したときは、残さず、何も出さない
- 答えが前に無かった系統を足したときは、RAG のインデックスの落ちた分 (`unserved`) と写真の拾い直しを求める (`take_router`)
- AI-Router は `/system/services` の 1 行 (`ai-router`、`detail` に使える系統の一覧) と、`GET /config/ai-backends` の `router` に出る

設定の画面は、AI の節の先頭に「AI-Router」を足した (`AiRouterPart`)。URL とトークンの欄と、答えを系統ごとに (使えます・落ちています・確認中・使えません)。型は `aiApi.generated.ts` の `AiRouterStatus`・`AiRouterServiceStatus`、`settings.generated.ts` の `ai_router_*`。ダッシュボードの「サービス」には、AI-Router の 1 行が出る (訳 `dashboard.services.ai-router`)。

### `rag-core`: 隠す場所を引数で (`converter_sandbox::hide_data_dir_from_converters`)

`Hidden` が隠す場所 (データのディレクトリ) は `RAG_DATA_DIR` からしか取れず、AI-Router はユニットの環境に `data_dir` と同じ値を書いて、食い違うと警告していた (R7 の担当の指摘)。呼び手が場所を渡す関数 `hide_data_dir_from_converters(&Path)` を足し、AI-Router は TOML の `data_dir` を渡す形にして、警告を消した。バックエンド (`hide_from_converters`) は今までどおり環境を読む。ユニットの `RAG_DATA_DIR` は、`rag-core` の作業用ファイルの場所 (`scratch::work_dir`) のために残す (`92-ai-router.sh` のコメントに書いた)。

## 確かめたこと

- `cargo test -p rag-core --lib` 524 件中 523 件 (落ちるのは前からの `converter_sandbox::a_directory_holding_the_converters_own_program…` 1 件: このホストでは mount namespace が作れない)。新規: `Offered`・`ServiceKind`・`in_effect`・設定の行 (URL の検査・秘密)・`hide_data_dir_from_converters`
- `cargo test -p fs --lib` 1638 件中 1635 件 (落ちるのは前からの `pdftotext_and_soffice…`・`a_job_reserves_the_disk…`・`a_child_cannot_read_the_workers_environment` の 3 件)。新規: `services::ai_router` の 4 件 (偽の AI-Router を HTTP で立て、答えが変わると使える機能が変わる・届かない間は AI だけが止まる・出すは残る・401 で何も出さない・設定を消すと聞かない・返事をしない AI-Router が巡回を止めない)。`api::config` の 1 件は「行が増えたら」から「トークンが使え、スイッチが入ったら」に書き直した
- `cargo test -p ai-router -p ai-harness -p ai-router-client`: ai-router 287 件 (新規 8: 本物のルーターにクライアントを向ける試験)・ai-harness 42 件・ai-router-client 7 件 (読みの試験 5・番人 2) が全部通る
- `cargo clippy --workspace --all-targets -- -D warnings`: 前からの `fs` の試験の `subtitle_translate.rs` (`await_holding_lock`) 1 件だけ。それを許して `fs --lib --tests`、ほかのクレートは `--all-targets` で 0 件
- 画面: `tsc -p tsconfig.app.json`・`eslint` (`AiBackends/`) が通る。`vitest` の `src/__tests__/style`・`src/components/Config`・`src/locales` は、前からの `styleConventions` の `PersonDetailView` 以外が通る (新規: `AiRouterPart` の 3 件)
- `bash -n` (`async-setup.sh`・`setup/*/*.sh`)・`scripts/check-settings-registry.sh`・`scripts/check-doc-links.py` (この段の分は 0 件)

## dev での確かめ

`git archive HEAD` (`8be8ef84`) を dev の `clean-src` でビルドし (`fs`・`rag_index_worker`・`ai_router`・`ai_router_image`、release、`--locked`)、`./async-setup.sh apply-config --dev` で当てた。変わったのは `backend.env` の `AI_ROUTER_TOKEN` だけで (R7 が置いた `rag-system` のトークンの中身が入った)、`rag-backend` が起きた。そのあと `rag-index-worker`・`rag-ai-router` を入れ直した。`GET /api/fs/system/version` は `8be8ef84`・`dirty: false`。

本物の `rag-ai-router` (同じ機械、127.0.0.1:8700) と RAG-System をつないで、次を確かめた (`/system/services`・`/config/ai-backends`・`/ai/status`・`/metadata/1/children` を読む):

| 状態 | AI-Router の行 | 使える系統 | チャットのモデル | ツール | 声の入力・読み上げ | ファイル・Qdrant・Collabora |
| --- | --- | --- | --- | --- | --- | --- |
| 最初 | up | 9 (llm・embedding・whisper・ocr・faces・clip・tts・separation・upscale。image-gen・music は行なし) | 3 | 28 | できる | 全部通る |
| `rag-system` のトークンの方針を `services: ["ocr"]` に狭める (管理 API の `PUT /admin/tokens/{id}/policy`) | up | ocr だけ | 0 | 26 | できない | 全部通る |
| 方針を戻す | up | 9 | 3 | 28 | できる | 全部通る |
| `rag-ai-router` を止める | down (`AI-Router did not answer: … Connection refused`、アドレスは文に入らない) | 前の答えのまま | 0 | 26 | できない | 全部通る |
| 起こし直す | up | 9 | 3 | 28 | できる | 全部通る |

- 方針の変更は 15 秒の巡回で RAG-System に届き (AI-Router の URL・トークンは変えていない)、AI の機能だけが出し入れされる。止めている間も、ファイルの一覧・Qdrant・Collabora は答える
- 最初に確かめたとき (`f535ef0b`)、チャットのモデルが 3 から 1 に減った。AI-Router の表に無い外部 API (Anthropic) の 2 行が一覧から消えていた。LLM の行を系統だけで見る形に直し (`8be8ef84`)、3 に戻った
- 管理トークン (`c1-admin`) は確かめのために作り、使い終わって取り消した。`rag-system` の方針は元に戻した
- 画面 (Vite) は、`AiRouterPart.tsx` とその CSS が dev の Vite から 200 で出ることだけを見た。**設定の画面を実際のブラウザで開いての確かめは未**

## 決めたこと・判断

- **AI-Router を設定しなければ、AI の機能は出ない** (後方互換なし)。AI サービスを呼ぶ所が C2〜C4 まで表の行を直に呼ぶ間も、出す・出さないは AI-Router の答えで決まる。そのため、AI-Router の表と RAG-System の表が違うと「出ているのに呼べない」ことがありえる (セットアップは同じ既定の表を両方に入れる)。C5 で表を消すと解ける
- **高解像度化は AI-Router の答えで切らない**: この機械のプログラムで動く (`image_upscale::installed()`) ので、ジョブを AI-Router に載せる C4 まで残す
- **答えを持つ場所**: 出す・出さないの 1 つの出どころは `Liveness::router()`。`SettingsStore` が持つ `offered` はその写し (ワーカーが読むのは設定なので、設定の隣に置いた)。巡回だけが書く
- 巡回の起動直後 (最初の答えまで 2 秒ほど) は「何も出さない」。その間に計画したインデックスの段は `unserved` に記録され、答えが来たときに拾い直す

## 残したこと・範囲外

- 呼ぶ所の載せ替えは C2 (インデックス・埋め込み・検索の問い合わせ)・C3 (チャット)・C4 (ファイルのジョブ)
- **F6h との重なり**: F6h が `router/src/files.rs` (`FileObject`)・`session_tokens.rs` (`Request`・`Response`・`Narrowing`) に、同じ JSON の型を ts-rs 付きで書いている。クライアントの `StoredFile`・`SessionToken`・`SessionTokenRequest` と形が同じで、片方に寄せられる (F6h が済んだあとに、クライアントの型をルーターの型の再エクスポートにするか、逆にするか)。この段では触っていない
- ターンの出来事・本文の型 (`TurnEvent.data`・`start_turn` の本文) は `Value`/`Serialize` のまま。C3 が `ai-harness` の型 (F6h の `wire`) に読む
- **未**: 設定の画面を実際のブラウザで開いての確かめ。`RAG_NODE_ROLE=ai` の実インストール (R7 のまま)。最初の入れ方でのトークンの書き込み (`make_first_ai_router_tokens` の `--phase config`) は、新しいコンテナでは流していない (dev では `apply-config` で当て、トークンが `backend.env` に入ることを確かめた)

## コミット

- `f535ef0b` 本体 (クライアント・設定・使える機能・画面・文書・セットアップ)
- `8be8ef84` LLM の行を系統だけで見る (dev での確かめで見つけた)
- この文書と進捗表の ✅ のコミット

# AI-Router: ターン API (段 R6、2026-11-01)

**R6 はこれで済んだ。** 1 回目 (骨組み・呼び手のツール・確認待ち・つなぎ直し・方針・短いトークン・メディアのツールの一部)、2 回目 (取りに行かない・検索と MCP の引数化・画像の写し・フレーム・変換・生成・MCP の試験)、3 回目 (残りの環境変数の引数化と番人・yt-dlp) の記録で、下の「3 回目で足したもの」を最後に読む。

方針は [ai-router-2026-11-01.md](../plan/open/ai-router-2026-11-01.md) の R6 (設計は §7)。
前の段は [ai-router-services-api-2026-11-01.md](ai-router-services-api-2026-11-01.md) (R5)・[ai-harness-crate-2026-11-01.md](ai-harness-crate-2026-11-01.md) (B5)。
API の使い方は [docs/ai-router.md](../../ai-router.md) の「ターン API」。

(R6 は ✅。実機 (実際の LLM と呼び手・whisper・画像のエンジン・root での yt-dlp と MCP の起動) は R7 で dev に入れてから。)

## 何を変えたか

`apps/backend-rs/router/src/turns/` に、`ai-harness` のループを動かすターン API を置いた。ルーターは `fs` に頼らず、ハーネスの口 (`ports`・`OwnHosts` ほか) を自分の表で答える。

| 何 | どこ |
| --- | --- |
| 道 5 つ (`POST /v1/turns`・`GET …/stream?after=`・`POST …/stop`・`…/host-results`・`…/decisions`) | `turns/api.rs`・`api.rs` |
| 要求の読み (知らない欄は断る)・`messages` から読む欄だけ残す | `turns/request.rs` |
| 動いているターン: 出来事の記録 (番号つき)・読み手が戻る道・止める印・答えを待つ呼び出し | `turns/live.rs` |
| 呼び手のツール `RemoteHost`: `host_tool_call` を流れに出し、`host-results` の POST を待つ | `turns/remote.rs` |
| ターンの始まりの検査と、ループを回すタスク。出来事は 1 本の列を通って記録に入るので、呼び手のツールの呼び出しもループの出来事と順番が崩れない | `turns/run.rs` |
| ハーネスの出来事をプランの名前に (`draft_token`→`content`、`tool_result`→`tool_end` ほか。カードは `approval_required`・`ask_user`) | `turns/events.rs` |
| ハーネスが頼む口: 設定 (ターンごとに作る)・確認待ちのカード (`router.db` の `cards`)・ターンのファイル (仮置き)・死活 | `turns/ports.rs` |
| トークンの方針と要求の `builtin` を、ハーネスの `ToolPolicy` に | `turns/settings.rs` |
| 結果の返っていない呼び出しを `transcript_append` から外す | `turns/transcript.rs` |
| ハーネスが「アプリ」に頼むもの (保存先のフォルダ・画像の写し) のルーター側の答え | `turns/own.rs` |
| 保持者の番号 (ハーネスは `u32` で利用者を数える) | `turns/users.rs` |
| ルーター自身のメディアのツール 5 つ (`media_transcript`・`image_upscale`・`separate_audio`・`cover_music`・`generate_music`)。ルーターの HTTP API と同じ道で動く: 文字起こしは `POST /v1/audio/transcriptions` の部品 (`Call`・`engage`・覚え書き)、ジョブは `job_api::create` を直に呼んで待つ。ターンの方針・サービス・容量で出し分ける | `turns/media.rs`・`turns/own.rs` |
| 設定 `[turns]`・表 `cards`・`secrets`・`TokenRecord::end_user` | `config.rs`・`schema.sql`・`tokens.rs` |
| 短いトークン `POST /v1/session-tokens`: 署名した主張 (元のトークン・利用者・期限・狭め方)。使うたびに署名・期限・元のトークンを確かめ、そのときの方針を狭め直す。ファイルとカードの持ち主は `token/end_user` | `session_tokens.rs`・`db.rs` (`session_key`)・`files.rs` (`owner_of`)・`api.rs` |
| `FileStore`: id を指定して作ったファイルを置く `adopt_output_as`・同期で 1 行読む `get_now`・`room_left` を本番で使えるように | `files.rs` |
| ハーネス: 前のやり取りを丸ごと (呼び出し・結果・思考の署名) 受ける `run_turn_over` と、窓に合わせて削る `fit_messages`。`run_turn` は今までどおり | `harness/src/turn_loop.rs` |

## 続きで足したもの (2 回目)

| 何 | どこ |
| --- | --- |
| **足りない Ollama モデルを取りに行かない**: `ChatContext::llm_models` を `ChatCatalog` (取りに行く `Pulling` / 断る `Refusing`) にした。ハーネスはこの型を通して呼ぶ (`chat`・`facts`・`window`・`image_capability`・`describe_image`)。RAG-System は `Pulling` に今までの共有の台帳を渡す (取りに行く挙動はそのまま)。ルーターは `Refusing`: モデルが無ければ、取りに行かずに理由つきで失敗する | `harness/src/catalog.rs`・`loop_context.rs`・`llm_calls.rs`・`agent_step.rs`・fs の `context.rs`・`runtime.rs`・`status_payload.rs` (3 行) |
| **環境変数を引数に (Web 検索と外部 MCP)**: ハーネスに `SearchConfig` (有効・URL・名乗り・待ち) と `McpSettings` (有効・サーバー定義・root・使われないつなぎを閉じるまで) を足した。`ChatState::search`・`McpHost::settings` が持つ。どちらも既定は環境変数から読む (RAG-System は今までどおり、同じ口に環境から渡す)。ルーターは TOML の `[harness]` から渡す。`web_search` を出すかは `Reachability::web_search_enabled` (既定は環境) で、ルーターは設定ファイルの答えを返す。MCP の root は、つなぎを作る所まで引数で運ぶ | `harness/src/searxng.rs`・`mcp.rs`・`tool_spec.rs`・`loop_context.rs`、ルーターの `config.rs` (`HarnessConfig`)・`turns/mod.rs`・`turns/run.rs` |
| 画像をモデルに見せる: 変換用の子 `ai_router_image` に `copy` (向きを直し、長辺を縮め、JPEG にし直す) を足し、`RouterPictures` が `ImageCopies` を答える (`NoPictures` は無くなった)。ツール `view_image` が `chat:<id>` の画像を写しにして、モデルに渡す。Web 検索のサムネイルと MCP の画像も同じ写しを通る | `bin/ai_router_image.rs`・`upscale.rs` (`copy`)・`turns/own.rs`・`turns/media.rs` |
| メディアのツール 4 つ: `video_frames` (指定した時刻のフレームを JPEG にして、ファイルにして、モデルにも見せる)・`ffmpeg_convert` (形式の変換)・`generate_image` (`POST /v1/images/generations` を `response_format: url` で呼ぶ)・`view_image`。ffmpeg は `rag-core` の組み立て (`ffmpeg::ffmpeg`・`ffmpeg_input`・`ffmpeg_output`) と変換用の起動 (`run_media`) で動く | `turns/media.rs` |
| 外部 MCP の試験: ルーターの TOML に書いたサーバー (python の stdio のサーバー) を、ルーターが起こし、そのサーバーを `mcp_servers` に挙げたトークンにだけツールが出て、モデルの呼び出しが通る。挙げないトークンと、提供元を切ったトークンには出ない | `turns/tests.rs` |
| 管理の試験のまれな落ち: 同じミリ秒に作ったトークンの並びが乱数の id で決まっていた。作る時刻が前のトークンを越えるようにした (`tokens::create`) | `tokens.rs` |

### 決めたことの理由 (2 回目)

- **取りに行かない: 型を一般化した。** `rag-core` の `Pulls` を変えずに (変えられない)、ハーネスの側で 2 通りを持つ列挙にした。RAG-System の台帳 (`AppContext::llm_models`) は変えず、`ChatCatalog::Pulling` が同じ `Arc` を包むので、進み具合の表示 (`active_pull`) も、ベンチマークや字幕翻訳が共有する台帳も、今までどおり。fs は `state.llm_models` を直に使っていた 3 か所だけ `state.app.llm_models` にした。
- **環境変数 (2 回目の判断。3 回目で締めた)**: 検索と MCP だけを引数にし、残りは環境のままにしていた。3 回目で、ハーネスが読む変数を全部 `Deployment` に移した。
- **メディアのツールにカードを出さない・`chat:<id>` と id の対応**: 利用者の決めのとおり、`docs/ai-router.md` に書いた。
- **`video_frames` と `ffmpeg_convert` は、入力が保存済みのファイルのとき**: `input.files` で渡したファイルか、トークンの仮置きのファイル。同じターンの中で `run_code` などが作ったばかりのファイルは、まだ仮置きに入っていないので、ターンが終わってから (次のターンで) 使える。
- **`view_image` の写しは JPEG (品質 85)・透明は黒に落とす。** モデルに見せるためだけの写しで、元は変えない。

## 続きの確かめたこと

- `cargo test -p ai-router`: 通過 (新規: 取りに行かない 1・外部 MCP 1・`[harness]` の読み 1・画像の写し 2 (子 1・ターン 1)・`generate_image` 1・変換とフレーム 1)。
- `cargo test -p ai-harness`: 42 件通過。
- `cargo test -p fs --lib`: 1629 件通過。落ちたのは、前から落ちる 3 件 (`pdftotext_and_soffice…`・`a_job_reserves_the_disk…`・`a_child_cannot_read_the_workers_environment`) と、全件のときだけ落ちた 2 件 (`delete_name_tests`・`public_upload_revalidation_tests` の各 1 件。単独では 3 回とも通る。流すたびに落ちる試験が入れ替わるので、負荷の揺れ)。fs の変更は `ChatCatalog` への載せ替え (4 か所)・`McpHost::config_signature` が値を取る形になった試験の呼び出し (`loop_tests/mcp.rs`)。
- 本物の ffmpeg (このホスト) で、WAV の FLAC への変換と、動画 (ffmpeg の `testsrc` で作った 2 秒) の 2 つのフレームの切り出し。

## 3 回目で足したもの

| 何 | どこ |
| --- | --- |
| **ハーネスが環境変数を読む所を 0 に**: ハーネスが頼む口 `Deployment` (検索・MCP のサーバー・root・つなぎの長さ・要求の長さ・一覧の覚え・ターンと子の段の上限・`run_code` の入れ物と同時数と保存・画像を直に見せるか・記録・カードを待つ長さ・MCP の子から外す環境の名前) を、`ChatState` (と `Reachability::deployment`) が持つ。`McpHost`・`TraceLog` も持つ。値の固定版 `FixedDeployment` は試験とルーターが使う。試験が環境を書き換えていた 2 つ (記録の切り替えと回す) は、`FixedDeployment` で書き直した | `harness/src/deployment.rs`・`loop_context.rs`・`mcp.rs`・`trace.rs`・`searxng.rs`・`code_sandbox.rs`・`run_code.rs`・`subagent.rs`・`turn_loop.rs`・`pending.rs`・`schema.rs`・`tool_spec.rs` |
| **番人**: ハーネスの本番のソースが `env::var`・`env::vars`・`var_os`・`rag_core::env`・`environment_names()` を使わない (`deployment.rs` の問いの宣言と、MCP の子の起動が `Deployment` に聞くところだけが除外) | `harness/src/guards.rs` |
| **fs は環境から読んで同じ口に渡す**: 読み方を、1 つのファイル `EnvDeployment` にまとめた (読む変数と既定の値は、ハーネスに書いてあったそのまま。答えは聞かれたときに読むので、動いている間の変更も今までどおり見える)。`ServerState` の既定がこれで作る。`Reachability` の fs の実装がこれを返す | `src/ai_chat/deployment_env.rs`・`context.rs`・`server_ports.rs`・`status_payload.rs`・`lib.rs` (`FILES` の一覧)・`api/config.rs`・試験の呼び出し |
| **ルーターは `[harness]` から**: `mcp_timeout_seconds`・`mcp_cache_seconds`・`agent_max_steps`・`subagent_max_steps`・`direct_image_input`・`direct_image_max_bytes`・`[harness.sandbox]`・`[harness.trace]` を足し、`HarnessConfig::deployment` が `FixedDeployment` にする。カードを待つ長さは `[turns] card_ttl_seconds`。成果物をフォルダに保存する道は、ルーターには無い (`save_enabled` は常に false) | `router/src/config.rs`・`turns/mod.rs`・`turns/run.rs`・`turns/ports.rs` |
| **yt-dlp の 3 つ** (`yt_dlp_info`・`yt_dlp_search`・`yt_dlp_download`): ルーターの変換用の子として、ネットワークを保つ唯一の子 (`Converter::with_network`)・公開アドレスの 80/443 だけを通す中継 (`EgressProxy`)・URL の検査 (`parse_http_url`・`refuse_non_public_url`)・ダウンロードは yt-dlp 自身が HTTP(S) と native HLS で取る形式だけ・大きさは `[files] max_file_mb` まで・作ったファイルはトークンの仮置きへ。`[turns] yt_dlp = true` にしたときだけ出る。`yt_dlp_program` でプログラムを指せる | `turns/ytdlp.rs`・`turns/media.rs`・`config.rs` |
| 番人: ネットワークを保つ子を起こすのは `turns/ytdlp.rs` だけで、そこは公開アドレスの中継を通る (`rag-core` の `only_yt_dlp_keeps_the_network` が見ない `router/` の分) | `router/src/guards.rs` |

### 3 回目の判断

- **`Deployment` は、`ChatState` と `Reachability` の両方から引ける。** ツールの定義と入り切り (`run_code` の保存の注意・`web_search` の switch) は `Offer` (設定・死活・委任先) しか持たず、fs の `Offer::new(...)` の呼び出しが 20 か所近くあるため、`Offer` に欄を足さず、死活の口 (`Reachability`) から引けるようにした。fs の実装は 1 つだけ。
- **`mcp_timeout`・`mcp_cache_ttl` などの「聞かれたときに読む」は、そのまま。** 環境の値を起動のときに 1 回だけ読む形に替えると、今まで動いている間に変わった値が効いた挙動 (MCP の設定ファイル・root・サーバーの定義) が変わるので、口は聞かれたときに答える形にした。
- **yt-dlp はカードを出さない。** メディアのツールと同じ判断 (方針の提供元 `builtin:web`・設定の switch・同時実行数・公開アドレスだけの中継で縛る)。RAG-System のカードは、ファイルの保存先の選択と一緒にあるもので、ルーターには保存先が無い。
- **`yt_dlp_download` の名前は yt-dlp が出力する名前を信じない。** 標準出力の最後の行を、`/` や `.` で始まらない 1 つの名前として検査し、拡張子で種類を決め、変換用の作業場所から `copy_out` で取り出す (開いたときに `O_NOFOLLOW`・変換用の利用者の持ち物であること)。
- **試験は、yt-dlp の代わりの短いスクリプト。** 本物の yt-dlp はネットワークに出るので、試験には使わない。`root` で動く本番の `setpriv` の経路・中継を通る実際の取得は、R7 で dev に入れてから確かめる。

### 3 回目の確かめたこと

- `cargo test -p ai-harness`: 41 件通過 (記録の試験 2 件を 1 件にまとめた。環境を書き換える試験が無くなった)。
- `cargo test -p ai-router`: 270 件通過 (新規: yt-dlp 1・番人 1・`[harness]` の読みの拡張)。負荷が高いと `job_api` の時間の試験が揺れることがある (単独で通る)。
- `cargo test -p fs --lib`: 前から落ちる 3 件 (`pdftotext…`・`a_job_reserves…`・`a_child_cannot_read…`) と、負荷でだけ落ちる 1 件を除き通過。途中で落ちた自分の 2 件 (`chat_files_of_the_server`・`mutable_statics`) は、一覧に足すのと `static` を `const` にするので直した。
- `cargo test -p rag-core --lib`: 前から落ちる `converter_sandbox` の 1 件を除き通過 (519 件)。
- `cargo clippy --workspace --all-targets -- -D warnings`: 前からの `subtitle_translate.rs` の 1 件だけ。

## 判断

- **会話はルーターが持たない。** 呼び手が `transcript_append` を保存し、`messages` で送り返す。RAG-System の `TurnDriver` が `transcript_append` を行に書かなかった理由 (置き場所が無い) は、呼び手が持てば無くなる。
- **`transcript_append` から、結果の無い呼び出しを外す。** 止められたターンと、カードで止まったターンは、段の途中で終わる。結果のない呼び出しが残ると、モデルの server が履歴を断る。外した呼び出しの思考の署名 (`wire_blocks`) も一緒に外す。カードの呼び出しは、答え (`decisions`) の続きが `splice_into` で戻す。
- **`decisions` は新しいターンの流れを返す。** 承認ならカードを実行し (呼び手のツールは、この流れで `execute` を頼む。呼び手は答えを返す流れを新しく持つ)、`operation_followup` が結果をモデルに伝え、続きが答える。拒否・質問の答えも同じ道。
- **カードの持ち主は `token + end_user`。** `end_user` を名乗る呼び手は、同じ名前で答える。短いトークンは、`end_user` がトークンに入る。ターンを読む・止める・答える権利は、トークンだけで決める (`end_user` を名乗り直しても、ほかのトークンのターンは見えない)。
- **ターンごとにハーネスの状態 (`ChatState`) を作る。** MCP の接続だけを全体で共有する。呼び手のツールの記録 (`HostRegistry`) と、実行したカードの記録 (`OperationRuns`) をターンごとに作ると、終わったターンの分が残らない (登録を消す口がハーネスに無い)。
- **使える行はターンの設定の表にだけ入れる。** トークンの `models`・`services`・`external_providers` で絞った表と束を、ハーネスの設定に渡す。サブエージェント (`task`)・画像の説明が、トークンの使えない行を選ばない。
- **ツールの方針の写し方。** ハーネスの方針は「名前のない提供元は on」、トークンの方針は「off」。機械にある提供元 (組み込み 7 つと、MCP の設定にあるサーバー) を全部書いて渡す。MCP のサーバーは `mcp_servers` に挙げたものだけが on。要求の `builtin` は、トークンが許すものの中でだけ狭める (ツール名だけを書くと、提供元がトークンのものなら on)。
- **ファイルは `chat:<id>` で名指す。** 方針は `file:<id>` と書いたが、ハーネスの参照の頭 (`chat:`) は定数で、`run_code` の `input_files` もこれを読む。API の欄 (`input.files`・`files` の出来事) はファイルの id そのままで、モデルに伝わる名前だけ `chat:<id>`。ハーネスの `find` は `file:<id>` も受ける。
- **ツールが作ったファイルは、ターンの終わりに仮置きへ。** ハーネスが名前をつけてから書く (読んだ名前のまま保存する) ので、`adopt_output_as` で同じ id で置く。容量に入らないものは `files` の `not_kept` で知らせる。ターンの中では、まだ仮置きに入る前の一時のファイルが `chat:<id>` で読める。
- **ターンは Ollama の足りないモデルを取りに行く。** `ChatContext` の型 (`ModelCatalog<Pulls>`) が固定で、互換 API (`NoPull`) のようには断れない。(決めてほしいこと。下)
- **ハーネスの環境変数は、ルーターのプロセスの環境から読まれる。** MCP の設定 (`AI_MCP_CONFIG_PATH`・`AI_MCP_CONFIG_JSON`)・`SEARXNG_URL`・`AI_WEB_SEARCH_ENABLED` などは、ハーネスが `rag_core::env` で読む。ルーターの TOML は環境変数を読まない約束だが、ハーネスの側は変えていない。R7 がユニットに書く。(決めてほしいこと。下)

- **メディアのツールは、R5 の道を「内側から」呼ぶ。** 方針の検査・クラス・同時実行数・容量・入力の検査・GPU の順番を、ツールの側で写さないため。ジョブは `job_api::create` (ハンドラ) を、ターンのトークンで直に呼び、`jobs` の行を見て待つ。待ちの途中で捨てられた (ターンが止まった) ジョブは、`JobGuard` が取り消す。代わりに、ツール 1 回がトークンの同時実行数を 1 つ余計に数える (ターン自身の分と別に)。
- **ツールが作ったファイルは、ジョブの出力 (すでに仮置きにある) と、`run_code` などがターンの途中に置く一時のファイルの 2 通り。** 前者は `files` の出来事に、後者はターンの終わりに仮置きへ移してから、同じ出来事に入れる。
- **仮置きのファイルは、音・動画・画像だけ (R5)。** 利用者のテキストは `input.text` で渡す。文章のファイルを読む道具は作っていない。
- **メディアのツールは、確認のカードを出さない。** RAG-System のメディアのツールは、重いジョブなのでカードで確認するが、ルーターの利用者はトークンの方針と同時実行数で縛られた呼び手で、画面の確認は呼び手が決める (カードが要る呼び手は、呼び手のツールとして包む)。
- **終わったターンの出来事は、10 分と 1,000 件まで残す。** 読み手が戻る道のため。ターンの記録は 1 つ 5 万件で打ち切り (文字を流すだけの出来事を落とす。終わりの `turn_end` は答えを丸ごと持つ)。
- **短いトークンは署名だけで、保存しない。** 方針の §5 のとおり。鍵は `router.db` の `secrets` に、最初に要るとき作る。短いトークンは、使うたびに元のトークンを引き、そのときの方針を狭め直すので、元の方針が後で狭まれば短いトークンも狭まり、元を取り消せば使えなくなる。作れるのは、短くない (管理者の) トークンだけで、方針の欄は足していない (管理画面の型を動かさないため)。
- **狭め方は「元の中の一部」だけ。** 元より広い名前・クラス・容量は 400 `narrowing_widens`。`tools` は提供元 (`builtin:…`) だけ、ツール名は書けない (要求の `builtin` は書ける)。`cors_origins` と `admin` は短いトークンに引き継がない。
- **`/` を含む利用者名は断る。** 持ち主の文字列 `token/end_user` を、別の組から作れないようにするため。

## 確かめたこと

- `cargo test -p ai-router`: 261 件 (新規 35 件)。前からあった `admin::tests::a_token_is_made_listed_changed_and_revoked` が、同じミリ秒に作ったトークンの並びで、まれに落ちる (3 回に 1 回。単独で通る。この段の外)。
  - 短いトークン 5: 狭めた通りにしか使えず元より広い要求は断る (6 欄)・使うたびに確かめる (署名の改ざん・ほかのルーターの鍵・期限・短いトークンからは作れない・元のトークンの取り消し)・要求の誤り・利用者ごとのファイル・短いトークンの利用者がターンとカードの持ち主 (ほかの利用者は読めず答えられない)。
  - メディア 3 (本物のルーターの上で、偽の whisper と分離エンジン): モデルが利用者の渡した録音の文字起こしを頼み、時刻つきの本文を読む・分離のジョブが作ったファイルがトークンのファイルで、モデルに `chat:<id>`、呼び手に `files` で伝わる・提供元・トークンのサービス・要求の `builtin` で出るツールが変わる。
  - 出来事の記録 2 (後から来た読み手に記録と続きが順に届く・`after` で飛ばす・答えは 1 回だけ届く)、保持者の番号 1、トークンの方針の写し 4 (名前のない提供元は off・要求は狭めるだけ・知らない名前・表の絞り込み)、出来事の名前 3、外す呼び出し 2。
  - ターン 12 (偽のモデルと、HTTP で答える偽の呼び手): 答えて `transcript_append` を返し、それを `messages` に足すと次のターンのモデルが前を読む・seq に欠けがない / 呼び手のツールが流れに出て、`tool_start` → `host_tool_call` → `tool_end` の順で、答えをモデルが読む / 確認の要るツール: `preview` → カード → `waiting_approval` (外した呼び出しが残らない) → 承認 → `execute` が `operation_ref` 付きで出る → 続きのターンが結果を踏まえて答える・カードは 1 回で取られる / 拒否は何も実行しない / カードは持ち主 (`end_user`・トークン・ターン) のもので、期限が切れたら無い / 止める (流れが終わり `stopped`・ほかのトークンは止められない) / 読み手が戻って `after` の次から続きを受け取り、待っていた呼び出しに答えて最後まで行く・最初から全部も読める・ほかのトークンは読めない / 答えのない呼び出しは時間切れでモデルに返って続く / 待っていない答えとほかのトークンへの答えは断る / 要求の誤りをコードで断る (14 通り) / モデルに出すツールが方針と `builtin` で変わる / 組み込みの `todo_write` が動く。
- `cargo test -p ai-harness`: 42 件 (新規 1: 呼び出しの途中で切らず、質問から始める `fit_messages`)。
- `cargo clippy --workspace --all-targets -- -D warnings`: 前から落ちる `subtitle_translate.rs` の 1 件だけ。

## 残したこと

- 実機 (実際の LLM と実際の呼び手・whisper・画像のエンジン・本番の `root` での yt-dlp と stdio の MCP の起動): R7 で dev に入れてから。

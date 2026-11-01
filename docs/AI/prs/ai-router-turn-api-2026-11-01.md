# AI-Router: ターン API (段 R6、2026-11-01、途中)

方針は [ai-router-2026-11-01.md](../plan/open/ai-router-2026-11-01.md) の R6 (設計は §7)。
前の段は [ai-router-services-api-2026-11-01.md](ai-router-services-api-2026-11-01.md) (R5)・[ai-harness-crate-2026-11-01.md](ai-harness-crate-2026-11-01.md) (B5)。
API の使い方は [docs/ai-router.md](../../ai-router.md) の「ターン API」。

**R6 はまだ ✅ ではない。** 段 (1) 骨組み・出来事・停止・つなぎ直し、(2) 呼び手のツールと確認待ち・期限・方針、(3) ハーネスの組み込みツール (ハーネスの 8 個と外部 MCP)、(4) メディアのツールの一部 (文字起こし・高解像度化・分離・曲の生成とカバー)、(5) 短いトークンが済み、(4) の残り (フレーム・ffmpeg の変換・画像の生成・yt-dlp・画像をモデルに見せる写し) と MCP の実際の確かめが残っている (下の「残したこと」)。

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

- (3) の残り: 外部 MCP は、ハーネスの経路 (`McpHost`) に乗せたが、試験の MCP サーバーを動かして方針で断るところまでは確かめていない。`web_search`・`http_request`・`run_code`・`task` の動きもハーネス自身の試験が通している。ルーターの上での確かめは、ターンの `todo_write` までにとどまる。
- (4) のうち、`video_frames` (動画のフレーム)・`ffmpeg_convert`・`generate_image`・yt-dlp 3 つ: 未。変換は `rag-core` の `ffmpeg.rs` の組み立てとサンドボックスを使う作りで、`media.rs` に足す。画像の生成は `POST /v1/images/generations` の部品を使う。
- (3) の MCP: 外部 MCP を動かした確かめは未。方針 (`mcp_servers`・提供元) の写しは `settings.rs` の試験が通している。MCP のサーバーを標準ライブラリだけで起こす試験は、`fs` の `loop_tests/mcp.rs` にあり、ルーターには写していない。
- 画像をモデルに見せる写し (`ImageCopies`): 未 (`NoPictures` が断る)。変換用の子 `ai_router_image` に写しを作る命令を足す。
- 実機 (実際の LLM と実際の呼び手): 未。R7 まで dev には入れない。

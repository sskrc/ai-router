# チャットを AI-Router のターンに載せ替える (段 C3、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/done/ai-router-2026-11-01.md) の C3 (設計は §7)。前の段は [ai-router-client-and-capabilities-2026-11-01.md](ai-router-client-and-capabilities-2026-11-01.md) (C1)・[ai-router-turn-api-2026-11-01.md](ai-router-turn-api-2026-11-01.md) (R6)・[turn-loop-and-driver-2026-11-01.md](turn-loop-and-driver-2026-11-01.md) (B4)・[ai-types-turn-events-2026-11-01.md](ai-types-turn-events-2026-11-01.md) (F6h)。使い方は [docs/AI_Chat.md](../../AI_Chat.md) の「AI-Router で動くターン」。

**状態: 実装は済み、実機の確かめの一部が未。** 載せ替え本体 (1 回目)・決めたことに沿った続き (2 回目: 利用者ごとの公平さ・画像の説明・`app_prompt`・メディアの道具の削除・未完了の差し戻し・拒否のあとの文) は入って、試験が通り、dev の実の Ollama で確かめた。未は、AI-Router 自身のツール (メディア・`ask_user`・Web・MCP) の実機と、実画面・e2e。進捗表の C3 は ✅ にしていない。「残したこと」の古い項目は、2 回目で済んだものが多い (下の「続き」を先に読む)。

## 何が変わったか

チャットの 1 ターンは、AI-Router の `POST /v1/turns` で動く。RAG-System (`apps/backend-rs/src/ai_chat/`) は呼び手になった。

| 何 | どこ |
| --- | --- |
| ターンの組み立てと流れの読み (駆動役)。`AI-Router がつながっていない` と、始められなかった理由は、行を書かずに答えとして出す | `router_turn.rs` |
| AI-Router の出来事を画面の出来事へ (`content`→`draft_token`/`token`、`tool_end` と続くカード→`pending_operation` つきの `tool_result`/`tool_error`)。トレースの組み立て | `router_screen.rs` |
| カードの記録 `CardRecord` (どのターンのカードか・ファイルのカードのクリックで何を走らせるか・質問)。クリックの実行 `run_own` と、その結果の保管 (`ran:`) | `router_cards.rs` |
| 添付を AI-Router の仮置きへ (`send_attachments`)、AI-Router が作ったファイルを会話へ (`bring_in`) | `router_files.rs` |
| 会話の行に `transcript` の列。`append_transcript`・`transcript_for_prompt` | `stores/ai_chat_store.rs`・`stores/schema/metadata.sql` |
| モデルの一覧と既定を AI-Router の答えから (`router_model_rows`・`default_router_model`・`router_offers`) | `provider.rs`・`status_payload.rs` |
| `ToolEnd` を Rust の型にして TS を生成 (C の (c)) | `router/src/turns/wire.rs`・`events.rs`・`apps/ai-types/src/turn.generated.ts` |
| 偽の AI-Router (ターン API を HTTP で答える。R6 の「偽の呼び手」の逆向き) と、その上の試験 13 件 | `fake_turns.rs`・`router_tests.rs` |

### 流れ

1. `ai_router_url`・`ai_router_token` から `RouterClient` を作る。**会話ごとに短いトークン** (`end_user` = `<uid>.<会話の id>`) を作って使う。AI-Router の仮置きのファイルとカードは `token + end_user` のものなので、ファイルの id が別の会話の何かを指さない (下の判断 2)。短いトークンを作れなければ、自分のトークンと `end_user` を要求に書く。
2. モデルは、画面の `model_id` (AI-Router の行か束。持っていない id は既定にする)。無ければ、設定の既定 (`ai_assignments.chat` の束かフラグのついた行) を AI-Router が持つときはそれ、無ければ最初の束か行。
3. 添付: 画像と先に上げた録音は AI-Router の仮置きに置き (画像は変換用の子が読み直した JPEG の写し)、`input.files` に id を書く。**AI-Router が付けた id が、そのまま会話のファイルの id になる**ので、`chat:<id>` は `FsHost` (`read_file` ほか) にも AI-Router のメディアのツールにも同じ名前で渡せる。文書とテキストは今までどおり本文を文にし、カメラの 1 枚は今までどおり言葉にする。録音は上げた時点では文字にしない (モデルが `media_transcript` を頼んだときに作る)。画面の「文字起こし中」の表示は、状態が `none` で止まる。
4. 前のやり取り: 各アシスタントの行の `transcript` (`transcript_append` を保存したもの) を順に並べて `messages` に送る。呼び出し・結果・思考の署名がそのまま戻るので、Anthropic の署名は前のメッセージに結び付いたまま。記録の無い行 (流れを失ったターン) は、ユーザーの文 (`model_content` か本文) と答えの文から作る。承認の続きのターンは、同じ行の記録に足す。
5. 要求: `tools` に `FsHost` の定義 17 個、`instructions` にアプリの言葉 (今までの `ServerHosts::prompt`)・ファイルのツールの案内の文 (`FileTool::spec().guide`)・利用者の好み。選んでいるフォルダと最近のファイルの行は、前の履歴を書き換えないよう、ユーザーの文の頭に付ける。`approval_mode` は、設定が許し、画面が `full` を求めたときだけ `full`。`always_allow` は画面が持つ鍵。`builtin` は `ai_tool_policy` の提供元 (空の方針なら付けない)。
6. 流れを読む。出来事は画面の出来事にして `tx` へ。`host_tool_call` は `FsHost` で走らせ (同時に来たものは別のタスク)、`/host-results` に返す。`turn_started` の行が分かってから会話の行を開く (ユーザーのメッセージと空のアシスタントの行、`session` の出来事)。流れが切れたら、最後に読んだ番号の次から `GET /v1/turns/{id}/stream?after=` でつなぎ直す (5 回まで)。
7. `turn_end`: `transcript_append` を行に足し、答え・思考・トレース・根拠・提示したファイル・作業リスト・窓の量を行に書き (`finish_turn`)、`metadata`・`done` を流す。失敗したターンは `done` だけ。AI-Router が作ったファイル (`files`) は会話に取り込む。

### カードと判断

- 変えるツールは `phase: preview` で `FsHost` がカードを作り、AI-Router が `approval_required` を出す。画面には、`card.fields` (`FsHost` が作った、これまでの操作) を、AI-Router のカードの id と鍵 (`host:app:<ツール>`) で見せる (`own_operation`)。AI-Router 自身のカード (Web 検索・MCP・委任) は、AI-Router の汎用のカードを、画面が読む欄 (`preview.summary`・`preview.arguments`・`target`) に直して見せる (`builtin_operation`)。質問は `kind: ask_user` の操作。
- **クリック** (`POST /ai/operations/execute`): ファイルのカードは、ここで実行する (今までどおり。結果はカードに出て、失敗ならカードは戻る)。結果は `ran:<固定した操作の id>` で覚える。AI-Router 自身のカードは、ここでは何も走らせず `deferred` と答える。
- **続き** (`operation_followup`): `approved`・`rejected`・`answered`・`skipped` は、カードを作ったターンの `POST /v1/turns/{id}/decisions` に送る (`messages` には止まったターンまでが入っている)。承認なら AI-Router が `phase: execute` で `operation_ref` を付けて頼み、`ran:` の結果をそのまま返す (ファイルを 2 回変えない)。質問の答えは、`pick` を保存先として確かめてから送る。`error` (クリックの実行が失敗) は決定にせず、失敗の文をつけた普通のターンにする (カードは戻っていて、もう一度押せる)。
- カードの記録は `ai_chat_pending_operations` に残る (`kind: router_card`)。backend を再起動しても押せる。

### 停止・つなぎ直し

- 停止: `/stop` を AI-Router に送り、`turn_end` (`stopped`) までの答えを行に残す。`turn_end` が来なければ、それまでに流れた文を答えにして `stopped`。
- 画面のつなぎ直し: **backend が出来事を覚えていて画面の再接続に応える** (従来の `live_turns`)。画面の `after` の道は変えない。理由: AI-Router のターンの記録は 10 分・1,000 件までで、画面の出来事 (`session`・`metadata`・`done`・合成した `tool_result`) は backend が作ったものだから、AI-Router の流れをそのまま中継しても画面の出来事の列にならない。backend と AI-Router の間が切れたときだけ `stream?after=` を使う。backend を再起動するとターンは失われる (行は起動のときに `stopped` になる、従来と同じ)。

### 設定のうち、渡すものと AI-Router に任せるもの

| RAG-System の設定 | どうなるか |
| --- | --- |
| `ai_tool_policy` | 提供元の on/off を `builtin` に (トークンの方針の内側で狭めるだけ)。ツール単位の off は `builtin` で書けないので、トークンの方針 (`tools`) に書く |
| `ai_chat_full_access_enabled` | 許したうえで、画面が `full` を求めたときだけ `approval_mode: full` |
| `ai_chat_max_turns`・`ai_chat_max_turns_per_user` | RAG-System が、ターンを頼む前に守る (`429 chat_busy`、従来のまま) |
| `ai_chat_max_parallel_reads`・`ai_chat_max_parallel_subagents`・ステップ数・`http_request` の設定・yt-dlp・`run_code` の入れ物・外部 MCP | AI-Router の `[harness]`・`[turns]` (TOML)。RAG-System のこれらの設定は、チャットに効かなくなった。**設定の画面と `/ai/status` の `mcp` の節から消すのは C5 に回す** (この段で画面は消していない) |

C5 の行に書き足す: RAG-System の設定のうち、上の最後の行の項目と、MCP の節 (`status.mcp`・設定の画面)、`ai_chat_ytdlp_enabled`・`ai_chat_http_*`・`code_sandbox_*`。AI-Router の TOML に同じ意味の項目がある (`docs/ai-router.md` の「チャットのハーネスの設定」)。

## 判断

1. **`transcript_append` の置き場: 列 `ai_chat_messages.transcript` (JSON の配列)。** B4 の担当が「会話の行に呼び出し・結果・思考の署名の置き場が無い」と言った件。行ごとに別の表を作ると、読む側 (`transcript_for_prompt`) が行と表を突き合わせるだけになる。アシスタントの行 1 つが、そのターンの足したものを全部持つ。承認の続きは同じ行に足すので、1 行 = 1 回の頼みごと (止まったターン + 続き) になり、切り詰め (編集・やり直し) は行ごと消えるので、記録も一緒に消える。`tool_trace` (画面の表示用・512KB で切れる) とは別の列にした。理由: 画面用の記録は切ってよいが、モデルが読む記録は欠けると署名が合わなくなる。
2. **(2 回目で替えた。下の「続き」の判断 1) 会話ごとの `end_user` と短いトークン。** AI-Router の仮置きは同じ中身を 1 つにまとめる (同じトークンが同じバイト列を預けると同じ id)。`end_user` を利用者の id だけにすると、同じ画像を 2 つの会話に添付した利用者のファイルの id が、2 つの会話で同じになり、会話のファイルの主キー (id) とぶつかる。会話ごとの持ち主にすれば、id は会話ごとに別。代わりに、AI-Router の側の公平さは会話ごと (1 人が 3 つの会話で同時に動かせば 3 人分) になる: 1 人の同時ターンの上限は RAG-System が守っている (`ai_chat_max_turns_per_user`)。**決めてほしいこと 1**: 公平さを利用者ごとにしたいなら、`end_user` を利用者にして、ファイルの id の衝突を別の手で避ける (AI-Router が呼び手の指定した id を受ける、など)。
3. **ファイルのカードは、クリックで RAG-System が実行する (`ran:` を覚えて AI-Router の `execute` に返す)。** AI-Router の決定の道 (`decisions` が `execute` を頼む) だけにすると、クリックの答えが「承認した」だけになり、カードに出る結果 (保存したファイル・移した先) と失敗のやり直し (カードが戻る) が無くなる。今までの画面の動き (結果がすぐ出る・失敗なら戻る) を保つ。代わりに、クリックと決定の間に backend が再起動すると、覚えた結果は `ai_chat_pending_operations` に残るので引き継がれるが、画面のつなぎ (クリックの答えを受けた後に続きを送り損なう) は、従来と同じく失われる。
4. **画面の再接続は backend の記録で応える。** 上の「停止・つなぎ直し」。
5. **モデルの一覧は AI-Router の `/v1/capabilities`** (C1 が巡回で持っている答え) から作る。`/v1/models` を別に呼ばない: 同じトークンの同じ答えで、巡回が 15 秒ごとに更新していて、能力 (画像・思考・窓) も入っている。
6. **カメラの 1 枚の言葉と `open_original_file` の画像の説明は、まだ RAG-System の LLM の行で作る。** AI-Router のモデルで作る道が無い (互換 API を呼ぶ口を RAG-System に持たない)。C5 で RAG-System の LLM の行が消える前に、決める必要がある (**決めてほしいこと 2**)。
7. **ループの試験は残した (`loop_tests/driver.rs`、試験のときだけ)。** ファイルのツールの安全 (権限・隠し名・読んでから編集・カードが固定するもの) は、ループが出すツールとして試験してあり、400 件近くある。ループを RAG-System の本番の道から外したので、同じ駆動役を `#[cfg(test)]` の写しとして残し、試験が通ることを保った。

## 確かめたこと

- `cargo test -p fs --lib`: 1648 件通過・失敗 3 件 (前から落ちる `pdftotext_and_soffice…`・`a_job_reserves_the_disk…`・`a_child_cannot_read_the_workers_environment`)。F6h の担当が「全件のときだけ落ちた」と書いた `a_row_for_a_stage_none…`・`the_frontend_types_…answers`・`a_video_without_a_whisper_row…` は、いまは通る (C1 の書きかけだった)。`services::clip` の 1 件が途中の全件で 1 度落ちた (C2 の書きかけ。次の全件では通る)。
  - 新規 13 件 (`ai_chat::router_tests`): ターンを頼み、短いトークンで、画面の出来事・行・`transcript_append` を保存し次のターンの `messages` にそのまま足す / 行の記録と文から作る前のやり取り (承認の続きは同じ行に足す) / `FsHost` が HTTP で `host_tool_call` に答え、トレースが行に残る / ファイルのカード: プレビュー → カード (今までの操作) → クリックで実行 → 決定が同じ結果を受け、2 回変えない / 拒否 / AI-Router 自身のカード (クリックは何も走らせず、決定で AI-Router が走らせる) / 質問と答えの確かめ / 停止 / 流れが切れて `after=` でつなぎ直す / 録音を AI-Router に置き、その id が会話のファイルの id になる / AI-Router が作ったファイルを会話に取り込む / つながらない AI-Router は行を残さずに答える / モデルの一覧。
  - `router_screen` の 4 件: 名前の対応・カードが乗る・質問・ファイルのカード。`router_cards`・`router_files` に各 1〜2 件。
  - 前からの `ai_chat` の試験 (ファイルのツールの安全・ループの守りなど) は `loop_tests/driver.rs` を通って通る。直した試験: 状態の `models.chat` 2 件を AI-Router の答えで書き直し、モデルの一覧の試験 1 件 (行の表から作る) は消した。
- `cargo test -p ai-router -p ai-harness -p ai-router-client`: 288・42・7 件通過 (ai-router に `a_tools_end_has_every_field_of_the_loops_result` を足した)。
- `cargo clippy --workspace --all-targets`: 前からの `stores/task_queue_store.rs` の 1 件 (C2 の書きかけ) 以外 0 件。
- 画面: `tsc -p tsconfig.app.json` 0 件。画面のコードは変えていない。
- 生成: `turn.generated.ts` を `RAG_WRITE_GENERATED=1` で作り直した (`ToolEnd` が Rust の型になった)。

## 残したこと

- **段 C3 の残り (f)**: RAG-System の中に残っている、チャットの道からは使わない部品。`MediaHost` と、その行 (`media_host.rs` の 13 個のツール・`media.rs`・`generation.rs`・`music.rs`・`separation.rs`・`chat_file_jobs.rs` (A1 の `beside_turn`)・`ytdlp_post.rs`・`tools.rs` のうち写真以外)・`ServerHosts` の `MediaHost` の分・`ServerCodeFiles`・`ServerImages`・`/ai/status` の `tools` の一覧の組み込みの分・`loop_tests` のうちメディアと生成の試験。消せなかった理由: `FsHost` の `save_chat_files` と `open_original_file` が `generation.rs`・`media.rs` の関数を使う (分けてから消す)、`media_host.rs` に C4 の未コミットの変更がある、`chat_file_jobs.rs` は `user_jobs/` (C4 の範囲) の関数を呼ぶ、削除は別の段階にしないと試験の差が大きい。本番の道は、これらを呼ばない (駆動役が `ServerHosts` を使わない)。
- **ファイルのツールの未完了の差し戻し** (`loop_guard.rs` の `FileOperationLedger`) は、AI-Router のハーネスの中では働かない (B3b の prs が予告した、ファイルの側に残る部分)。ファイルの編集を失敗したまま答えを返しても、差し戻さない。`HostToolSpec` に本文欄・提供元などの欄を足す段 (B5 の残り) が要る。
- **アプリの言葉の置き場**: `instructions` は AI-Router で「利用者の指示」の枠 (規則より下) に入る。アプリ自身の規則 (誰か・ファイル引数の決まり・案内の文) も、そこに入る。ツールの安全は `FsHost` が守るので壊れないが、規則の重みが下がる。**決めてほしいこと 3**: ターンの要求に `app_prompt` (規則の枠) を足すか。
- **以前のターンの添付が期限切れ** (`files_ttl_seconds`): 仮置きから消えた画像・録音は、AI-Router のメディアのツールに渡せない (`FsHost` の `read_file` は会話のファイルから読めるので使える)。添付し直す。
- **`/ai/status` の `tools`** (画面の案内の節を出し入れする一覧) は、まだ RAG-System の判断 (C1 のまま)。AI-Router のツールの名前の一覧を答えが持てば、置き換える。
- **`ChatModelRow.provider` の型**は `&'static str` から `String` にした (AI-Router の行の `service` を入れる)。TS の型は変わらない。
- 管理画面の `contract.test.ts` の `has the kinds of service…` は、C1 の `ServiceKind` の移動で落ちたまま (範囲外)。

## 続き (2 回目、2026-11-01)

決めたこと (出来上がりの質で判断) に沿って、残っていたものを済ませた。

| 何 | どこ |
| --- | --- |
| 公平さを利用者ごとに: `end_user` = 利用者の id。ファイルの id の衝突は、会話のファイルが自分の id を持ち続け、AI-Router の id を対応表 (`ai_chat_attachments.router_file`) に残す形で避けた。モデルには AI-Router の id が伝わり、`FsHost` はどちらでも引く。AI-Router が作ったファイルは、新しい id で取り込む | `router_turn.rs`・`router_files.rs`・`server_ports.rs`・`stores/ai_chat_store.rs`・`schema/metadata.sql`・`harness/src/ports.rs` (`ChatFiles::find_in`) |
| カメラの 1 枚と `open_original_file` の画像の説明を、AI-Router の互換のチャット (`/v1/chat/completions`、`interactive`) で作る。画像を読める行を選ぶ (ターンの行が読めればそれ、読めなければ別の行か束)。ターンの行が画像を読めるなら、今までどおり縮小した写しをモデルに直に見せる | `router_vision.rs`・`fs_helpers.rs`・`attachments.rs`・`fs_host.rs` |
| `app_prompt` (規則の枠) をターンの要求に足した。RAG-System は、誰か・ファイル引数の決まり・ファイルのツールの案内の文をここで送り、`instructions` には利用者の好みだけを入れる。AI-Router は、これを AI-Router 自身の規則の後ろ・利用者の指示の前に入れる。1 種類 32 行・1 行 2,000 文字まで | `harness/src/contract.rs` (`AppRules`)・`router/src/turns/{request,own,run}.rs`・`turn.generated.ts`・`docs/ai-router.md` |
| (f) の後半: `MediaHost`・`media.rs` (文字起こしとフレームの道具)・`generation.rs`・`music.rs`・`separation.rs`・`chat_file_jobs.rs`・`ytdlp_post.rs`・`code_files.rs` (`ServerCodeFiles`)・`tools.rs` と `fs_helpers.rs` と `util.rs` と `operations.rs` の yt-dlp・ffmpeg・高解像度化の分・`host_schema.rs` のメディアの定義を消した。`ServerHosts` はファイルだけ。`ServerCodeFiles`・`ServerImages` は、`ChatContext` が持たなければならない空の実装 (`NoCodeFiles`・`NoImageCopies`) になった (写しの本物 `ServerImages` は試験のときだけ)。`save_chat_files` は `save_files.rs` に。音声・動画の概要 (`read_file` が返す ffprobe の要約) は `media_kind.rs` に。`/ai/status` の `tools` に、AI-Router のメディアと生成のツールをトークンの方針と使えるサービスから数えて足した (`router_tool_names`) | `apps/backend-rs/src/ai_chat/` |
| 未完了の差し戻し: `HostToolSpec` に `target_args`・`family` を足し、`ToolIndex` が「変える場所を言うツール」を持つ。AI-Router のハーネスの台帳 (`FileOperationLedger`) が、呼び手のツールの失敗を追い、同じ場所の成功で消し、残っていれば答えを一度だけ差し戻す。`FsHost` が自分のツールの引数名と編集の family を言う | `harness/src/{contract,tool_index,host_tools,loop_guard}.rs`・`fs_host.rs` |
| 拒否のあとの文: 結果の文と system の文に「ユーザーが拒否した。実行されていない。変更は何も行われていない。確認待ちは終わっている」と書き、拒否を黙らせる文を外した | `harness/src/followup.rs` |
| `rag-system` のトークンの方針に AI-Router のツールの提供元 5 つ (`agent`・`media`・`web`・`generate`・`code`) | `setup/lib/ai-services.sh` (1 回目) |

### 続きの判断

1. **公平さは利用者ごと。** `end_user` を会話ごとにすると、1 人が 3 つの会話を動かせば AI-Router の中で 3 人分の順番を取れる。RAG-System の `ai_chat_max_turns_per_user` が 1 人の同時ターンを抑えているが、抑えの外に出る分が無いほうが筋が通る。ファイルの id の衝突 (同じ中身を同じ利用者が 2 つの会話に付ける) は AI-Router の側の仕様なので、RAG-System が自分の id を持ち、AI-Router の id との対応を持つ形で避ける。代わりに、1 つのファイルに id が 2 つ (自分のと AI-Router の) ある。`FsHost` は、どちらの id でも引く (`find_attachment`: 自分の id に合う行、無ければ router_file が合う行、同じ会話のものを先に)。同じ AI-Router の id が 2 つの会話のファイルにあっても、`find_in` が呼びの会話のものを先に返す。**利用者ごとの上限が AI-Router の公平な枠に合わさる**: RAG-System が `ai_chat_max_turns_per_user` で頼む前に同時ターンを抑え、AI-Router は同じ利用者の中で 1 つの持ち主として順番を回すので、抑えの中の同時ターンは、他の利用者と公平に順番を待つ。
2. **画像の説明は AI-Router の互換のチャット。** RAG-System の LLM の行 (`LlmClient`) は、チャットからはもう使わない (C5 で消せる)。説明の呼びは、`rag-core` の `ModelCatalog` の通り道 (枠・GPU の順番待ち) ではなく、AI-Router の順番待ちに乗る。代わりに、画像を読む行が無ければ「画像を読めるモデルが AI-Router にありません」で、カメラの 1 枚と `open_original_file` が失敗する (前は RAG-System の別の行を探した)。
3. **`app_prompt` は規則の枠。** アプリ (トークンを持つ呼び手) は、規則・注意・子の規則・誰かを足せるが、`User-Agent` や案内の語の差し替え・確認の前の確かめの文は足せない (AI-Router 自身の値のまま)。利用者の指示 (`instructions`) は閉じ札を取り除いたうえで `<user_instructions>` の中に入り、規則より下と書かれる。試験: `the_apps_rules_stand_above_the_users_instructions`。トークンの方針は、ツールと行を絞るだけで、規則には触れない。
4. **`target_args` は HostToolSpec の欄。** ファイルの名前を知らない台帳にするため、ツール名ではなく、呼び手が「どの引数が変える場所か」と「互いに代わる仲間」を言う形にした。AI-Router のメディアのツール (ルーターの行) は今までどおり行の `target` 関数。
5. **`user_jobs/generation.rs`・`music.rs` の残り。** チャットの生成・音楽のツールが AI-Router に移って、`start_generation` ほか、チャットだけが呼んでいた分が使われなくなった (`#![allow(dead_code)]` と理由を付けて残した。消すのは C4 の範囲の続き)。`beside_turn` (A1) も、呼ぶ側の `chat_file_jobs.rs`・`generation.rs` が消えたので使われていない。同じ範囲。

### 続きで確かめたこと

- `cargo test -p fs --lib`: 1588 件通過・失敗 4 件 (前から落ちる `pdftotext_and_soffice…`・`a_child_cannot_read_the_workers_environment`、単独で通る `a_full_wal_is_checkpointed_off_the_writer`、直した `the_writers_of_a_users_bytes_enter_the_floor`)。新規: `router_tests` に 3 件 (1 つの AI-Router の id が 2 つの会話のファイルにあっても会話ごとに自分のを引く・画像を読む行が説明を作る・ファイルが自分の id と対応表を持つ)、`router_vision` 1 件、`status_payload` の AI-Router のツール名 1 件。消した試験: メディアと生成と yt-dlp のツール (`MediaHost`・カード・定義・方針) の分。`ai_chat` 内は 300 件通過。
- `cargo test -p ai-router`: 300 件 (新規: `app_prompt` が規則の枠にあること・呼び手のツールの失敗が差し戻されること・`ToolEnd` が `ToolResult` の欄を全部持つこと)。`cargo test -p ai-harness`: 44 件 (新規: 呼び手のツールの台帳)。
- `cargo clippy --workspace --all-targets`: 0 件。



HEAD (`9c61818a`) を `git archive` して dev の `clean-src-c3` で作り (3 分 5 秒)、`rag-backend`・`rag-index-worker` を入れ直した。`/api/fs/system/version` は `9c61818a`・`dirty: false`。**スキーマが変わった** (`ai_chat_messages.transcript`) ので、`copy_rows.py` で DB を作り直して行を写した (52 表、行数の差 0、`integrity_check` ok、旧い DB は `/srv/rag-data/metadata/metadata.db.bak-c3-2026-11-01`)。実の Ollama (`gemma4:e4b`) と本物の `rag-ai-router` で、使い捨ての会話 (終わりに全部消した) を `curl` 相当の SSE (`c3_probe.py`) で通した。

| 確かめ | 結果 |
| --- | --- |
| モデルの一覧 | `/ai/status` の `models.chat.available` は AI-Router の行 1 つ (`6600b5867acd`)。AI-Router の表に無い RAG-System 側の外部 API の行 (Anthropic) は、一覧から消える (表が違うため。C5 で表を揃える) |
| 会話 | 「私の名前は太郎です」→ 次のターン「私の名前は?」に「太郎さんです」。`session`・`context`・`draft_token`・`metadata`・`done` の順で、行は `complete`。2 ターン目の `messages` は 1 ターン目の記録 |
| ファイルのツール | `list_files` を実際のストレージに。`tool_start`→`tool_result`、フォルダ名を答えた |
| カード・拒否 | `create_directory` でカード (`kind: create_directory`、鍵 `host:app:create_directory`、これまでの操作の形)。拒否は `decisions` に届き、フォルダは作られない |
| カード・承認 | クリックで `フォルダを作成しました: /c3-probe-dir` (カードの結果)。続きのターンでは、AI-Router の `execute` が同じ結果を受け、記録の tool メッセージに「結果: フォルダを作成しました」(2 回目は走らない)。作ったフォルダは API で消した (ごみ箱) |
| 停止 | 5 つ目の文字で `/ai/chat/stop`。行は `stopped`・`1\n2\n3` までを残した |
| つなぎ直し | 流れている途中で `GET /ai/chat/sessions/{id}/stream`: 最初から最後まで 215 件、本文が一致 |
| 添付 | 録音 (WAV) と画像 (PNG) を付けて送ると、AI-Router の仮置きに置かれ、行のファイルの id が AI-Router の id (`file_…`)。モデルは `open_original_file chat:<その id>` で画像を読めた (RAG-System の側の道具が AI-Router の id を解く) |

**見つけて直したこと** (実機の出力から):

- `ユーザー依頼:` の札がターンの記録に 2 つ付いた (AI-Router の札と RAG-System の札)。言葉だけの文は、札を付けない。
- AI-Router が、カードの呼び出しを外した後に残す、空のアシスタントのメッセージが記録に入る。モデルの server (Anthropic) は空を断るので、次のターンに渡すときに外す。
- AI-Router の行に表示名が無いとき、画面のメニューが行の id だけになった。モデル名を使う。
- **`rag-system` のトークンの方針に、AI-Router のツール (`builtin:agent`・`media`・`web`・`generate`・`code`) が入っていなかった** (R7 のセットアップが「ターンのツールは何も on にしない」としていた)。ターンに出るのは `FsHost` と `tool_search` だけで、`media_transcript`・`view_image`・`todo_write`・`ask_user`・`task` は「使えません」になった。セットアップの方針 (`ai_router_app_policy`) に足し、試験 (`the_policy_of_the_rag_system_token_is_one_the_router_takes`) で見る。

**未** (実機で確かめていない):

- AI-Router のメディアのツール (`media_transcript`・`view_image`・分離・高解像度化) と `ask_user`・Web 検索・MCP のカード。dev の `rag-system` トークンの方針を直す (管理者のトークンを作る) 操作が、自動の権限の確認で断られた。**決めてほしいこと 4**: dev の `./async-setup.sh` を流し直すか、管理画面で `rag-system` の方針の `tools` に上の 5 つを足す。足せば、`c3_probe.py attach` で録音の文字起こしを確かめられる。
- 実画面 (CDP) での会話・カード・添付。画面のコードは変えておらず、出来事の形は試験が `LoopEvent` として読んで確かめている。e2e の台本も流していない。
- 上の修正 (札・空のメッセージ・表示名) は dev (`b6861a0e`) に入れて、会話の記憶と拒否のカードの記録 (札が 1 つ) を確かめた。方針の `tools` は未 (上)。
- **拒否のあと、実の `gemma4:e4b` は「確認待ちの状態です」と答えた** (記録には「拒否されました」の system メッセージがあるのに)。R6 の続きの文 (`followup.rs`) の言い方と、モデルの読み方の問題で、C3 の中継の外。同じ文は AI-Router のハーネスの試験が通している。気づいた範囲外の不具合として残す。

## 実機 (dev、2 回目)

HEAD (`f073aa29`) を `git archive` して dev の `clean-src-c3` で `fs`・`rag_index_worker`・`ai_router` を作り (3 分)、`ai_router` (app_prompt を読む版) と `rag-backend`・`rag-index-worker` を入れ直した。**スキーマが変わった** (`ai_chat_attachments.router_file`) ので、DB をもう一度作り直して行を写した (54 表、行数の差 0、旧い DB は `metadata.db.bak-c3b-2026-11-01`)。

| 確かめ | 結果 |
| --- | --- |
| 会話・記憶 | 「太郎」を覚えて、次のターンで答えた。`app_prompt` を送っても AI-Router が受けた (`deny_unknown_fields` の版に入れた後) |
| 拒否のあとの答え | 実の `gemma4:e4b` が「フォルダの作成は拒否されましたので、`/c3-probe-dir` は作成されていません」と答えた (前は「確認待ちの状態です」)。記録の tool の結果に「ユーザーがこの操作を拒否しました。実行されていません。…もう確認待ちではありません」、system の文に同じ意味 |
| 画像の説明 | 添付の PNG を `open_original_file` で開かせると、画像を読める行を AI-Router の互換のチャットで選び、「真っ赤な単色の画像」と答えた。**実機で見つけて直した**: AI-Router の行の `images` が空 (管理者が書かなかった。Ollama は聞かれたときに言う) と、説明する行が見つからなかった。言われていない行も、読めると言われた行の次の候補にした |
| 添付の id | 行のファイルの id は自分のもの (uuid)。AI-Router の id は対応表に残る (試験で確かめた) |
| ファイルのツール・カードの承認・停止・つなぎ直し | 1 回目と同じ。再確認は拒否・会話・画像だけ |

**未** (実機で確かめていない):

- AI-Router のメディアのツール (`media_transcript`・`view_image` ほか)・`ask_user`・Web 検索・MCP。dev の `rag-system` トークンの方針に `tools` が無い (`/v1/capabilities` の `tools.providers` が全部 `false`)。直すには、管理者のトークンを作る操作が要るが、自動の権限の確認で断られたので、迂回していない。**ユーザーに頼むコマンド** (dev のコンテナで root):

  ```bash
  # 1. 管理者のトークンを作って方針を直す (または管理画面の「トークン」で rag-system の方針の tools に 5 つを足す)
  echo '{"admin": true}' > /root/c3-admin.json
  A=$(ai_router --config /etc/rag-system/ai-router.toml token create --name c3-admin --policy /root/c3-admin.json)
  # rag-system のトークンの id (token list) に、tools.providers の agent・media・web・generate・code を true にした方針を PUT
  #   curl -X PUT -H "Authorization: Bearer $A" -H 'content-type: application/json' -d @policy.json http://127.0.0.1:8700/admin/tokens/<id>/policy
  ai_router --config /etc/rag-system/ai-router.toml token revoke c3-admin; rm /root/c3-admin.json
  # 2. または、セットアップを流し直して新しい方針 (setup/lib/ai-services.sh) で作り直す: ./async-setup.sh --dev (トークンを作り直し、apply-config が backend.env に当てる)
  ```

  `./async-setup.sh apply-config --dev` だけでは、既にあるトークンの方針は変わらない (backend.env と設定を当てるだけ)。入れた後は、`python3 -P /root/c3_probe.py attach` (録音の文字起こしと `view_image`) で確かめる。
- 実画面 (CDP) と e2e: 画面は F6c が `AIChat/` を `apps/chat-ui/` へ移している最中 (作業ツリーに未コミットの移動がある) で、HEAD の画面は 2 つのフォルダの間にある。バックエンドが流す出来事の形は変えておらず、試験が `LoopEvent` として読んで確かめている。画面の台本は、F6c が済んでから流す。

## 残したこと (2 回目の後)

- `services/user_jobs/generation.rs`・`music.rs` の、チャットが使っていた分 (`#![allow(dead_code)]` で残した)。`beside_turn` も同じ。C4 の範囲の続きとして消す。
- `ServerHosts` と `ChatContext` の `own`・`code_files`・`images` は、ループ (試験のときだけ動く `loop_tests/driver.rs`) のための口。C5 で `ChatContext` を試験のものにできれば、本番の側から消える。
- 管理画面の `contract.test.ts` の `has the kinds of service…` は、C1 の `ServiceKind` の移動で落ちたまま (範囲外)。
- `apps/ai-types/src/hostTools.generated.ts`・`chatTools.generated.ts` は、`cargo test -p fs` が書く先が (共有の `CARGO_TARGET_DIR` の都合で) 他のセッションの作業用の写しの木に向くことがあり、手で写した。C3 の差は `hostTools` の `target_args`・`family` だけ。

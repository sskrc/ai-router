# AI チャットのツールリファレンス

> **このファイルは、チャットのリポジトリ (`sskrc/ai-chat`) へ移す途中です (段 V2)。** A1 (chat-product-split-2026-11-07.md) で、AI-Router からチャットの機能を外しました: ターン API・短いトークン・設定の `[turns]`・`[harness]`・トークンの方針の `tools`・`mcp_servers`・`skip_confirmation`・`cors_origins`・`/v1/capabilities` の `tools`・`chat/` の木。下に書いたそれらと `chat/…` のパスは、チャットのリポジトリでのものです。AI-Router の側に今あるのは、互換 API・窓・ジョブ・ファイルの仮置き・AI サービスの API・Web 検索だけです ([ai-router.md](ai-router.md))。

AI チャットのモデルは、ツールを呼んで結果を読み、また次のツールを呼ぶ往復を、回答を書き終えるまで続けます。
ツールが読み書きできるストレージのファイルは、チャットを使っているユーザーが Web から見られる・書き込めるものと同じ範囲で、権限の確かめ方も Web と共通です (後述「ツールとストレージの境界」)。

この往復の中で、検索や読み取りのツールは呼ばれるとそのまま実行されます。
ファイルを作る・書き換える・移動する・削除するツールと、ダウンロードや変換の結果をストレージに保存するツールは、呼ばれた時点では何も変えず、変更の内容を確認待ちの操作 (`pending_operation`) として返します。
権限モードが `ask` (既定) なら、ループはそこで止まり、ユーザーが操作カードで「実行」を押すのを待ちます。

AI 機能全体 (RAG インデックス・OCR・文字起こし・写真 AI) の概要は [ai-features.md](ai-features.md) を参照してください。

実装の主な参照先:

- `chat/apps/backend-rs/harness/` (クレート `ai-harness`、`ai-router-core` と LLM の API の口 `llm-wire` に頼る。ループと、ハーネスが自分で走らせるツールは全部ここ。経緯は [ai-harness-crate-2026-11-01.md](AI/prs/ai-harness-crate-2026-11-01.md)):
  - `contract.rs` / `host_tools.rs` / `tool_index.rs`: 呼び手との取り決め (`HostToolSpec`・`HostToolOutcome`・`ApprovalCard`・trait `HostTools`)、ターンが持つ呼び手の組 (`HostToolSet`)、名前でツールの事実を引く索引 (`ToolIndex`)
  - `ports.rs` / `loop_context.rs`: ループが頼む口 (設定・確認待ちのカードの店・会話のファイルの店・呼び手を作る口 `OwnHosts`・`run_code` の入出力 `CodeFiles`・画像の写し `ImageCopies`・死活 `Reachability`) と、ループの文脈 (`ChatContext`・`ChatState`)
  - `turn_loop.rs` / `agent_step.rs` / `llm_calls.rs`: ターンのループ (`run_turn`)、1 段、行の選び方と呼び出し
  - `approval.rs` / `loop_guard.rs` / `followup.rs` / `turn_stop.rs`: 確認待ちの判定・ループ守りと未完了の台帳・承認の続き・止める印
  - `prompt.rs` / `tool_set.rs` / `tool_spec.rs` / `schema.rs` / `dispatch.rs`: プロンプト、ツールの定義の組み立てと `tool_search`、ハーネスの表の 8 個 (`run_code`・`web_search`・`todo_write`・`ask_user`・`task`・`tool_search`・`http_request`・`create_simulation`) の行と定義、道具の振り分けとカードの実行
  - `mcp.rs` / `searxng.rs` / `http_request.rs` / `run_code.rs` / `code_sandbox.rs` / `subagent.rs` / `todo_tool.rs` / `ask_user.rs` / `simulation.rs`: 外部 MCP、`web_search`、`http_request`、Python のサンドボックス、サブエージェント、作業リスト、質問、シミュレーション
  - `trace.rs` / `wire.rs` / `result.rs` / `loop_support.rs` / `args.rs` / `pending.rs` / `testing.rs`: トレース、ループの出来事の型 (`LoopEvent`。画面へ流す出来事と AI-Router の出来事のもと)、ツール結果の型、ステップの周りの手、引数とカードの作り方、確認待ちの登録、試験用の文脈 (feature `test-support`)
  - `AppPrompt` (`loop_context.rs`): アプリが言うことば (誰か・規則・警告・子の規則・案内の語の差し替え・`User-Agent`)。ハーネスの文はアプリの名前・ツールの名前を持たない
  - `guards.rs`: `fs` の型の名前・環境変数の直読み・変わる static・外のプログラムの起動・返事の直読み・印字・アプリの言葉 (ツール名・「ストレージ」・RAG-System) を、ソースから締め出す番人
- `apps/backend-rs/src/ai_chat/` (サーバーの側): `router_turn.rs` / `router_screen.rs` / `router_cards.rs` / `router_files.rs` (ターンを AI-Router に頼み、流れを画面へ中継する側。下の「AI-Router で動くターン」)・`context.rs` (`ServerChat` は `ChatContext` に `Deref`、`ServerState` は `ChatState` に `Deref`)・`server_ports.rs` / `code_files.rs` (ループの口のサーバーの実装: SQLite とプール・呼び手・ストレージ・画像の変換)・`fs_host.rs` (サーバー自身の呼び手: ファイルのツール 17 個 `FsHost`。メディアと生成のツール (`MediaHost`) は消えて、AI-Router のメディアのツールになった)・`save_files.rs` (`save_chat_files`)・`router_vision.rs` (画像の説明を AI-Router の互換のチャットで)・`host_schema.rs` (その定義)・`persistence.rs` (ターンの行を書く・読む)・`runtime.rs` (ターンの始まりと上限、確認待ちのカードのクリック `run_operation`)・`turn_context.rs` (開いているフォルダと質問の答えの場所)・`operations.rs` / `tools.rs` (カードの実行と写真系のツールの実行)・`provider.rs` (モデルの選択肢の一覧)・`media.rs` / `uploads.rs` / `voice.rs` ほか。ループのファイルにあった、サーバーが要る試験は `loop_tests/`
- `apps/backend-rs/src/ai_chat/edit_match.rs` / `text_diff.rs` / `grep_tool.rs`: 編集の一致回復と差分プレビュー、本文検索

## 実行フロー

エージェントループ (モデルに聞き、ツールを走らせる往復) は AI-Router で動きます (段 C3)。この backend は、ターンを AI-Router の `POST /v1/turns` で頼み、流れを画面へ中継し、ファイルのツール (`FsHost`) を AI-Router の頼みで走らせ、会話を保存する「呼び手」です。詳しくは次の「AI-Router で動くターン」。以下のループの説明 (ツールの並列・束・方針など) は、AI-Router の中のハーネス (`chat/apps/backend-rs/harness/`) のことで、設定は AI-Router の TOML (`[harness]`・`[turns]`) にあります。

モデルの応答にツール呼び出しがある限り、ツールを実行して結果を返すことを繰り返します。

ツールは毎回、API の `tools` パラメータとして渡し (native tool calling)、呼ぶかどうかはモデルが決めます。
これは Ollama (`/api/chat`) でも OpenAI 互換 API (`chat/completions`) でも同じで、JSON プロンプト方式への切り替えやフォールバックは無く、その設定もありません。

使う LLM は、AI-Router の `GET /v1/models` の行か束です (リクエストの `model_id`、指定が無ければ割り当て (`ai_assignments.chat`、AI-Router のモデルの `id`))。`model` にその `id` をそのまま入れて AI-Router に頼み、行・束の解決は AI-Router が `ai-harness` の `llm_calls.rs` でします (ワイヤ形式は `llm-wire` の `openai_compat.rs`・`anthropic_compat.rs`・`ollama.rs`)。この backend は LLM の行を自分で選びません。

同時に走るターンは、全体で `AI_CHAT_MAX_TURNS` (既定 16)・1 人で `AI_CHAT_MAX_TURNS_PER_USER` (既定 3) までです。超えて始めるターンは、書き込む前に `429` と `{"error":"chat_busy"}` で断ります (0 でその上限を使いません)。LLM の行の枠 (`max_parallel`) は利用者ごとの順番で渡し、枠を待つ上限は AI-Router の設定ファイルの `[turns] slot_wait_seconds` (既定 600 秒)、2 秒を超えて待つと状態の出来事 `slot_wait` で「順番待ち (前に N 件)」を出します。詳しくは [ai-features.md](ai-features.md) の「LLM の行の枠と、ターンの上限」。

**読み取り系ツールの並列** (`ai-harness` の `agent_step.rs`、ai-router-2026-11-01.md A4): モデルが 1 回の返事で返した呼び出しは、前から順に 1 つずつ走ります。ただし、続いて並ぶ読み取り系 (`ToolSpec` の分類が `Read` のうち、進捗を出して長く待つ `media_transcript`・`video_frames` (`ToolSpec::heavy`) を除く) は、まとめて同時に走ります。上限は設定 AI-Router の設定ファイルの `[turns] parallel_reads` (既定 4、1 で 1 つずつ)。

- 読み取り以外の呼び出し (編集・移動・`task`・`todo_write`・MCP のツールなど) が来たら、そこで区切ります。前の読み取りが全部終わってから、それを走らせ、その後ろの読み取りは次のまとまりになります。
- 外部 MCP のツールが入るのは、サーバーが `readOnlyHint` で「読むだけ」と言い、かつ管理者が確認なしで動かすと決めたもの (`requireApproval: false` か `autoApprove`) だけです。確認待ちのカードになるツールと、`readOnlyHint` の無いツールは入りません。ヒントはサーバーの言い分なので、確認なしにする許可の代わりにはしません。
- 確認待ちのカードになるもの (確認を求める行の読み取りなど) は、まとめに入れません。カードを作った時点で、今までと同じくそのターンは止まります。ループの番人が拒む呼び出しと、同じ呼び出しの繰り返しも入れません (番人は前の失敗を見てから次を見ます)。
- 結果は、モデルにも画面にも、記録の `tool_trace` にも、呼び出しの順で届きます。遅い読み取りが先頭にあると、その後ろの結果はその終わりを待ってから届きます。画面には、まとまりの `tool_start` が先に並び、続けて `tool_result` が呼び出しの順に並びます (画面は `call_id` で結び付けるので、順が混ざっても崩れません)。
- ターンの停止は、走っている読み取りを全部止めます。止められた読み取りはそれぞれ停止のエラーを返し、次のステップが始まる前にターンが止まります。失敗の数え方 (ループの番人・未完了の差し戻し) は、1 つずつ走るときと同じです。

`model_id` と `ai_assignments.chat` には、行の代わりに LLM の束 (AI-Router の束。管理者が「同じモデル」と宣言した行の組。AI-Router の管理画面で編集します。RAG-System の設定 `ai_model_bundles` はもう読みません) の `id` も書けます。束のときは、ターンの初めに AI-Router の `choose_member` が、落ちていない行から、前のターンに答えた行の枠が空いていればその行、空いていなければ枠の空いている行 (`common/row_choice.rs` の順) を 1 つ選び、そのターンの間は変えません。選んだ行の `id` は、ターンが開くアシスタントのメッセージの `row_id` と、最初の `session` イベントの `row_id` に残ります。確認待ちのカードに答えた続きは新しいターンなので選び直しますが、前の行が空いていれば同じ行です。`task` の子は束の `id` を取らず、行を自分で選びます。Anthropic の行の思考は、作った行にだけ結び付くので、会話が別の行に移ると前の思考は外して送ります。詳しくは [ai-features.md](ai-features.md) の「LLM の束」。
OpenAI 互換では、送信時にメッセージを写像します (user / tool の `images` → `image_url` part、tool 結果の画像は直後の user メッセージに、ツール引数はオブジェクト → JSON 文字列)。

1. LLM が本文 (`content`) と native の `tool_calls` を返す
2. エージェントループが `tool_calls` を先頭から順に実行する
3. ツールの実行結果を LLM に返す
4. 実行結果に `pending_operation` が含まれる場合、権限モードが `ask` (既定) ならその時点でループを止めてユーザーの確認待ちにする。`full` (入力欄の「フルアクセス」) か、その種別を「常に許可」済みなら、その場で実行して結果をツール結果として返し、ループを続ける (後述「確認の 2 段」)。`ask_user` の問いは、権限モードにかかわらずループを止める (後述「`ask_user`」)
5. LLM が次のツール呼び出し、または最終回答を返す
6. `tool_calls` が空になるまで繰り返す

`tool_calls` は配列形式で、1 回の LLM 応答に含まれる呼び出しは先頭から順にすべて実行します。途中の呼び出しが確認待ち (`ask` モードの `pending_operation`) になったときは、そこでターンを止め、同じ応答の残りの呼び出しは実行しません。

LLM の応答 (Ollama / OpenAI 互換の応答から読み取った形):

```json
{
  "content": "ユーザーに見せてもよい短い進捗、または最終回答",
  "tool_calls": [
    {
      "id": "call_1",
      "name": "tool_name",
      "arguments": {
        "key": "value"
      }
    }
  ]
}
```

上限:

- 最大ステップ数: AI-Router の設定ファイルの `[harness] agent_max_steps`、既定値 `40` (`0` 以下で無制限)
- 1 ステップあたりのツール呼び出し数: 上限なし (確認待ちが出たところで打ち切り)。続いて並ぶ読み取り系ツールは、AI-Router の設定ファイルの `[turns] parallel_reads` (既定 4、1〜16) 本まで同時に走る (下の「読み取り系ツールの並列」)
- LLM に返すツール結果の長さ: `content` は 24,000 文字、`error` / `hint` は各 4,000 文字で切り詰める (固定。設定は無い)

## AI-Router で動くターン

設計は [ai-router-2026-11-01.md](AI/plan/done/ai-router-2026-11-01.md) の §7、記録は [chat-on-ai-router-2026-11-01.md](AI/prs/chat-on-ai-router-2026-11-01.md)。API は [ai-router.md](ai-router.md) の「ターン API」。

```
画面 ──POST /ai/chat──▶ backend (router_turn.rs) ──POST /v1/turns──▶ AI-Router (ハーネス・組み込みツール・MCP)
      ◀── 画面の出来事 ──   中継・会話の保存        ◀── SSE: content / tool_* / host_tool_call / approval_required / turn_end
                            ファイルのツール (FsHost) ── POST /v1/turns/{id}/host-results ─▶
```

- **ターンの前**: `ai_router_url`・`ai_router_token` が無ければ、答えに「AI-Router がつながっていません」を出し (行は書かない)、モデルは `model_id` (AI-Router の行か束。知らない `id` は既定にする)、無ければ設定の既定 (`ai_assignments.chat`、AI-Router のモデルの `id`。落ちていないとき) 、無ければ最初の束か行です (`services::assignments`)。利用者ごとに AI-Router の短いトークン (`end_user` = 利用者の id) を作って使い (作れなければ自分のトークンと `end_user`)、AI-Router の公平な順番・仮置きのファイル・カードは利用者のものになります。添付のうち画像と先に上げた録音は AI-Router の仮置きに置き (`router_files.rs`)、文書・テキスト・カメラの 1 枚はこれまでどおり文にします (カメラの 1 枚の説明は、画像を読める AI-Router の行が作る)。
- **前のやり取り**: AI-Router は会話を持たないので、各ターンの `turn_end` の `transcript_append` (ユーザーのメッセージ・モデルの呼び出しと思考の署名・ツールの結果・答え) を、そのターンのアシスタントの行の `transcript` に保存し、次のターンの `messages` にそのまま足して送ります (`AiChatStore::transcript_for_prompt`)。承認の続きのターンは同じ行の記録に足します。記録の無い行 (流れを失ったターン) は、行の本文から作ります。
- **中継** (`router_screen.rs`): 画面が読む出来事は変えていません。AI-Router の `content` は `draft_token` (段あり) か `token`、`tool_end` と続くカード (`approval_required`・`ask_user`) は `pending_operation` つきの `tool_result`/`tool_error` にします。`session`・`metadata`・`done` は backend が作ります。会話の行は `turn_started` の行 (答える行) が分かってから開きます。
- **ファイルのツール**: `host_tool_call` が来たら、`FsHost` で実行して `/host-results` に返します (同時に来たものは並べて走らせる)。引数・権限・読んでから編集の規則・カードは `FsHost` のままです。
- **カード**: 変えるツールは、`phase: preview` の答え (カードと `operation_ref`) から AI-Router が `approval_required` を出します。画面には、これまでと同じ操作 (カードの `fields`) を、AI-Router のカードの id と鍵で見せます。クリックは `POST /ai/operations/execute`: ファイルのカードはここで実行し (結果は今までどおりカードに出る。失敗ならカードは戻る)、実行の結果を `operation_ref` で覚えます。AI-Router 自身のツールのカード (Web 検索・MCP・委任) はここでは実行せず「承認した」とだけ答えます。続きのターン (`operation_followup`) で、backend は決定 (`approved`・`rejected`・`answered`・`skipped`) を `POST /v1/turns/{id}/decisions` に送ります。承認なら AI-Router が `phase: execute` を頼み、覚えておいた結果を返します (ファイルを 2 回変えない)。質問 (`ask_user`) は、保存先の `pick` を backend が確かめてから送ります。カードは `ai_chat_pending_operations` に残り、backend を再起動しても押せます。
- **停止・つなぎ直し**: 停止は AI-Router の `/stop` に送り、そこまでの答えを行に残して `stopped` にします。画面の再接続は、これまでどおり backend が出来事を覚えていて、`GET /ai/chat/sessions/{id}/stream` で最初から流します。backend と AI-Router の間が切れたときは、最後に読んだ番号の次から `GET /v1/turns/{id}/stream?after=` でつなぎ直します (5 回まで)。backend を再起動するとターンは失われます (行は起動のとき `stopped` になる)。
- **ファイルの id**: 会話のファイル (`ai-chat-attachments`) は自分の id を持ち続けます。AI-Router に渡したファイルと、AI-Router が作って取り込んだファイル (`files` の出来事) は、AI-Router の id を `router_file` 列に覚えます。モデルには AI-Router の id が `chat:<id>` で伝わり、AI-Router のツールにも `FsHost` のツールにも同じ名前で渡せます (`FsHost` は、AI-Router の id でも自分の id でも引く。同じ中身を 2 つの会話に付けて同じ id になっても、会話ごとに自分のファイルを引く)。
- **モデルの一覧**: `/ai/status` の `models.chat.available` は、AI-Router の `GET /v1/capabilities` の LLM の行と束です (落ちているものは出ない)。`tools` (画面の案内の節を出し入れする一覧) は、ファイルのツールとハーネスのツールのほかに、AI-Router のメディアと生成のツールを、トークンの方針と使えるサービスから数えます (`router_tool_names`)。
- **アプリの規則**: 誰か・ファイル引数の決まり・ファイルのツールの案内の文は、要求の `app_prompt` (規則の枠、利用者の指示より上) で送ります。`instructions` には利用者の好みだけを入れます。
- **未完了の差し戻し**: `FsHost` のツールは `target_args` (変える場所を指す引数)・`family` (編集のツールは互いに代わる) を持ち、AI-Router のハーネスは失敗したまま同じ場所で成功していない呼びがあるうちは、ターンが答えで終わるのを一度だけ差し戻します。

渡す設定:

| RAG-System の設定 | AI-Router へ |
| --- | --- |
| `ai_tool_policy` | 提供元の on/off を `builtin` (トークンの方針の内側で狭める) にします。ツール単位の off は渡せないので、トークンの方針 (`tools`) に書きます |
| `ai_chat_full_access_enabled` | 許可した上で、画面が `full` を求めたときだけ `approval_mode: full` |
| `ai_chat_max_turns`・`ai_chat_max_turns_per_user` | これまでどおり backend が、ターンを頼む前に守ります (`429 chat_busy`) |
| `ai_chat_max_parallel_reads`・`..._subagents`・ステップ数・`http_request`・yt-dlp・`run_code` の入れ物・外部 MCP | AI-Router の TOML (`[harness]`・`[turns]`)。RAG-System の設定はチャットに効きません (段 C5 で画面から消す) |
| 利用者ごとのターンの上限 (`ai_chat_max_turns_per_user`) | RAG-System が頼む前に守ります。AI-Router の公平な順番は同じ利用者 (`end_user`) の中で 1 つの枠として回すので、上限の分の同時ターンは、AI-Router の中で他の利用者と公平に順番を待ちます |

## MCP Host

チャットのバックエンドは MCP Host として、外部の MCP サーバーに接続できます。
`transport` は `stdio`、`streamable_http`、旧式の `sse` に対応します。
設定された MCP サーバーに対して `tools/list` を実行し、見つかったツールを `mcp__server__tool` という名前で LLM に公開します。
一覧の取り直しでターンを待たせません (ai-router-2026-11-01.md A6)。前の一覧があれば、期限が切れていてもそれをすぐ返し、裏で取り直します。一覧がまだ無いとき (起動後の最初のターン、定義を変えた直後) だけ待ちますが、そのときもサーバーは同時に問い合わせ、合計で `[harness] mcp_timeout_seconds` までです。答えなかったサーバーは `errors` に載ります。
呼び出されたら `tools/call` を実行し、結果を通常のツール結果としてエージェントループに返します。
サーバーにはつなぎっぱなしにします。サーバーごとにクライアントを 1 つ持ち、一覧の取得も呼び出しも同じつなぎを使うので、`stdio` のプロセスは最初に 1 回だけ起動します。`[harness] mcp_idle_seconds` (既定 300) のあいだ使われなかったつなぎは閉じ、次の呼び出しで開き直します。定義 (コマンド・引数・env・URL・見出し) を変えると、次の使用で新しい定義につなぎ直し、定義から外したサーバーは次の取り直しで閉じます。10 秒以上使われていないつなぎは、使う前に `ping` で生きているか確かめます。つなぎが切れていた (サーバーが死んだ・セッションが切れた) ときは、閉じて 1 回だけつなぎ直します。つなぎ直して送るのは、サーバーに届かなかったと言える失敗 (書き込みの失敗・セッション切れ) と、何度やっても同じ読み取り (一覧・`resources/read`・`prompts/get`・`readOnlyHint` のあるツール) だけです。届いたかもしれない呼び出し (実行中にサーバーが死んだ書き込みのツールなど) は、起きたとおりにエラーで返し、送り直しません。1 つのつなぎの上の同時の呼び出しは、SDK が要求の id で返事を結び付けるので、サーバーごとに順に流しません。
`resources/list` / `resources/read` と `prompts/list` / `prompts/get` も、サーバーごとのメタツールとして公開します。
サーバーがクライアントの roots を求めてきたときは、AI-Router の設定ファイルの `[harness] mcp_roots` で明示した root だけを返します。
`stdio` のサーバーは、バックエンドの環境を引き継がずに起動します (security-review-2026-10-06.md SR-69)。渡すのは `PATH`・`HOME`・`LANG` と、定義の `env` に書いた変数だけです。バックエンドの環境には `FS_INTERNAL_API_TOKEN` などの秘密があるためです。サーバーが要る変数 (API キーなど) は、定義の `env` に書いてください。
バックエンドが root で動くときは、`stdio` のサーバーを専用の利用者 `rag-mcp` で起動します (security-review-2026-10-07.md SC-60)。`setpriv` でほかのグループを外し、新しい権限を取れなくして、作業ディレクトリと `HOME` を `/var/lib/rag-mcp` にします。利用者とその home はセットアップが作ります。環境を空にするのは、利用者を替える前です (root の `env` が先に環境を空にして、`setpriv` を起こします)。替えた後に空にすると、その間だけ `rag-mcp` のプロセスにバックエンドの鍵が見えます (security-review-2026-10-10.md SD-64)。つなぎを閉じて、動いている `stdio` のサーバーがなくなったら、`rag-mcp` の残りのプロセスはすべて止めます (前は呼び出しごとに起動して終えていたので、毎回この掃除が走りました。今はつなぎが開いている間は走りません。サーバーは同じ利用者を共有するので、つなぎっぱなしの間は、別のサーバーとその環境を `/proc` で読める範囲が、同時に動いていた間と同じだけ長くなります)。バックエンドが落ちたときは、`stdio` のサーバーの標準入力が閉じて終わるのが普通で、残ったものは次に最後のつなぎを閉じたときの掃除で止まります。利用者が無ければ、サーバーを root で動かさずに起動を断ります。バックエンド自身は起動直後に dump 不可にするので、同じ利用者の子からも `/proc` の environ は読めません。サーバーが読むファイルは、`rag-mcp` が読める場所に置いてください。

設定:

- AI-Router の設定ファイルの `[harness.mcp_servers]` (空なら MCP は使いません): 既定値 `true`
- AI-Router の設定ファイルの `[harness.mcp_servers]`: `{"mcpServers":{"name":{"command":"...","args":[],"env":{}}}}`、または `{"mcpServers":{"name":{"transport":"streamable_http","url":"http://127.0.0.1:8000/mcp"}}}` 形式
- AI-Router の設定ファイルの `[harness.mcp_servers]` (別ファイルにしたものを読み込ませる場合): 同じ形式の JSON ファイルパス
- AI-Router の設定ファイルの `[harness] mcp_roots`: `[{"uri":"file:///srv/project","name":"project"}]` または `[{"path":"/srv/project","name":"project"}]`
- `[harness] mcp_cache_seconds`: `tools/list` 結果のキャッシュ秒数。既定値 `60`
- `[harness] mcp_timeout_seconds`: MCP 操作のタイムアウト秒数。既定値 `20`。一覧の取得は、サーバーを同時に問い合わせて、全体でもこの秒数までです
- `[harness] mcp_idle_seconds`: つなぎっぱなしのサーバーを、使われないまま何秒で閉じるか。既定値 `300`

ツールの結果の画像と音声のブロックは、会話のファイルとして取り込みます。
画像は、サーバーが送った形のままではなく、変換用の利用者の ImageMagick が作り直した JPEG (長辺 1536px まで・メタデータなし) を、ターンの assistant の行の添付 (`mcp-image-<n>.jpg`) として置きます (security-review-2026-10-07.md SC-25 と同じく、モデルのサーバーとブラウザが読むのは、こちらのエンコーダーが書いた形だけです)。ターンの行が画像を読めるときは、その JPEG をモデルに画像として渡します (`open_original_file` の画像と同じ渡し方)。読めない行には、`chat:<id>` を `open_original_file` に渡すよう伝えます。変換できなかった画像・大きすぎる画像 (変換後 `AI_CHAT_DIRECT_IMAGE_MAX_BYTES`)・9 件目からの分は、取り込まずに理由を結果に書きます。
音声は、中身の先頭のバイトが WAV・Ogg・FLAC・MP3・AAC・MP4・WebM のどれかのときだけ、その種類で会話のファイル (`mcp-audio-<n>.<拡張子>`) にします。サーバーが言った種類は信じません。モデルには、置いた場所 (`chat:<id>`) と、文字にするなら `media_transcript` に渡せることだけを伝え、音声は渡しません。1 件 32 MiB まで、画像と音声を合わせて 1 回 8 件までです。
結果の `raw` と記録のトレースには、画像と音声の base64 を入れません (長さだけ)。確認待ちのカードを押して走らせたときも、カードの載っている行に同じように置きます。このとき画像は、モデルへ直接は渡さず、次のターンのモデルが `chat:<id>` を開いて見ます。カードを押した画面は、再読み込みするまで、置いたファイルを描きません (記録のカードには `generated` として入っていて、再読み込みで出ます)。

サーバーの設定では `allowTools` / `denyTools` / `exposeResources` / `exposePrompts` / `requireApproval` / `autoApprove` を指定できます。
MCP のツールは、既定で全部が確認待ちです (`requireApproval` を書かなければ `true`。security-review-2026-10-07.md SC-19)。
読んだファイルや Web の中身に書かれた指示で、モデルが読んだ内容を引数に入れて外へ送る呼び出しを、利用者のクリック無しに走らせないためです。
確認なしで動かすツールは、管理者が定義で外します。サーバーごと外すなら `"requireApproval": false`、ツールを選ぶなら `"autoApprove": ["search", "list_resources"]` (サーバーの側のツール名。メタツールの `list_resources`・`read_resource`・`list_prompts`・`get_prompt` も同じ) です。
確認待ちのツールは、呼ばれた時点では実行せず、`kind` が `mcp_call` の確認待ちの操作 (`pending_operation`) を返します。
以後はファイル操作と同じく、権限モードが `ask` なら操作カードで「実行」を押すまで動かず、`full` か「常に許可」ならその場で実行します。
カードの `preview.arguments` には、送る引数を字下げした JSON で入れ、カードに「送る引数」として出します (security-review-2026-10-06.md SR-26)。長いものは 8 行か 800 文字で畳み、「全部表示」で開きます。`token` や `password` のような秘密らしいキーの値は「[伏せ字: N 文字]」にしますが、長さは見せます。そのキーの下に読んだファイルの中身を入れられても、長さで気づけるようにするためです。20,000 文字を超えた分はカードに出さず、残りの文字数を書きます。
MCP のカードの「常に許可」は、そのサーバーのそのツールだけに効きます (`approval_key` = `mcp_call:<サーバー>/<ツール>`、SR-66)。

AI-Router は、`ai-router.toml` の `[harness] searxng_url` に SearXNG の URL があれば、これを組み込みのツール `web_search` として公開します。AI-Router のインストーラは、既定でこの機械に SearXNG を入れ、`[search] searxng_url` と同じ URL をここにも書きます (`INSTALL_SEARXNG`。運用者の SearXNG なら `AI_ROUTER_SEARXNG_URL`。[docs/setup.md の「Web 検索 (SearXNG)」](setup.md#web-検索-searxng))。このツールを使えるのは、トークンの方針の `tools` で `builtin:web` が許されたトークンです (方針の `services` の `search` ではない)。MCP のツールではないので、`searxng` という名前の MCP サーバーを登録しても、そのツールは MCP のツールとして扱われます。
これにより、チャットから最新の情報を含む一般の web 検索ができます。
検索語は SearXNG が問い合わせる外部の検索エンジンへ届きます。そのため、会話がファイル・検索の結果・MCP の結果・添付を読んだ後の `web_search` は、確認待ちの操作 (`kind` が `web_search`) になります (security-review-2026-10-07.md SC-51)。カードに送る検索語が出ます。読んだ中身の指示で、その中身が検索語に入るのを止めるためです。何も読んでいない間の検索は、利用者が書いたことしか入らないので、確認なしで動きます。前のターンで読んだものも数えます (応答の `sources`・ツールのトレース・承認した操作の結果)。「常に許可」と `full` では確認しません。
AI-Router の設定ファイルの `[harness] web_search` を切ると、`web_search` は公開しません (AI-Router の設定ファイルの `[harness.mcp_servers]` (空なら MCP は使いません) とは別のスイッチです)。
### `http_request`

公開ウェブへ HTTP 要求を送るツールです (`curl` のようなもの。`chat/apps/backend-rs/harness/src/http_request.rs`)。管理者が設定「AI チャット › チャットに http_request を使わせる」(AI-Router の設定ファイルの `[turns] http_request`) を入れるまでは出ません。定義は省く側 (`tool_search` で読み込む) です。

- 引数: `url` (必須)・`method` (GET・HEAD・POST・PUT・PATCH・DELETE、既定 GET)・`headers` (名前: 値、20 個まで)・`body` (256 KB まで。GET と HEAD には付けられない)・`max_bytes` (応答を読む上限、既定と最大は 1 MB)。
- 行き先: `http`・`https` の完全な URL で、ポートは 80/443、認証情報なし、プライベート・ループバック・リンクローカルのアドレスを書いたものは不可 (`2130706433` や `0x7f.1` のような別の書き方も、URL の解釈で `127.0.0.1` になるので不可)。yt-dlp の `AI_YTDLP_ALLOW_PRIVATE_URLS` は、このツールには効きません。
- 通信は要求ごとに専用の `EgressProxy` (`common::egress_proxy`、`Clients::egress`) を通します。プロキシが名前を解決して、公開でないアドレスが 1 つでもあれば断り、検査したアドレスへつなぎます。名前の再解決はしないので、再束縛でも別のアドレスへは行けません。
- リダイレクトは GET と HEAD だけ、5 回まで追い、行き先ごとに URL の検査をやり直します。本体のある要求は、行き先へ送り直しません (カードに出た 1 か所にだけ送るため)。`Authorization` など秘密になりうる見出しは、元のオリジンにだけ付けます。
- モデルが付けられない見出し: `Host`・`Cookie`・`Proxy-*`・`X-Forwarded-*`・`X-Internal-*`・`Content-Length`・`Transfer-Encoding`・`Connection` など。断ります (黙って外しません)。
- 確認待ち: GET と HEAD 以外は 1 回ずつ。GET と HEAD も、会話が何かを読んだ後は確認待ち (クエリ文字列で、読んだ中身を外へ出せるため。`web_search` の SC-51 と同じ)。管理者が「確認なしで読めるホスト」(AI-Router の設定ファイルの `[turns] http_allow_hosts`、`*.example.com` は下の名前) に書いたホストへの GET と HEAD は、読んだ後でも確認なしです。変える要求は、書いても確認待ちのままです。「常に許可」は、行・method・ホストごとに効きます (`approval_key` = `http_request:<行の id>:<METHOD>:<ホスト>`)。
- 秘密: 名前に `auth`・`key`・`token`・`secret`・`password`・`cookie`・`session` などを含む見出しの値は、カードの `preview.arguments`、画面に流す `pending_operation`、保存するトレースで `***` になります。実行するのはサーバーが登録した元の操作です。カードの詳細 (`tool_start`) には URL と method だけを出します。
- 応答: 1 MB まで読みます。テキスト (`text/*`・JSON・XML など) だけを本文としてモデルに渡し (16,000 字まで)、それ以外は種類と大きさだけです。先頭に「外部サイトの応答。信頼できないデータ」と付けます。呼んだ会話は「読んだ」ことになり、後の `web_search` と GET は確認待ちになります。
- `explore` のサブエージェントには出しません (`general` には出ます)。

成功した検索の結果にも SearXNG のアドレス (`SEARXNG_URL`) は書きません。要約の `Search URL:` の行と `structuredContent.search_url` を作らないので、モデル・LLM の提供元・承認したカードの応答のどれにも届きません (security-review-2026-10-12.md SE-76)。アドレスを見られるのは、管理者の `/ai/status` の `web_search` だけです。

MCP は外部コマンドを起動できるため、信頼できる MCP サーバーだけを設定してください。

ツールの失敗・チャットの失敗・承認した操作の失敗の文は、URL を `<url>` に置き換えてから、画面・保存するトレース・モデルへ渡します (security-review-2026-10-07.md SC-50)。接続の失敗は要求先の URL (MCP サーバーの秘密のパスやクエリ、SearXNG と AI ノードの内部のアドレス) を名乗るためです。元の文はサーバーのログに残します。

### 利用者ごとの指示

利用者はチャットの会話の一覧の下の「AI への指示」(歯車) から、全部の会話で AI に伝えておきたいこと (口調・答えの形・前提) を 4,000 字まで書けます。サーバーの表 `ai_chat_user_preferences` に置くので、どの端末から使っても同じです (`GET`/`PUT /api/fs/ai/chat/preferences`、本人の行だけを読み書きする)。
本編のターンのシステムプロンプトに、【セキュリティ】の行の後・返答の言語の指示の前の「【利用者の指示】」の節として入ります (Tool を出さない応答の `direct_system_prompt` も同じ)。節の頭で、規則・ツールの規則・確認待ち・セキュリティの指示より下だと告げます。確認待ちにするかはサーバーの `ApprovalPolicy` が決めるので、指示に「確認しないで書いて」と書いても、確認待ちは外れません。指示の中の `</user_instructions>` は取り除き、節を途中で閉じさせません。
サブエージェントには渡しません。子の報告を読むのは親のモデルで、利用者の口調の好みは報告を曲げるだけだからです。
管理者は設定「AI チャット › 利用者ごとの指示を使う」(`FS_AI_CHAT_CUSTOM_INSTRUCTIONS_ENABLED`、既定 true) で機能ごと切れます。切ると、誰の指示もターンに入らず、設定の欄も消えます。

チャットの画面が自分で読み込む画像は、チャットの添付と図 (`/api/fs/ai/chat/attachments/<id>`)、このページが作った `data:`・`blob:` だけです (security-review-2026-10-07.md SC-52・SC-53。`chat/apps/chat-ui/src/chatImagePolicy.ts`)。回答・サブエージェントの報告・ツールのトレースの画像の格子 (`web_search` と MCP の画像の結果) は、それ以外を画像として読みません。`web_search` のサムネイルは、サーバーが公開の Web だけに出る取得 (`Clients::egress`) で取り、変換用の利用者の ImageMagick で長辺 320px の WebP に作り直して、ターンの assistant の行の添付にします (`thumbnail_id`、同時 6・1 枚 2 MiB・全体 6 秒まで)。格子はその添付だけを描き、押すと元のページを開きます。取れなかった結果は描きません (chat-ui-feedback-2026-10-29.md U7。前は外部の URL を読まないので、全部が空の枠でした)。モデルが書いた画像やツールが返した URL は、クリック無しに読み込まれます。外部の URL なら読んだ内容を外へ送れ、同じオリジンの `/api/` なら Cookie 付きの GET になるためです。

## 共通仕様

ツールの実行結果は、概ね次の形で LLM に戻ります。

```json
{
  "tool_call_id": "call_1",
  "tool": "tool_name",
  "status": "ok",
  "content": "LLM が読むための結果本文",
  "sources": []
}
```

失敗時:

```json
{
  "tool_call_id": "call_1",
  "tool": "tool_name",
  "status": "error",
  "error": "失敗内容",
  "retryable": true,
  "hint": "再試行のヒント",
  "sources": []
}
```

実際の `tool` メッセージの本文は `{"tool_result": …, "workflow_state": …}` で、上の形は `tool_result` の部分です。
`workflow_state` には、そのターンで見つけた根拠・提示したファイル・確認待ちの操作・作業リスト・失敗した呼び出しを、毎回入れ直します。
ツールが内部に持つ詳細 (`raw`) はモデルには送らず、画面へのイベント (SSE) とトレースにだけ載せます。

`retryable` は失敗の型 (`ToolError` の `Failure`) で決まります。権限が無い・スイッチが切られている・テキストでないファイル・件数や大きさの上限など、同じ呼び出しがまた失敗するものは `false` です (前は文言の印で決めていました)。

同じツールを同じ引数で 2 回失敗した場合、3 回目からは実行せず、前回のエラーを添えて「これ以上同じ引数では実行しません」を返します (`retryable: false`。この断り自体は失敗として数えません)。LLM は `error`、`retryable`、`hint` を見て、検索語・URL・path・ツールを変えて再試行します。

- 「同じ引数」は書き込む中身を除いて比べます (`write_file` の `content`、`edit_file_replace` の `replace`、`edit_file_lines` の `replacement`)。中身だけ書き直した再試行は、場所が同じなら同じ失敗になるためです。
- 確認なしで操作が実行されたとき (フルアクセス・常に許可) は数え直します。フォルダを作った後など、前に失敗した呼び出しが通るようになっていることがあるためです。

モデルがツールを呼ばずに最終回答を返したとき、次のどちらかがあれば 1 ターンに 1 回だけ回答を差し戻し、続けるか、できなかったことをそのまま答えるよう求めます (`harness/src/loop_guard.rs`)。

- 失敗したまま、後で成功していないファイル操作 (`write_file` / 編集 / `move_file` / `delete_file` / `create_directory`)。同じ path か、その中のファイルへの同じ種類の操作が成功すれば解消したとみなします (`write_file` 同士・編集系は互いに代わりになる)
- `todo_write` の作業リストに `pending` / `in_progress` の項目が残っている

2 回目の回答はそのまま受け取ります。最大ステップの最後の 1 手では差し戻しません。

回答はモデルが書くそばから回答欄に流れます (`draft_token`)。SSE の粒度は、モデルのストリームの 1 チャンクが 1 イベントです (分け直さない)。

画面へ流す出来事の型は、サーバーの Rust (`chat/apps/backend-rs/harness/src/wire.rs` の `LoopEvent` と、ツールの結果 `ToolResult`) から試験が書き出します (`chat/apps/chat-types/src/turn.generated.ts` の `ScreenEvent`、`@sskrc/chat-types/turn`。書く試験はチャットサーバーの `turns/ts_tests.rs`)。チャットは、この型で出来事を読みます (`chat/apps/chat-ui/src/chatStreamEvents.ts`)。AI-Router の流れの出来事 (`TurnStreamEvent`) とは、ループが作る出来事 (`thinking`・`tool_draft`・`tool_start`・`assistant_text`・`context`・`todo`・`status`・`subagent_*`) の型が同じで、名前と形が違うのは次の 3 つです。`draft_token`・`token` は AI-Router では `content`。`tool_result`・`tool_error` は `tool_end` (`ok` つき) で、カード (`pending_operation`) は `approval_required`・`ask_user` の別の出来事になります。会話の行を書くサーバーが言う `session`・`tool_progress`・`metadata`・`done` は、AI-Router は流しません (`turn_started`・`files`・`error`・`turn_end`・`operation_done`・`host_tool_call` は AI-Router だけの出来事です)。
そのステップがツールを呼んだとき、または上の差し戻しに当たったときは、流した文章を回答欄から外してトレースに移します (`assistant_text`)。差し戻したものは点線の枠に理由を添えて表示し、読み込み直しても残ります。
この流し方を変える設定はありません。

## ツール一覧

| ツール | 分類 | 主な用途 |
| --- | --- | --- |
| `search_rag` | RAG検索 | Qdrant のベクトル検索で関連チャンクやファイル候補を探す |
| `search_files` | 一般ファイル検索 | ファイル名/パス/ワイルドカードで仮想ファイルを探す |
| `list_files` | 一般ファイル操作 | 仮想ディレクトリの中身を一覧する |
| `read_file` | 一般ファイル操作 | 仮想ファイル本文を読む (音声/動画は概要を返す) |
| `open_original_file` | 一般ファイル操作 | 画像をモデルに直接見せる。音声/動画は長さ・チャプター・文字起こしの有無の概要を返す |
| `media_transcript` | 音声・動画 | 時刻付きの文字起こしを範囲・語で絞って読む。無ければ字幕か Whisper でその場で作る |
| `video_frames` | 音声・動画 | 動画の指定時刻 / 均等 / 映っている内容に近い場面のフレームをモデルに見せ、画面にも出す |
| `inspect_file` | 一般ファイル操作 | ファイル/ディレクトリのメタデータを見る |
| `grep_files` | 一般ファイル検索 | 本文を正規表現で検索する (grep 相当)。結果の行番号は `read_file` / `edit_file_lines` にそのまま渡せる |
| `present_files` | UI表示 | ユーザーに提示すべきファイルだけをチャットカードとして表示する |
| `edit_file_replace` | ファイル編集 | SEARCH/REPLACE または search/replace で部分置換する |
| `edit_file_lines` | ファイル編集 | 指定行範囲を置換する |
| `write_file` | ファイル編集 | テキストファイルを新規作成、または全体上書きする |
| `move_file` | ファイル操作 | ファイル/ディレクトリを移動またはリネームする |
| `delete_file` | ファイル操作 | ファイル/ディレクトリを削除する |
| `create_directory` | ファイル操作 | フォルダを作成する (途中のフォルダもまとめて作る) |
| `yt_dlp_search` | yt-dlp | 動画候補を検索する |
| `yt_dlp_info` | yt-dlp | URL の動画情報を取得する |
| `yt_dlp_download` | yt-dlp | 動画/音声を取得してストレージへ保存する |
| `yt_dlp_download_search` | yt-dlp | 検索語を直接 yt-dlp に渡して動画/音声を保存する |
| `photo_search` | 統合写真検索 | 画像の内容、カメラ、登録人物/顔、場所、撮影日を組み合わせて写真を探す |
| `ffmpeg_convert` | ffmpeg | 保存済みメディアを変換しストレージへ保存する |
| `image_upscale` | 画像の高解像度化 | 画像を高解像度化 (アップスケール) しストレージへ保存する (`image_upscale_enabled` のときだけ公開) |
| `generate_image` | 生成 | プロンプトから画像を作る (`image-gen` の行が応答しているときだけ公開) |
| `generate_music` | 生成 | 曲と楽譜を作る・楽譜で手直しする・楽譜だけを作る (`music-gen` の行が応答しているときだけ公開。下の「生成のツール」) |
| `generate_music_turbo` | 生成 | YuE2-Turbo で曲と楽譜を作る・手直しする・2 本作る (`yue2-turbo` の行が応答しているときだけ公開) |
| `cover_music` | 生成 | 利用者の音声か動画の旋律を、新しい歌詞とスタイルで歌い直す (`yue2-turbo` の行が応答しているときだけ公開) |
| `save_chat_files` | 生成 | `output=chat` で作ってチャット欄に置いたファイルを、フォルダに保存する |
| `separate_audio` | 音の分離 | 音声か動画の音を、声・伴奏などのファイルに分ける (分離の行が応答しているときだけ公開) |
| `todo_write` | エージェント | 作業リストを作り、進捗を UI のチェックリストに見せる |
| `ask_user` | エージェント | ユーザーに 1〜3 個の問いを出し、答えを待つ (選択肢・自由記述・フォルダかファイルの選択) |
| `task` | エージェント | 別の LLM 行でサブエージェントを回す (委任できる LLM 行が 2 本以上のときだけ公開) |
| `run_code` | コード実行 | Python を使い捨てコンテナで実行し、標準出力と図を返す (`code_sandbox_enabled` のときだけ公開)。同時に走るのはサーバー全体と 1 人あたりの上限 (AI-Router の設定ファイルの `[harness.sandbox] concurrent`・AI-Router の設定ファイルの `[harness.sandbox] concurrent_per_user`) までで、超えた分は待ってから断る |
| `http_request` | 外部への要求 | 公開ウェブへ HTTP 要求を送り、応答のテキストを読む (AI-Router の設定ファイルの `[turns] http_request` のときだけ公開。下の「`http_request`」) |
| `tool_search` | エージェント | 定義を省いたツールを、名前かしたいことの語で読み込む (省いたツールがあるときだけ公開) |

### 定義を省くツール (`tool_search`)

ツールの定義と使い方の行を全部プロンプトに入れると、小さいモデルの文脈を食います。そこで、ターンの最初に定義を渡すのは中核 (読む・探す・書く・ファイル操作・`present_files`・`todo_write`・`ask_user`・`web_search`・`photo_search`・音声と動画を読むツール) だけにします。
残り (yt-dlp の 4 つ・`ffmpeg_convert`・`image_upscale`・`run_code`・`task`、表の行の `ToolSpec::defer`) と MCP のツールは全部、システムプロンプトに名前と 1 行の説明だけを並べます。
モデルが `tool_search` を呼ぶと、当てはまるツール (名前の一致、または説明に語が入っているもの。最大 5 つ) の定義を読み込み、そのターンの間、次の呼び出しから使えます。ツールの使い方の行は、その結果に入ります (システムプロンプトはターンの初めのまま)。
読み込んでいないツールを名前で直接呼ぶと、その場で読み込み、「次の呼び出しから使える」と再試行できる失敗で返します。出していないツール (スイッチが切れているものなど) は、使えるツールと読み込めるツールの名前を添えた失敗です。
読み込んだ定義はツールの一覧の末尾に足し、前の定義の並びは変えません。前から一致を見るプロンプトの写し (llama-server・Anthropic) が崩れないためです。次のターンは中核から始めます。承認したカードの続きのターンは、カードのツールを読み込んだ状態で始めます (要求にその呼び出しが入るため)。
サブエージェントも同じ仕組みです (子に許すツールのうち、省いたものを名前で並べる)。Anthropic のネイティブのツール検索 (`defer_loading`) は、系統で道を分けないため使いません。

`image_upscale` について:

- `source` は `/` から始まる path です。
- `model_id` は `/api/fs/jobs/capabilities` の `upscale.models` に返る ID を使います。
- `output_path` は `/` から始まる仮想パスで、`save_to_storage=true` のときだけ有効です。
- `parent_path` だけを指定した場合は、そのディレクトリに自動生成名の PNG として保存します。
- 確認待ちのカードは、元のファイルを uuid で固定します (モデルには見せない)。カードを押すまでの間に名前が変わっても同じファイルを処理し、押したときに今の path をルートから辿り直して権限を確かめます。

### ツールの提供元と方針

ツールの表の行 (`ToolSpec`) は、どの機能の束かを表す提供元を 1 つ持ちます (ai-router-2026-11-01.md B1)。

| 提供元 | ツール |
| --- | --- |
| `builtin:files` | `search_rag`・`search_files`・`list_files`・`list_chat_files`・`read_file`・`open_original_file`・`inspect_file`・`grep_files`・`edit_file_replace`・`edit_file_lines`・`write_file`・`move_file`・`delete_file`・`create_directory`・`save_chat_files`・`present_files` |
| `builtin:photos` | `photo_search` |
| `builtin:media` | `media_transcript`・`video_frames`・`ffmpeg_convert`・`image_upscale`・`separate_audio` |
| `builtin:web` | `web_search`・`http_request`・yt-dlp の 4 つ。サイトへ要求を送るものを 1 つにまとめた (yt-dlp はモデルが選んだサイトへ要求を送るので、メディアでなくここ) |
| `builtin:generate` | `generate_image`・`generate_music`・`generate_music_turbo`・`cover_music`・`create_simulation` |
| `builtin:code` | `run_code` |
| `builtin:agent` | `task`・`todo_write`・`ask_user`・`tool_search` |

外部 MCP のツールの提供元は `mcp:<サーバー名>` (設定の `mcpServers` に書いた名前) です。

方針は設定 `ai_tool_policy` (env `AI_TOOL_POLICY`、JSON。設定画面には出さない) に書きます。

```json
{"providers": {"builtin:web": false, "mcp:mail": false},
 "tools": {"http_request": true, "mcp__mail__list": true}}
```

- `providers` は提供元ごとの on/off、`tools` はツールごとの on/off です。ツールの名前は、組み込みはその名前、MCP は `mcp__<サーバー>__<ツール>` (モデルに見える名前) です。
- ツール自身の指定が提供元の指定に勝ちます。上の例では、web を切って `http_request` だけを残し、`mail` サーバーを切って `mcp__mail__list` だけを残します。書かないものは on です。既定は空 (全部 on)。
- 方針は出すツールを減らすだけです。AI-Router の `[turns]`・`[harness]` のスイッチ (`code_sandbox`・`yt_dlp`・`http_request`・SearXNG など。これらは AI-Router の `GET /v1/capabilities` の `tools.names` に反映され、画面の案内もそれを読む) と、MCP の `allowTools`・`denyTools` はそのまま残り、どちらかが off のツールは、方針が on でも出ません。
- 同じ判定が 3 か所で使われます。ターンに出すツール (定義とプロンプト)、モデルが名前で呼んだときの実行、確認待ちのカードを押したときの実行です。切ったツールを名前で呼ぶと「<ツール> は方針で使えません」と断り (同じ呼び出しはもう通らない失敗)、切る前に作ったカードを押しても何も実行しません。MCP のツールが確認待ちなら、切った後は呼び出しの時点で断り、カードは作りません。
- `tool_search` だけは方針で切れません。出したツールを読み込むだけで、出していないツールは渡さないためです。
- 提供元の名前に誤りがあると (`builtin:` の綴り違いなど) 保存を断ります (`invalid_settings`)。ツールの名前は、MCP のツールや将来のツールもあるので、知らない名前も受けます。

### 呼び手のツール

チャットを呼ぶアプリは、組み込みのツールのほかに、自分のツールをターンに渡せます (ai-router-2026-11-01.md B3a、`chat/apps/backend-rs/harness/src/host_tools.rs`)。ファイルのツール (`search_rag`・`read_file`・`edit_file_*`・`write_file`・`move_file`・`delete_file`・`create_directory`・`photo_search`・`save_chat_files`・`present_files` など 17 個) も、この形で渡しています (B3b、サーバー自身の呼び手 `FsHost`、`apps/backend-rs/src/ai_chat/fs_host.rs`。下の「ファイルのツールは `FsHost`」)。アプリが渡す道は、AI-Router のターン API の `tools` です (RAG-System も `FsHost` をこの道で渡します)。画面や RAG-System の API からは、アプリのツールは渡せません。

- ツール 1 つは `HostToolSpec`: `name`・`description`・`input_schema` に、`approval` (`none`・`always`・`after_read`)・`reads` (呼ぶと「読んだ」ことになるか)・`preview` (確認待ちのカードの中身を呼び手が作るか)・`defer` (定義を `tool_search` で後から読むか)・`display` (画面での名前) を持ちます。
- 名前が組み込みのツール・MCP のツール (`mcp__…`)・`tool_search` とぶつかる、呼び手の間で重なる、モデルが呼べない綴り (`[A-Za-z0-9_-]` で 64 文字まで) の場合、`HostToolSet::new` が断り、ターンは始まりません (`host_tool_name_taken`・`host_tool_duplicate`・`host_tool_invalid_name`・`host_tool_invalid_schema`・`host_duplicate`)。
- ターンは呼び手に `HostToolCall` (`call_id`・`name`・`arguments`・`phase`・`operation_ref`) を送り、`HostToolOutcome` (`preview`・`done`・`failed`) を受けます。確認が要るかは `approval` と `reads` で決まります。`always` は毎回、`after_read` は会話が何かを読んだ後 (添付・読むツールの結果) だけ、`reads` のツールは、結果を見るモデルの行が読みを確認する行 (別のノード) のときです。
- 確認が要るとき: `preview` のツールには `phase: preview` で呼び、カード (`ApprovalCard`: `title`・`summary`・`preview` (`format`: `diff`・`markdown`・`json`・`text`)・`approval_key`・`kind`) と `operation_ref` を受けて、ほかの確認待ちと同じ表に登録し、ターンを止めます。`preview` でないツールは、引数から作ったカードで、`operation_ref` なしです。押す (承認する) と `phase: execute` で、`operation_ref` を付けて呼びます。フルアクセスと「常に許可」の判定は、ほかのカードと同じ `settle_pending_result` の 1 か所です。
- 確認が要らないときは、すぐ `phase: execute` で呼びます。呼び手が 10 分以内に答えなければ、モデルに「答えませんでした」と返して続けます。
- 「常に許可」の鍵は `host:<呼び手の id>:<カードの approval_key>` です (カードに書かれている。`approval_key` が無ければツールの名前)。呼び手が組み込みのツールの鍵と同じ綴りを書いても、通りません。
- カードのクリックは、ターンとは別のリクエストです。ターンが始まるとき、そのターンの呼び手を (利用者, 呼び手の id) で覚え、カードを承認すると、その呼び手に `execute` を頼みます。再起動すると呼び手のつながりは消えるので、再起動の前に作ったカードは「つながっていません」で断り、カードは残ります。
- 型 (`ApprovalCard` ほか) は `chat/apps/chat-types/src/hostTools.generated.ts` (`@sskrc/chat-types/hostTools`) に、`ai-host-contract` の試験が書き出します。
- 画面は、カードを次のように描きます (ai-router-2026-11-01.md F4、`chat/apps/chat-ui/src/ApprovalCard.tsx`)。見出し (「実行確認が必要です」) と「実行」「常に許可」「却下」のボタンはチャットのもので、どのカードも同じです。その間の本文は、`ChatHost.cardKinds` (種類 → 描く部品) に登録された描き方で描きます。引く名前は、アプリのカード (`host_tool`) ではそのアプリが付けた `ApprovalCard::kind`、サーバー自身の確認待ち (編集・移動・MCP など) ではその操作の `kind` です。登録の無い種類は、汎用の描き方で `title`・`summary`・`preview` を描きます。`preview` は `format` で描き分け、`diff` は差分 (+/− の行数つき)、`markdown` は返事と同じ Markdown (画像は、チャットが読み込んでよい所のものだけ)、`json` は送る引数、`text` はそのままの文字です。長い中身は 8 行か 800 文字から先を畳みます。`json` は、キーの名前に `secret`・`token`・`password`・`api_key`・`authorization`・`cookie`・`session`・`credential` などを含む値を `[伏せ字: N 文字]` に伏せます (MCP のカードと同じ決まり)。RAG-System は、自分の操作の種類 (ファイルのツール・MCP・生成など) を `components/RagSystemChat/ragCardKinds.ts` で登録しています。
- 呼び手の答えには、ほかに次の欄があります。`done` の `sources` (答えの根拠として画面に並べるもの)・`images` (モデルに見せる画像、base64)・`data` (結果のほかの欄。画面のイベントにそのまま出る)、`failed` の `message_without_content` (読みを確認する行へは、ファイルの中身を引いた文)、カードの `fields` (呼び手が自分の描き方を登録した `kind` の、描くための欄)。`preview` への `done` は「承認するものが無い」(フォルダが既にある、など) で、カードは作りません。
- この段では、タスクの子 (`task`) には、サーバー自身の呼び手 (ファイル) のツールだけを渡し、アプリが渡したツールは渡しません。

#### ループとドライバー

ターンは 2 つに分かれています (ai-router-2026-11-01.md B4)。

- **ループ** (`turn_loop.rs` の `run_turn`): モデルに聞き、ツールを走らせ、出来事を画面へ流します。会話を持ちません。入力 `TurnInput` は、前のやり取り (`previous`。窓に合わせてループが削ります)・ユーザー自身の指示・会話が何かを読んでいたか (`has_read`)・呼び手のツール・開いているフォルダなどです。出力 `TurnOutcome` は、終わり方 (`Answered`・`Stopped`・`WaitingApproval`・`Failed`)・答え・思考・画面が答えと一緒に描くもの (トレース・根拠・提示したファイル・作業リスト・窓の量)・`transcript_append` です。
- **`transcript_append`**: このターンが、次にモデルが読むものへ足すメッセージを、読んだ順に並べたものです。答えたカードの呼び出しと結果とその後の文・ユーザーのメッセージ・ステップが足したもの (モデルの呼び出しと思考・ツールの結果・答え)。ループは返すだけで、いまの会話の行にはこの全部を置く場所が無いので、ドライバーは書きません (トレースの `turn_end` に出ます)。次のターンは今までどおり行から前のやり取りを組み立てます。
- **ドライバー** (以前の `TurnDriver`。ループが AI-Router に移った (段 C3) いまは、`router_turn.rs` が同じ役目をします。ループの試験のための写しが `loop_tests/driver.rs` にあります): ターンの前に、ユーザーのメッセージと空のアシスタントの行を書き (最初のトークンの前。読み手が離れても会話に残るため)、ループが要るものを読みます (前のやり取り・窓・ユーザーの指示・読んだ印・答えたカードの記録)。ループを回したあと、閉じる出来事 (`metadata` のあとに `done`。失敗したターンは `done` だけ) を流し、答え・思考・トレース・根拠・提示したファイル・作業リスト・窓の量を行に書きます。
- ループが頼む口は `ports.rs` の 3 つです。設定 (`CurrentSettings`)、確認待ちのカードの店 (`PendingStore`: `put`・`take`)、会話のファイルの店 (`ChatFiles`: 引く・並べる・実体の場所・先に送った録音・実体を書く・行を足す)。サーバーの実装は `server_ports.rs` (SQLite とプール) です。
- `ChatContext` は `AppContext` に deref しません。ループが使うのは、設定・HTTP のクライアント・モデルの状態と枠・死活・確認待ちのカードの店・会話のファイルの店で、サーバーの木・ファイル・店は `ChatContext::app` と書いて使う側 (ファイルとメディアのツール・カードの実行・ドライバー) だけが触ります。`lib.rs` の `loop_boundary` が、ループのファイルがサーバーの手 (`.app`・`AppContext`・`ai_chat_store`・`crate::stores`・ドライバーの関数など) を名指さないことを、ソースを読んで確かめます。

#### ファイルのツールは `FsHost`

ファイルのツールは、組み込みのツールの表 (`ToolSpec`) の行ではなく、サーバー自身の呼び手 `FsHost` (`fs_host.rs`) のツールです。ターンは、アプリのツールと同じに扱います (定義を出し、`HostTools::call` で頼み、変えるツールは `preview` → `execute`)。中身は組み込みだったときのままで、引数・ACL の確かめ方・ファイルを uuid と SHA-256 で固定するカード・読んでから編集の規則・カードの差分・結果は変わりません。

- `FsHost` は `in_process` の呼び手です。呼び出しに時間の上限は付けず、カードは画面が知っている `kind` (`edit_file_replace`・`move_file` など) と欄 (`ApprovalCard::fields` にそのカードを丸ごと) で出し、「常に許可」の鍵はその `kind` のままです (`host:<id>:…` にはしません)。カードを押したときは、ターンを持たない `FsHost` を作って実行します (再起動の後でも押せます)。
- `operation_ref` は、カードを作ったときに固定した欄 (`operation_id`・`kind`・`target`・`expected_sha256`・`expected_absent`・`create_plan`) の JSON です。引数は押したときにカードから戻ります。画面に出すカードには `operation_ref` を載せません。
- カードに載るのは、それまでと同じ `kind`・`arguments`・`target`・`preview` に、押したときに誰が実行するかを表す `host_call` (`host`・`tool`・`call_id`) を足したものです。
- 読むツールは、読みを確認する行ではループが `read_tool` のカードで止めます (鍵は行ごと)。続けて読むツールは同時に走ります。
- 変えるツール (`edit_file_*`・`write_file`・`move_file`・`delete_file`・`create_directory`・`save_chat_files`) は `approval: always`・`preview: true`、読むツールは `approval: none`・`reads: true`、`save_chat_files` だけが `defer: true` です。ツールの行 (種類・提供元・スイッチ・案内の文・実行中の 1 行) は `fs_host.rs` の `FileTool::spec` に置き、`spec_of` が表の行と同じに引きます。
- 表の行を外したので、モデルに渡すツールの並びは「組み込み → MCP → ファイル → アプリ」になります。プロンプトの案内の文とカードが出るツールの一覧も、ファイルのツールが先です。

### チャットの画面を組み込む (カスタム要素 `<ai-chat>`)

チャットの画面は `chat/apps/chat-ui` (`@sskrc/chat-ui`) のパッケージで、React のアプリは部品 `AIChat` として、React を使わないページは**カスタム要素 `<ai-chat>`** として組み込みます (ai-router-2026-11-01.md F6c・F6d、組み込み方の全部は `chat/apps/chat-ui/README.md`)。

- 要素は light DOM に描き、`import '@sskrc/chat-ui/register'` で登録します。属性 (`theme`・`locale`・`embedded`・`autofocus`・`selected-file-uuid`) と、プロパティ `transport` (`ChatTransport`。必須)・`host` (`ChatHost` のうちアプリが持つ分。残りは何も描かない既定)・`colors` (`--chat-*` の変数) を受けます。
- 訳は要素が自分の i18next の実体で持つので、ページに i18next が無くても動きます。RAG-System のように React でチャットを持つアプリは、ui-kit とチャットの訳の束を自分の i18next に足します。
- シミュレーションのページは、パッケージが配ります (次の `create_simulation` の節)。場所は `ChatHost.simulationPage` で渡し、既定はありません。
- 要素が `<body>` から外れると、React の root・ダイアログ・キーボードの listener を全部片づけます。複数の要素は互いに独立です。
- `chat/apps/chat-ui/examples/plain-html/` が、台本で答える `ChatTransport` で素の HTML のページにチャットを置いた最小の例で、`pnpm check:example` が headless Chrome で、送信・応答・承認カード・インラインの script と style が無いことまで確かめます。

## RAG 検索ツール

### `search_rag`

RAG/Qdrant のベクトル検索を行います。ファイル名で探す一般ファイル検索 (`search_files`) とは別のツールです。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `query` | 条件付き | 検索語 |
| `queries` | 条件付き | 複数の検索語。`query` か `queries` のどちらかが必要。重複を除いて先頭の 8 件だけを検索し、残りは結果の注記で知らせる (security-review-2026-10-06.md SR-75) |
| `query_match` | No | `queries` の結び方。`any` (OR、既定) または `all` (AND) |
| `top_k` | No | 返す候補数。既定値 `3`、最大 `10` |

できること:

- Qdrant に登録された文書チャンクをベクトル検索する (検索語はそのまま。人物名や顔の鍵を検索語に足すことはしない。写真の人物で絞るのは `search_photos`)
- 検索結果の `sources[].path` を `read_file`、`open_original_file`、`ffmpeg_convert` に渡せる
- 検索結果、ファイル候補、統計情報を `raw` に入れる (モデルには送らない)

主な戻り値:

- `content`: LLM が読む検索コンテキスト。確認を勧める候補があれば、上位 3 件とその理由を先頭に書く
- `sources`: RAG 検索で見つかった根拠 (チャンクやファイル)
- `raw.files`: 関連ファイル候補
- `raw.stats`: 検索統計
- `raw.review_targets`: 確認を勧める候補ファイル

## 一般ファイルのツール

一般ファイルのツールが対象の指定に使えるのは、ストレージ抽象化上の絶対 path だけです。

- `/path/to/file.txt`

path の解決と権限の確認は、backend の中で Web の API と同じ関数が行います (後述「ツールとストレージの境界」)。

UUID、inode、`file_uuid`、`source_uuid`、`job_id`、確認待ちの `operation_id` は内部実装用です。モデルに渡すツール結果・`workflow_state`・確認なしで実行した操作の結果では、これらのキー (と、ジョブの状態確認の URL、RAG のチャンクの `source_key`) をキーの名前で落とします (`prompt.rs` の `is_internal_id_key`)。画面はツールのイベントから同じ値を受け取ります。ツールの引数としても受け付けません。例外はチャットに添付した音声・動画を指す `attachment:<id>` だけです。path が分からないときは、`search_files` か `list_files` で path を確かめてから次のツールを呼びます。

検索・一覧・読み取りで触れただけのファイルは、チャットの末尾に自動では表示しません。ユーザーが次に開くべき成果物や候補は、積極的に `present_files` で明示します。

### `search_files`

ファイル名・パスで検索します。RAG 検索とは別に、ファイルシステム上の名前やパスを直接探します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `query` | Yes | ファイル名、パス、またはワイルドカード |
| `max_results` | No | 最大件数。既定値 `12`、最大 `25` |
| `max_scan_dirs` | No | 走査するディレクトリ数の上限。既定値 `500`、最大 `5000` |
| `max_depth` | No | ルートから辿る深さの上限。既定値 `8`、最大 `64` |
| `exact_name` | No | `true` のとき、名前か path の全体が `query` と一致するものだけを返す (大文字小文字は区別しない)。既定値 `false` |
| `include_dirs` | No | `false` のとき、ディレクトリを結果に含めない。既定値 `true` |

できること:

- ファイル名の部分一致検索
- 仮想パスの部分一致検索
- `*`、`?`、`[]` を使ったワイルドカード検索
- ディレクトリも検索対象に含める

制限:

- 走査はルートからの幅優先で、`max_depth` より深いディレクトリは辿らない
- `max_results` 件そろうか、`max_scan_dirs` 個のディレクトリを見た時点で走査を止める。辿っていないディレクトリが残っていれば、結果に「走査上限に達したため結果は一部です」と書く

### `list_files`

仮想ディレクトリの中身を一覧します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | No | `/` から始まるストレージ抽象化 path。省略時 `/` |
| `max_entries` | No | 最大表示件数。既定値 `80`、最大 `200` |

できること:

- ディレクトリ配下のファイル/ディレクトリ一覧を返す
- ファイルを指定した場合、その親ディレクトリを一覧する
- 各項目の path、サイズ、種別を返す

### `read_file`

テキスト中心の仮想ファイル本文を読みます。画像の確認は `open_original_file`、音声/動画の中身は `media_transcript` / `video_frames` を使います。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | `/` から始まるストレージ抽象化 path |
| `query` | No | 関連箇所抽出に使う検索語 |
| `start_line` | No | 1-based の開始行。指定すると範囲を行番号付き (`番号| 内容`) で返す。別名 `offset` |
| `end_line` | No | 終了行 (inclusive)。`limit` (行数) でも指定できる |
| `line_numbers` | No | 範囲指定なしでも行番号を付ける |
| `max_chars` | No | 最大文字数。既定値 `16000` (LLM に返すときは上の 24,000 文字でも切る)。範囲読みで超えた場合は「続きは start_line=N」と打ち切り位置を返す |

できること:

- テキストファイルの本文を、ストレージ上の実体から読む
- 行範囲を行番号付きで読む。行頭の `番号|` は表示用でファイルの内容ではない (system prompt でモデルにも伝えている)。`grep_files` の `path:行番号` をそのまま `start_line` に使える
- 音声/動画はバイト列を読まず、`open_original_file` と同じ概要 (長さ・チャプター・文字起こしの有無・フレームキャプション) と、`media_transcript` / `video_frames` への案内を返す
- 対象がディレクトリならエラーを返す (`list_files` を使う)
- PDF・Office・OpenDocument・RTF は、本文を取り出して返す。RAG のインデックスと同じ取り出し (`common/document_text.rs`、変換器の別の uid) で、チャットの添付 (`chat:<id>`) と、ストレージの文書 (`read_file`・`open_original_file`) に効く。取り出せなければ、バイト列は返さずにエラー (繰り返さない種類) を返す。読める大きさの上限 (`AI_READ_TOOL_MAX_FILE_BYTES`、既定 16 MiB) を超える文書も、切らずに断る
- そのほかの非テキスト形式は、バイト列を UTF-8 として読める範囲で返す

制限:

- 読み取りバイト数の上限は `AI_READ_TOOL_MAX_FILE_BYTES`、既定値 16 MiB。超えた部分は読まない
- 本文を展開できるのは、`apps/backend-rs/src/ai_chat/util.rs` の `is_text_extension` が挙げるテキストの拡張子 (と `.log` / `.json`)
- `target` は path の完全一致で解決する (名前から候補を探すことはしない)

### `open_original_file`

画像と音声/動画を、モデルが確認できる形で開きます。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | `/` から始まるストレージ抽象化 path |
| `query` | No | 確認したい観点や検索語 |
| `max_chars` | No | 最大文字数。既定値 `16000` |

できること:

- 画像は、チャットモデルが画像入力対応なら、縮小したコピーを base64 でツール結果のメッセージに直接添付し、モデル自身が確認できる (RAG 検索でヒットした画像がユーザーの探しているものかの確認などに使える)
- モデルに渡すのは、保存されたバイト列ではなく、変換器 (ImageMagick、HEIC は heif-thumbnailer。`common/converter.rs` の別の uid・ネットワーク無し) が読んで作り直したコピー: 1 枚目のフレームだけ、向きを正し、長辺 1536 px まで、メタデータ無しの JPEG (HEIC は PNG)。モデルのサーバー (Ollama の画像の読み込み) が読むのは、こちらのエンコーダが書いたものだけになる (security-review-2026-10-07.md SC-25)。チャットの添付画像のキャプションも同じコピーから作る。座標や大きさは元の画像のものではないので、モデルには比率で言うように伝える
- チャットモデルが画像非対応の場合は、ビジョンモデルによるキャプションと OCR のテキストにフォールバックする。説明に使う行は、インデックスのキャプションに割り当てた行、次にほかの行の順に、画像を受ける最初の行。ただし `task` の委任先と同じ規則で、会話の行と別の外部の API の行は使わない (security-review-2026-10-07.md SC-54)。画像と、モデルが問いに入れた文が送られるためです。そういう行しか無ければ、説明は失敗にする
- 音声/動画は概要を返す: 長さ・解像度・コーデック、チャプター、保存済み文字起こしの有無 (区間数・字数・冒頭)、インデックスのフレームキャプション (時刻付き、最大 12 件)、`media_transcript` / `video_frames` への案内。中身そのものはこの 2 つで読む
- 対象がディレクトリならエラーを返す
- 会話の文書の添付 (`chat:<id>`、PDF / Office / OpenDocument / RTF) は本文を取り出して返す。取り出せなければエラー (壊れている、または文字のない文書) を返し、バイト列は返さない
- ストレージの PDF / Office / OpenDocument / RTF も、同じ本文の取り出しで返す。文書でないそのほかの形式は、バイト列を UTF-8 として読める範囲で返す

画像の直接添付の制御:

- `AI_CHAT_DIRECT_IMAGE_INPUT=0` で無効化(常にキャプション方式になる。`video_frames` のフレームも同じ)
- `AI_CHAT_DIRECT_IMAGE_MAX_BYTES` で直接添付する最大バイト数を指定(既定 20MB。縮小したコピーがこれを超えたらキャプション方式にフォールバック。元の画像が 64MB とこの値の大きい方を超えたらエラーにする)
- 直接添付した base64 画像は SSE イベントやフロントエンドには送られず、LLM へのツール結果のメッセージにだけ含まれる

### `inspect_file`

ファイルまたはディレクトリのメタデータを確認します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | `/` から始まるストレージ抽象化 path |

できること:

- 仮想パス、名前、種類、サイズ、更新日時、所有者とグループ (ユーザー名・グループ名。名前が引けないときだけ番号) を返す
- 本文を読まずに対象の存在確認や変換対象確認ができる

### `grep_files`

ファイル本文を正規表現で検索します (grep 相当)。`search_rag` (意味検索) と `search_files` (名前検索) の間を埋めるもので、識別子・設定キー・固定の文言など字句が分かっているとき、またはインデックス未完のファイルを探すときに使います。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `pattern` | Yes | 正規表現 (Rust regex)。無効な正規表現は文字列として検索し、結果にその旨を書く |
| `path` | No | 検索起点 (ディレクトリまたはファイル)。省略時 `/` |
| `glob` | No | ファイル名のワイルドカード (例: `*.md`) |
| `case_sensitive` | No | 既定 `false` |
| `max_results` | No | 一致行の上限。既定 `50`、最大 `200` |
| `max_files` | No | 走査ファイル数の上限。既定 `1500`、最大 `5000` |
| `max_depth` | No | 既定 `16` |
| `context_lines` | No | 一致行の前後に付ける行数 (0〜3) |

結果は `path:行番号: 行` (文脈行は `path-行番号- 行`) で返り、走査したディレクトリ / ファイル数と打ち切りの有無を先頭に書きます。

制限:

- 走査は `search_files` と同じ BFS で、`check_visible` を通った項目だけを見る
- 対象はテキスト拡張子 (`is_text_extension`) と `Dockerfile` / `Makefile` 等の拡張子なし定番、サイズは `AI_EDIT_TOOL_MAX_FILE_BYTES` (既定 2MB) まで
- 1 回の走査は `AI_GREP_TOOL_TIME_BUDGET_MS` (既定 8000) で打ち切り、「一部の結果」として返す
- 実装は `apps/backend-rs/src/ai_chat/grep_tool.rs`

### `present_files`

ユーザーにチャット上でファイルカードとして提示すべきファイルだけを明示します。
探索中に見ただけのファイルには使わず、ユーザーが開くべき成果物・候補・確認対象にだけ使います。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `path` | 条件付き | 1件の絶対 path |
| `paths` | 条件付き | 複数の絶対 path |
| `note` | No | 表示カードに添える短い説明 |

`path` または `paths` のどちらかが必要です。UUID、inode、job_id は受け付けません。

## ファイル編集・破壊的操作のツール

これらのツールも、一般ファイルのツールと同じく仮想ファイルシステム上の path で対象を指し、Web の操作と同じ関数で書き込みます。

呼び出された時点では実行せず、`pending_operation` と差分/操作のプレビューを返します。権限モードが `ask` なら、フロントエンドの操作カードの「実行」が `/api/fs/ai/operations/execute` を呼んだ時点で実行されます。

### 確認の 2 段 (ask / full) と「常に許可」

入力欄のチップで権限モードを切り替えます (`ChatRequest.permission_mode`。実装は `chat/apps/backend-rs/harness/src/approval.rs`)。

| モード | 破壊的なツールの振る舞い |
| --- | --- |
| `ask` (既定・「許可を求める」) | `pending_operation` を返してターンを終える。ユーザーが操作カードの「実行」を押すと `/api/fs/ai/operations/execute` が走り、フロントが「続けてください」で次のターンを開く |
| `full` (「フルアクセス」) | 同じ操作を**その場で** `execute_pending_operation` に通し、`operation_result` と `auto_approved="full_access"` を付けたツール結果をモデルに返してループを続ける。1 ターンで複数の編集・削除が完結する |

`ask` の操作カードには「常に許可」もあります。押した操作種別 (`kind`) はそのブラウザのタブを開いている間 `auto_approve_kinds` としてリクエストに載り、サーバーは同じ即実行経路 (`auto_approved="always"`) で処理します。タブの `sessionStorage` に利用者ごとに置くので、接続が切れてページを読み直しても残り、タブを閉じると消えます (chat-ui-feedback-2026-10-29.md U3a。前はページのメモリだけで、読み直すと同じ種別をまた聞かれました)。
カードが `approval_key` を持つときは、`kind` ではなくそれを覚えます。MCP のカードは `mcp_call:<サーバー>/<ツール>` を持ち、1 つのツールを許しても、ほかのツールやほかのサーバーのツールは確認待ちのままです。`approval_key` の無い `mcp_call` は、`auto_approve_kinds` に `mcp_call` があっても即実行しません。

どちらの経路も `execute_pending_operation` を通るので、後述の SHA-256 照合・read 強制・編集/削除前バックアップは、操作カードから実行したときと同じように行われます。省かれるのはユーザーのクリックだけです。

カードの「実行」の結果 (成功・失敗) と却下は、サーバーが会話の記録のカードにも書きます (`persistence.rs` の `record_card_outcome`。成功はジョブ・保存したファイル・結果を入れて `pending_operation` を外し、失敗は確認待ちに戻すので残します)。前は押した画面の状態にだけ入り、開き直すとカードが確認待ちに戻って、押すと 409 でした (chat-ui-feedback-2026-10-29.md U3b)。

カードに答えた後の次のターンで、フロントが送るのは `operation_followup` (`operation_id` と `approved` / `rejected` / `error`) だけです (security-review-2026-10-07.md SC-56)。モデルへ伝える文はサーバーが組みます (`harness/src/followup.rs`)。`/api/fs/ai/operations/execute` が実行の結果を `operation_id` で 1 時間覚えておき、却下ならまだ登録されているカードを取り出します。`system` の役で保存するのは、承認・却下・失敗ごとの固定の文だけです。カードの種別・概要・対象と結果 (読み取り・検索・委任は 16,000 文字、ほかは 4,000 文字、失敗は 700 文字まで) は、ツールの結果として渡します。カードの道具を呼んだ assistant のメッセージと、その結果の tool のメッセージの組を、そのターンの user のメッセージの前に合成します (security-review-2026-10-10.md SD-70。前は user のメッセージの先頭に文字でつないでいて、結果が `ユーザー依頼:` と書けば利用者の依頼と見分けが付きませんでした)。user のメッセージには利用者が送った文だけが残り、結果は以後のターンの履歴には戻りません。前はフロントが組んだ文を `system_followup` で送り、読んだファイルや外部の返した文が、以後の毎ターン `system` の権威で入っていました。

管理者は設定「AI チャット › チャットの『フルアクセス』を許可」(`FS_AI_CHAT_FULL_ACCESS_ENABLED`、既定 true) で `full` を無効化できます。無効のときはリクエストの `full` を `ask` として扱い、UI のチップは無効表示になります。

#### 読み取りの確認 (モデルの行ごと)

エンドポイント表の LLM 行は `confirm_reads` を持てます (security-review-2026-10-06.md SR-25。設定画面では行の「読み取りの確認」)。有効な行でチャットすると、ファイルを読む・探すツール (`search_rag`・`search_files`・`list_files`・`read_file`・`open_original_file`・`inspect_file`・`grep_files`・`photo_search`・`media_search`・`photo_people`・`media_transcript`・`video_frames`、`input_files` 付きの `run_code`) も、`kind` が `read_tool` の確認待ちの操作になります。ツールの結果は、そのままモデルの行へ送られます。別のノードのモデルは、そのノードが乗っ取られると、何を聞かれても読み取りを返して、利用者が見られるファイルを読み出せてしまうためです。

- 既定 (未設定) は、行の URL がほかのノード (私設のアドレス、ドットの無い名前、`.local`・`.lan`・`.ts.net` など) を指すときだけ有効です。この機械の行と外部の API の行は既定で無効です。行ごとに「確認する」「確認しない」を選べます
- カードには、読むツールの引数が「送る引数」として出ます。「実行」の後に読み、結果 (16,000 文字まで) を次のメッセージでモデルに渡します。画像はこの経路では渡せないので、そう書き添えます
- 権限の分岐はほかのカードと同じです。フルアクセスなら確認なしで読み、「常に許可」はツールと行ごとに効きます (`approval_key` = `read_tool:<行の id>:<ツール>`。子のカードは親の行と子の行の id を `+` でつなぎます)。`web_search:<行の id>`、`task_delegate:<行の id>` も同じで、ある行に許した読み取り・検索・委任は、ほかの行にはカード無しで流れません (security-review-2026-10-10.md SD-73)。フロントは行の入った鍵に、許した会話とモデルを添えて持ち、今の会話とモデルに合う鍵だけを送ります (替えれば効かず、戻れば効きます)
- 親の行が有効なら、`task` の子も、どの行で走っていても読み取りを確かめます。子の報告で読み取りを持ち出させないためです。子の読み取りのカードは、承認した結果が続きのターンで渡る親の行の名前を出します (security-review-2026-10-10.md SD-69)
- 編集のカードの差分 (`preview.diff`、置き換える前の行) と、`edit_file_replace` の不一致のヒント (近い箇所の本文) は、画面にだけ出し、モデルへの結果からは外します (security-review-2026-10-07.md SC-57)。読み取りのカードを通らずにファイルの今の中身が渡るためです。編集の失敗 (一致しない・複数に一致する・変わらない・行範囲の外・`expected_text` の不一致) は、この行では引用も行番号も違いも持たない固定の文 (「編集を適用できませんでした。read_file で今の内容を確かめ…」) になり、ツールの結果・`failed_calls`・再試行と未完了の催促・同じ引数の拒否のどれにも同じ文が入ります (SD-66)。画面とログは全文のままです。また、編集の道具の呼び出しも「読んだ」ことに数え、そのあとの `web_search` はカードになります (SD-67)。件数 (`added_lines` / `removed_lines`) は渡します
- 逆に、子の行が有効なら、`task` の委任そのものが `kind` が `task_delegate` の確認待ちの操作になります (security-review-2026-10-07.md SC-59)。依頼文は親のモデルが書くもので、読んだ中身を入れられるためです。カードには子ごとの依頼文と行が出ます。「実行」の後は、カードに出した行で子を走らせ、報告 (16,000 文字まで) を次のメッセージでモデルに渡します。子が自分の確認待ちの操作を作ったら、そこで止まります

操作カードには `preview.diff` (unified 形式、文脈 3 行、最大 160 行) と `added_lines` / `removed_lines` が入り、「実行」を押す前に変更内容を確かめられます。

確認待ちの操作はサーバー側にも保存されます。実行のエンドポイントは、クライアントが送る operation JSON を実行内容としては信頼せず、`operation_id` でサーバー側に登録済みの内容を照合して実行します。クライアント側で書き換えた内容は実行されず、1 つの登録は 1 回だけ実行できます (実行に失敗したときは、もう一度「実行」を押せます)。登録の有効期限は `AI_PENDING_OPERATION_TTL_SECS` (既定 6 時間) です。

既存ファイルの編集/上書きは、確認待ちを作った時点の SHA-256 を保持します。「実行」までの間に対象ファイルが変更されていた場合、実行時に stale conflict として止めます。

編集系のツールに共通の安全機構:

- read 強制: `edit_file_replace` / `edit_file_lines` / 既存ファイルへの `write_file` は、事前に `read_file` (または `open_original_file`) で対象を読んでいないと提案自体が失敗します。読んだ後に対象が変更された場合も再読込を要求します。`AI_EDIT_REQUIRE_READ=0` で無効化できます。
  - `delete_file` も、対象がファイルなら事前の read を要求します (ハッシュ比較なし、ディレクトリは対象外)。
  - `move_file` は要求しません。内容を変えずに戻せる操作で、主な対象が動画や画像など `read_file` できないファイルだからです。
- 非 UTF-8 拒否: UTF-8 として読めないファイル (バイナリや別エンコーディング) への編集は、内容を壊さないよう拒否します。
- 編集/削除前バックアップ: 上書き・削除の直前に、物理ファイルを `AI_EDIT_BACKUP_DIR` (未指定なら最初のストレージプールの `ai_backups/`、プールが無い構成では `$RAG_DATA_DIR/ai_backups/`。後者はバックエンド自身の 0700 のディレクトリで、他の利用者が先に作っていたら使わず、操作を止めます) へコピーします。`AI_EDIT_BACKUP_ENABLED=0` で無効化できます。
  - uuid ごとに直近 `AI_EDIT_BACKUP_KEEP` (既定 5) 世代を保持し、`index.jsonl` に記録します。
  - 1 ファイルが `AI_EDIT_BACKUP_MAX_FILE_BYTES` (既定 100MB) を超えるとバックアップしません。ディレクトリ削除時は、合計 `AI_EDIT_BACKUP_MAX_TOTAL_BYTES` (既定 500MB) まで再帰的にバックアップします。

### `edit_file_replace`

SEARCH/REPLACE 形式、または `search` / `replace` で部分置換します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | `/` から始まるストレージ抽象化 path |
| `search` | 条件付き | 置換前のテキスト。別名 `old` / `oldString` / `old_string` |
| `replace` | 条件付き | 置換後テキスト。別名 `new` / `newString` / `new_string` |
| `patch` | 条件付き | `<<<<<<< SEARCH` / `=======` / `>>>>>>> REPLACE` 形式。複数ブロック可 |
| `replace_all` | No | 同じ SEARCH が複数一致した場合に全置換する。既定値 `false`。別名 `replaceAll` |

一致の自動回復 (`apps/backend-rs/src/ai_chat/edit_match.rs`。OpenCode の `edit` ツールの順に倣う):

| 順 | 戦略 | 何を許すか |
| --- | --- | --- |
| 1 | `exact` | バイト一致 |
| 2 | `indentation` | 両側の共通インデントを剥がして一致。置換後のテキストはファイル側の深さに揃え直す (OpenCode はここまでしない) |
| 3 | `line_trimmed` | 各行の行頭・行末の空白を無視 |
| 4 | `whitespace` | 各行の空白の並びを 1 つに潰して比較 |
| 5 | `anchor` | 3 行以上のブロックで、先頭行と末尾行が一致し、中間行の類似度 (Levenshtein) が平均 0.65 以上 |

最初に当たった戦略で決まり、`exact` 以外で当たったときは summary に「インデントを合わせて一致」等の注記が付きます (`preview.strategies` / 実行結果の `strategies`)。

制限:

- 対象はテキストファイルのみ
- 対象サイズ上限は `AI_EDIT_TOOL_MAX_FILE_BYTES`、既定値 `2MB`
- `replace_all=false` で同じ戦略が複数箇所に一致した場合は、一致した行番号を列挙して失敗する (前後の行を足して一意にするか `replace_all=true`)
- どの戦略でも 0 件の場合、ファイル内の最も近い箇所 (類似行) を行番号つきでエラーに含めて返し、モデルが自分で引数を直せるようにする
- 確認待ちには `preview.diff` (unified 形式) が入る

### `edit_file_lines`

1-based inclusive の行範囲を置換します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | `/` から始まるストレージ抽象化 path |
| `start_line` | Yes | 置換開始行 |
| `end_line` | Yes | 置換終了行 |
| `replacement` | No | 置換後テキスト。空なら範囲削除 |
| `expected_text` | No | 置換対象範囲の現内容。指定すると照合し、行番号ズレによる誤編集を防ぐ (推奨) |

### `write_file`

テキストファイルを新規作成、または既存ファイルを全文上書きします。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | 作成/上書きするファイルの、ファイル名まで含めた完全な path (`/サイト/index.html`) |
| `content` | Yes | 書き込むテキスト全文 |
| `overwrite` | No | 既存ファイルの上書きを許可する。既定値 `false` (明示した場合のみ全文上書き可) |

スキーマに載せている場所の引数は `target` だけです。モデルが `target` と `filename` を並べて送ってきたときは、`target` をフォルダ、`filename` をその中のファイル名として読みます。`filename` を捨てて `target` だけを見ると、フォルダに書き込もうとして「target is a directory」で失敗するためです。

| 送られた引数 | 書き込み先 |
| --- | --- |
| `target=/サイト/index.html` | `/サイト/index.html` |
| `target=/サイト`, `filename=index.html` | `/サイト/index.html` |
| `target=/サイト/index.html`, `filename=index.html` (名前の重複) | `/サイト/index.html` |
| `target=/サイト`, `filename=/サイト/index.html` | `/サイト/index.html` |
| `filename=/サイト/index.html` だけ | `/サイト/index.html` |
| `filename=index.html` だけ | 拒否。保存先が分からないので完全な path を求める (ルート直下の `/index.html` とは読まない) |
| `target=/サイト` だけ (既存のフォルダ) | 拒否。`/サイト/index.html` のようにファイル名まで含めるよう返す |
| `target` と `filename` が別の場所 (`/a` と `/b/c.txt`)、`filename` にフォルダを含む (`css/site.css`) | 拒否 |

書き込み先は確認待ちを作るときに決め、操作カードの `arguments.target` に書き戻します (`filename` は残さない)。「実行」の後も同じ関数 (`write_file_destination`) を通るので、カードの path と実際に書かれる path は一致します。

制限:

- テキストのみ
- `content` の大きさの上限は無い。既存のファイルを上書きするときは、その既存のファイルが `AI_EDIT_TOOL_MAX_FILE_BYTES` (既定 2MB) を超えると失敗する (差分と照合のために読むため)
- 新規作成のときは保存先フォルダを提案の時点で確かめる。無ければ「先に `create_directory` で作成してください」で失敗する (「実行」を押してから失敗するカードは出さない)
- 既存ファイルを `overwrite=true` で指したのに読んでいないときは、「既にあるファイルです」と「新しいファイルを作るつもりなら、まだ無い path を」を添えて失敗する

### `move_file`

ファイルまたはディレクトリを移動/リネームします。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | 移動元のストレージ抽象化 path |
| `destination` | 条件付き | 移動先ディレクトリ、または存在しない移動先パス (移動と同時に名前を変える) |
| `new_name` | No | リネーム後の名前 (フォルダは含めない)。移動なしリネームにも使える |

`destination` の読み方:

| `destination` | 結果 |
| --- | --- |
| 既存のフォルダ | その中へ移動 (`new_name` があればその名前で) |
| 存在しないパス `/a/b.mp4` | `/a` の中へ `b.mp4` という名前で移動 |
| 存在しないパスで、末尾が `/`・`new_name` と併用・移動元の拡張子が消える名前 (`/a/2026`) のどれか | 拒否。フォルダのつもりと読めるので、`create_directory` で先に作るよう返す (「親フォルダ + 新しい名前」と読むと、移動元が拡張子の無い `2026` という名前のファイルになる) |

制限:

- 事前の `read_file` は不要 (動画・画像・アーカイブなど読めないファイルもそのまま移動できる)
- 行き先は提案の時点で解決し、操作カードに移動後のフルパスを出す (`preview.destination`)。失敗する移動はカードを出す前に失敗する
- 既定では必ず確認待ち

### `delete_file`

ファイルまたはディレクトリを削除します。ディレクトリは backend の再帰削除を使います。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | 削除対象のストレージ抽象化 path |

制限:

- ルートディレクトリは削除できない
- ファイル対象は事前に `read_file` (または `open_original_file`) で読んでいないと提案が失敗する (`AI_EDIT_REQUIRE_READ=0` で無効化)。ディレクトリは対象外
- 削除前にバックアップ機構 (前述) で物理ファイルを退避し、実行結果に `backed_up` / `skipped` 件数を返す
- 既定では必ず確認待ち

### `create_directory`

フォルダを作成します。途中のフォルダが無ければまとめて作ります (`mkdir -p`)。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | 作成するフォルダのストレージ抽象化 path。別名 `path` / `directory` / `dir` |

動作:

- 作るフォルダが無い (全部既にある) ときは確認待ちにせず、「既に存在します」を普通の結果で返す
- 作るものがあれば確認待ち。カードの summary と `preview.directories` に作成するパスを上から順に全部並べる
- 途中または末端が同名のファイルなら拒否。名前は `validate_component_name` を通す (`.` / `..` / 区切り文字は不可)
- 書き込み権限は、既にある一番深いフォルダに対して提案時と実行時の両方で確かめ、作った各段でも確かめ直す
- 所有者・グループ・モード・ACL は Web のフォルダ作成・フォルダのアップロードと同じ規則 (ACL 継承、`inherit_owner`、親の SGID で `0o2755`)。作るごとに `DirectoryCreated` を送る
- read 強制・バックアップの対象外 (何も上書き・削除しない)

## エージェントのツール

### `todo_write`

複数手順の依頼で、モデル自身が作業リストを持つためのツールです (OpenCode の `todowrite` に倣う)。毎回リスト全体を送り (差分ではない)、サーバーはそのターンの `ChatSessionState.todos` を置き換えて `{"type":"todo","items":[...]}` を SSE で流します。UI は吹き出しの上にチェックリストとして表示し、以後のツール結果の `workflow_state.todos` にも入ります。

引数: `todos` — `{id?, content, status: pending|in_progress|completed|cancelled, priority?}` の配列 (最大 30 件)。実装は `chat/apps/backend-rs/harness/src/todo_tool.rs`。

### `ask_user`

モデルが作業の途中でユーザーに質問し、答えを待つためのツールです (chat-ask-user-2026-10-29.md)。実装は `chat/apps/backend-rs/harness/src/ask_user.rs`、画面は `QuestionCard.tsx`。
依頼の解釈で結果が変わる分かれ目があり、ツールで調べても決められないときだけ使うよう、プロンプトで案内します (調べれば分かることを聞かない・確認待ちになる操作の前に「実行してよいか」を聞かない・秘密を聞かない)。

引数: `questions` — 1〜3 個の問いの配列。

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `question` | Yes | 問いの文 |
| `header` | No | カードの短い見出し (例: 形式、保存先)。20 字まで |
| `options` | No | 選択肢 `{label, description?}` の配列 (6 個まで)。`label` が答えとして返る。省くと自由記述だけの問い |
| `multi_select` | No | 複数選べるとき `true` |
| `pick` | No | `folder` か `file`。ストレージのフォルダかファイルをフォルダの木から選ばせる (`options` は付けない) |

小さいモデルの書き方も受けます (問いを 1 つだけ上の階層に書く・選択肢を文字列で並べる・`multiSelect`)。「その他」の選択肢は落とします (自由に書く欄は画面が必ず付けるため)。

振る舞い:

- 呼ぶとターンが止まり、確認待ちの操作と同じ表 (`ai_chat_pending_operations`、種別 `ask_user`) に問いを登録します。再起動をまたぎ、会話を消すと一緒に消えます。
- **フルアクセスでも「常に許可」でも止まります。** 問いに答えられるのはユーザーだけです。`/ai/operations/execute` も問いを断ります。
- カードで答えると、画面は続きのターン (`operation_followup` の `outcome: "answered"` と `answers: [{selected, text, path?}]`) を送ります。サーバーは登録した問いと突き合わせ、出した選択肢だけを残し (1 つ選ぶ問いは 1 つ)、自由記述を 2,000 字で切り、`path` をユーザーの権限で引き直します (見えない・種類が違うときは `path_error` を添える)。答えはこの呼び出しの結果としてモデルに渡り、ユーザー メッセージの頭にも「[直前の質問への回答]」として残ります (後のターンが読むため。問いの文はモデルの書いた文なので入れません)。
- 問いが開いたまま入力欄からメッセージを送ると、その問いは「入力欄で回答」になり (`outcome: "skipped"`)、モデルには「カードで答えずにメッセージを送った」と伝えます。答えか話題の切り替えかは、モデルがメッセージを読んで決めます。音声会話の発話と添付も、この道で届きます。
- 1 つの問いで 1 つ選ぶだけなら、選択肢を押した時点で答えます。それ以外は「回答する」(または欄で Enter)。
- 音声会話は、ターンの答えの後に問いと選択肢を読み上げます。
- ループの番人: 答えた (または入力欄で通り過ぎた) 直後に同じ問いを出すと断ります。retryable な失敗の直後の問いは、1 ターンに 1 回、先に別の引数や別のツールを試すよう差し戻します。
- `task` の子には渡しません。子は迷った点を報告に書き、親が聞きます。

### `task` (サブエージェント)

委任できる LLM 行が 2 本以上あるときだけ公開されます。別の行 (別 GPU グループなど) で独立した文脈のループを回し、最終報告だけが親のツール結果として返ります (OpenCode の `task` と `explore` / `general` エージェントに倣う)。実装は `chat/apps/backend-rs/harness/src/subagent.rs`。

委任できる行は、会話のモデルの行で決まります (`delegable_rows`、security-review-2026-10-06.md SR-45)。この機械の行と、ほかのノードの行 (私設のアドレスや、ドットの無い名前・`.local`・`.lan`・`.internal`・`.ts.net` などの名前) には、いつでも委任できます。外部の API の行 (公開のアドレスやドット付きの名前) へは、会話のモデルが同じ API (スキーム・ホスト・ポートが同じ) の行のときだけ委任できます。子は利用者のファイルを読み、読んだ内容をその行へ送ります。会話に選んだのと別の提供元へ、それを持ち出させないためです。外部の API へ委任したいときは、チャットのモデルにその行を選びます。モデルが `model_id` で外部の API の行を名指ししても、エラーを返します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `prompt` | Yes | 子への依頼。前提・対象 path・期待する報告の形を具体的に |
| `description` | No | UI に出る短い見出し |
| `agent` | No | `explore` (既定・読み取り専用: 検索 / 一覧 / 読み取り / grep / web 検索) または `general` (編集を含む全ツール。`task` / `todo_write` / `present_files` は除く) |
| `model_id` | No | 使う LLM 行の id。委任できる行の中から選ぶ。省略時は親と別グループの行 → 親以外の行 → 親の行の順で選ぶ |
| `tasks` | No | 上の 4 項目を持つオブジェクトの配列。最大 AI-Router の設定ファイルの `[turns] parallel_subagents` (既定 4、1〜8) 件を並列に実行する |

振る舞い:

- 子はその行のグループに GPU 優先クレーム (`ChatGpuPriorityGuard`) を立てるので、別グループの行なら親と同時に走る
- 子のステップ上限は AI-Router の設定ファイルの `[harness] subagent_max_steps` (既定 12)
- 子の破壊的なツールは親と同じ権限モードに従う。`full` なら即実行、`ask` なら**最初の確認待ちで子を止め**、その `pending_operation` を親のツール結果 (`task` の確認待ち) として持ち上げる。ユーザーが「実行」を押すと、いつもの流れで親が再開する
- 子のツールのイベントは親と同じ SSE に `agent_id` / `agent_label` 付きで流れ、`subagent_start` / `subagent_done` で囲まれる。UI はこれを 1 枚のカードに畳む
- 親への戻り値は task ごとの「見出し — モデル [グループ] (agent, steps, tool calls, ms)」と報告本文。全件失敗のときだけ `tool_error`

### `create_simulation`

動かして見せるページ (物理・アルゴリズム・グラフなど) を、会話の中に出すツールです (`chat/apps/backend-rs/harness/src/simulation.rs`)。定義は省く側 (`tool_search` で読み込む) です。

- 引数: `title` (80 字まで)・`html` (JS と CSS を中に書いた 1 つの HTML、200 KB まで。超えると断り、短くするよう返す)。外のファイル・CDN・`fetch`・フォームの送信は使えないとモデルに伝え、それらしい書き方があれば結果に注意を添える。
- 保存: ページは会話のメッセージの添付 (`kind=document`、`text/html`) として置き、トレースには id・題・大きさだけを入れる (`run_code` の図と同じ。トレースの列は 512K 字を超えると列ごと消えるため)。ファイルとしては書かない (確認待ちもない)。会話を消すと一緒に消える。保存されていない会話では出せない。
- 添付の配信は HTML を `application/octet-stream` のダウンロードとして返す (`attachment_headers`) ので、そのアドレスを開いてもページとして動かない。
- 画面: 会話の中に題・大きさ・「動かす」「コードを見る」のカードが出る。**「動かす」を押すまで、ページを読みも動かしもしない。** コードはモデルが読んだものを元に書いたものなので、押す前に中身を見られる。

動かす枠は 2 重です。

1. アプリが枠に入れるのは `simulation-host.html` (サンドボックス、opaque origin。RAG-System では `/simulation-host.html`)。ここは、中の枠 (`simulation-frame.html`) を作って文書を渡す自分の小さなスクリプトだけを動かし、`frame-src 'self'` を持つ。ページが自分の枠を別のアドレスへ送る (`location.href = 'https://…?d=読んだ中身'`) のは、CSP の指示では止められず、**その枠を持つページの `frame-src` だけが止める** (試験で確かめた。Navigation API は、サンドボックスの枠の cross-origin の移動では発火しないので使えない)。そのためにアプリが直接ではなく、このページを挟む。
2. その中の `simulation-frame.html` が、モデルの書いたページを書き込まれて動く。サンドボックスに `allow-same-origin` が無く (セッションもストレージも親の文書も読めない)、ポップアップ・フォーム・上の画面の移動も無い。CSP は `default-src 'none'` で、インラインのスクリプトとスタイルと、`data:`・`blob:` の画像・音・フォントだけを許す。`fetch`・XHR・WebSocket・EventSource・ビーコン・画像・スクリプト・スタイルシート・フレーム・ワーカー・フォームの送信は、どれも外へ出ない。

2 つのページ (とホストページの `simulation-host.js`) は**チャットのパッケージが配ります** (`chat/apps/chat-ui/assets/`、`@sskrc/chat-ui/assets/…` の `exports`)。置き場所は組み込む側が `ChatHost.simulationPage` (ホストページの URL) で渡し、**既定はありません**。渡さないアプリのカードは「このアプリでは使えません」と言い、ソースの表示だけが残ります。RAG-System は `apps/frontend-web/vite.config.ts` の `chatSimulationPagesPlugin` が、パッケージの `exports` 越しにこの 3 つのファイルを束 (dev ではサーバーの応答) に入れ、ルートに置きます。リポジトリに写しはありません。方針はアプリの持ち物で、組み込む側がこのページを配って満たすことは `chat/apps/chat-ui/README.md` にあります。

両方の方針は `deploy/content-security-policies.env` の `SIMULATION_HOST_CONTENT_SECURITY_POLICY`・`SIMULATION_FRAME_CONTENT_SECURITY_POLICY` に 1 つずつあり、Caddy (`80-caddy.sh` の `FRONTEND_OWN_POLICY_FILES`) が 2 つのページに付けます。DNS の先読みと `Referer` も止めるため、`X-DNS-Prefetch-Control: off`・`Referrer-Policy: no-referrer` を付けます。vite の開発サーバーはヘッダーを送らないので、各ページが同じ方針を `<meta>` にも持ち、試験が 2 つを突き合わせています。

残る危険: `<link rel="preconnect">` が名前の解決だけを外へ送る道は、ブラウザの実装によって CSP が止めない (本文は送れず、名前だけ。試験では確かめていない)。ページが親へ送る `postMessage` は、ホストのページが `simulation:` で始まる型だけを上 (アプリ) へ渡し、アプリはそれを聞いていない。

## yt-dlp のツール

yt-dlp のツールは、動画の検索・情報取得・ダウンロードを行います。ダウンロードしたファイルは、必ずシステムのストレージへ保存します。

4 つとも確認待ちの操作を作ります。情報取得と検索も、モデルが選んだサイトへ要求を送るので、ダウンロードと同じく「実行」を押すまで何も送りません。URL や検索語に読んだファイルの内容が入っていれば、それを外へ送れてしまうためです (security-review-2026-10-06.md SR-4)。カードを作る時点ではホスト名も引きません。名前を引くだけで、DNS のサーバーへ名前が届くからです。名前を引いて私設のアドレスを断るのは、「実行」の後です。

運用者は AI-Router の `[turns] yt_dlp` をオフにして (既定はオフ)、4 つのツールを一覧から外せます。オフにする前に作られたカードも、押しても実行しません。

yt-dlp に渡せる値は 2 種類だけです (security-review-2026-10-06.md SR-23)。

- `http` / `https` の完全な URL。url crate で解き、正規の形 (スキームは小文字) にしてから渡します。スキームの無い値 (`//host:port/`・`host:port/x`)、ほかのスキーム、認証情報の付いた URL、80 / 443 以外のポート、私設のアドレスを直に書いたもの (`0x7f.1` や `[::ffff:127.0.0.1]` の書き方も) は断ります
- 許可した検索の接頭辞 (`ytsearch`・`ytsearchdate`・`nicosearch`・`nicosearchdate`・`gvsearch`・`scsearch`・`bilisearch`) の検索式。件数は 1〜20 に丸めます

yt-dlp は、この確認の後もリダイレクトを辿り、名前を自分で引き直します。そこで yt-dlp の通信はすべて、起動ごとに立てる中継 (`common/egress_proxy.rs`、`--proxy`) を通します。中継は接続のたびに、ポートが 80 / 443 か、名前を引いた先が公開のアドレスかを確かめ、確かめたアドレスへつなぎます。公開のページから `127.0.0.1:6333` へのリダイレクトは、ここで断られます。中継が運ぶのは HTTP だけです。そこでダウンロードは、yt-dlp 自身の取得 (`--downloader native`) で、HTTP(S) か yt-dlp が自分で取る HLS の形式だけを選び、ライブの配信は断ります (security-review-2026-10-07.md SC-48)。ページが rtmp や rtsp、ffmpeg が取る HLS の形式を示しても、ほかのプログラムが中継を通らずに直接つなぐことはありません。`AI_YTDLP_ALLOW_PRIVATE_URLS=true` にすると、URL の確認と中継の両方を外します。

### `yt_dlp_search`

yt-dlp の検索機能で動画候補を探します。YouTube だけでなく、yt-dlp が対応している検索プレフィックスや検索URLも使えます。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `query` | No | 検索語。`search_source` が検索URLの場合は空でもよい |
| `search_source` | No | `ytsearch`、`nicosearch`、`nicosearchdate`、`gvsearch` などの検索プレフィックス、または検索URL |
| `limit` | No | 最大候補数。既定値 `5`、最大 `20` |

できること:

- `ytsearchN:<query>` を使って動画候補を取得する
- `nicosearchN:<query>` や `nicosearchdateN:<query>` など、サイト別の検索プレフィックスも使える
- 検索URLを直接渡して、そのサイトの検索結果一覧を取得できる
- 呼び出しは確認待ちの操作を返す。「実行」の後に検索し、候補のタイトル・URL・投稿者を 1 行ずつ、結果としてモデルに返す
- 結果の URL を `yt_dlp_info` や `yt_dlp_download` に渡せる

### `yt_dlp_info`

URL のメディア情報を取得します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `url` | Yes | `http` または `https` の完全な URL |

できること:

- 呼び出しは確認待ちの操作を返す。「実行」の後に情報を取り、タイトル・投稿者・長さ・URL をモデルに返す
- ダウンロード前の確認に使える

### `yt_dlp_download`

動画または音声を取得し、システムのストレージへ保存します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `url` | 条件付き | 1件の URL |
| `urls` | 条件付き | 複数 URL の配列 |
| `query` | 条件付き | URL がない場合の検索語 |
| `queries` | 条件付き | 複数検索語の配列 |
| `search_source` | No | `ytsearch`、`nicosearch`、`nicosearchdate` などの検索プレフィックス |
| `limit` | No | 検索語を指定した場合の候補数。既定値 `5`、最大 `20` |
| `format` | No | `best`、`audio`、`video` など。既定値 `best` |
| `target_format` | No | `mp3`、`m4a`、`wav`、`flac`、`opus`、`mp4`、`webm`、`mkv` など |
| `path` | No | 保存先のストレージ抽象化 path、またはファイル名 |

`url`、`urls`、`query`、`queries` のいずれかが必要です。
このツールは確認待ちの操作を作ります。呼び出しだけでは実行せず、`pending_operation` を返します。

できること:

- `urls` / `queries` に複数を渡すと、1 件ずつ呼び直すよう求めるエラーを返す (PA-321)
- カードには URL か検索式をそのまま出す。前はカードを作る前にタイトルを取りに行っていたが、それも確認なしの要求だったのでやめた
- 検索語から取得する場合は `search_source` で `nicosearch` などのサイト別検索を使える
- 音声を抽出できる
- `target_format` で、音声なら抽出後の形式 (`mp3` / `m4a` / `wav` / `flac` / `opus`)、動画なら結合後の形式 (`mp4` / `webm` / `mkv`。指定が無ければ `mkv`) を指定できる
- 結合と音声の取り出しは、yt-dlp 自身にはさせません。yt-dlp は取得だけを行い (`--ffmpeg-location` を存在しない場所にし、`--fixup never`)、映像と音声が別々の形式のときは、別々のファイルのまま残します。それを、yt-dlp が終わった後に、ネットワークの無い変換器 (同じ作業場所の ffprobe と ffmpeg。`ai_chat/ytdlp_post.rs`) が結合・変換します。細工した媒体で ffmpeg が乗っ取られても、プロキシを通らずに外やループバックへ繋げないようにするためです (security-review-2026-10-10.md SD-20)
- ダウンロードしたファイルは、アップロード (`/fs/upload`) と同じ取り込み処理 (`import_uploaded_file`) で保存する
- 保存したファイルの `path` を `sources` に入れて返す
- 保存したファイルのうち、ユーザーがすぐ開けると役立つものは、積極的に `present_files` で提示する

制限:

- `yt-dlp` は AI-Router が動く機械の PATH 上に必要。`ai-router-setup.sh` が apt ではなく pip で専用 venv (`/var/lib/ai-router-state/yt-dlp-venv`) に入れ、`/usr/local/bin/yt-dlp` へリンクする
- 版は依存まで `chat/deploy/yt-dlp/requirements.txt` にハッシュ付きで固定する (毎日の自動更新は 2026-10-07 にやめた。root の AI-Router が実行するものを、確かめずに PyPI から上げていたため)。サイトの仕様変更で動かなくなったら、一覧を作り直してセットアップを流す ([setup.md](setup.md))
- 情報取得・検索・ダウンロードに時間の上限は無い (yt-dlp の終了を待つ)。ダウンロードは「実行」のリクエストとは別のタスクで走り、タブを閉じても止まらない
- 最大ファイルサイズは、トークンのファイルの置き場の上限 (`files_bytes`) です
- `save_to_storage=false` のような使い方は不可。保存前提

### `yt_dlp_download_search`

検索語句を直接 yt-dlp に渡し、URL を探すツール (`yt_dlp_search`) を挟まずに上位候補をストレージへ保存します。`search_source` を使うと、YouTube 以外の検索プレフィックスも使えます。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `query` | 条件付き | 保存したい動画/音声の検索語 |
| `queries` | 条件付き | 複数検索語の配列 |
| `search_source` | No | `ytsearch`、`nicosearch`、`nicosearchdate` などの検索プレフィックス |
| `limit` | No | 各検索語の候補数。既定値 `1`、最大 `20` |
| `format` | No | `best`、`audio`、`video` など。既定値 `best` |
| `target_format` | No | `mp3`、`m4a`、`wav`、`flac`、`opus`、`mp4`、`webm`、`mkv` など |
| `path` | No | 保存先のストレージ抽象化 path、またはファイル名 |

`query` または `queries` のどちらかが必要です。
このツールも確認待ちの操作を作ります。呼び出しだけでは実行せず、`pending_operation` を返します。

使い分け:

- URL が既にある場合は `yt_dlp_download`
- 検索候補をユーザーに確認したい場合は `yt_dlp_search`
- 「この曲をmp3で保存して」のように検索語から直接保存したい場合は `yt_dlp_download_search`
- 保存したファイルのうち、ユーザーにすぐ見せると役立つものは、積極的に `present_files` で提示する

## 統合写真検索のツール

写真検索のツールは、写真機能 (`photo_explorer_enabled`) が有効なときだけ公開され、画像の内容とメタデータの条件を組み合わせて写真を絞り込みます。
モデルに見せる検索条件と結果は、ストレージ抽象化上の `path`、カメラ名、登録人物/顔、場所、撮影日時など、人が読める情報が中心です。
ファイルの指定に UUID や inode は使いません。
写真以外 (一般文書など) も含めて RAG 検索するときは `search_rag`、ファイル名や path で探すときは `search_files` を使います。

### `photo_search`

写真画面の検索と同じ統合検索 (画像そのものの埋め込み・キャプションと OCR の埋め込み・ファイル名などの字句インデックスの順位を統合する) と、カメラ・登録人物/顔・場所・撮影日の絞り込みを 1 回で行います。異なるカテゴリの条件は常に AND で結びます。同じカテゴリの中は `*_match` で OR / AND を選べます。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `query` | 条件付き | 画像内容、被写体、行動、OCRなどを探す自然言語 |
| `queries` | 条件付き | 複数の画像内容条件 |
| `query_match` | No | `any` (OR、既定) または `all` (AND) |
| `cameras` | 条件付き | カメラのメーカー名や機種名の配列。部分一致 |
| `camera_match` | No | カメラ条件内の `any` / `all` |
| `people` | 条件付き | 登録済み人物名または alias の配列。完全一致を優先し、候補がなければ部分一致 |
| `people_match` | No | 人物条件内の `any` / `all` |
| `places` | 条件付き | 都道府県、市区町村、施設名などの配列。`place_label` と path に部分一致 |
| `place_match` | No | 場所条件内の `any` / `all` |
| `date_from` | 条件付き | 撮影日時の開始。日付だけの指定も可能 |
| `date_to` | 条件付き | 撮影日時の終了。日付だけならその日の終端を含む |
| `media_type` | No | `image` または `video` |
| `dir_prefixes` | No | 検索対象を絞るストレージ抽象化上のディレクトリ path の配列。どれかの下にあるものを返す |
| `limit` | No | 最大件数。既定値 `20`、最大 `80` |

`query`/`queries`、カメラ、人物、場所、撮影日のいずれかが必要です。`media_type`、`dir_prefixes` は補助条件です。

表の名前はモデルに見せるスキーマの名前です。ハンドラは次の別名も受け付けます (スキーマには載せない。モデルが別名で呼んでも断らないため)。

| スキーマの名前 | 別名 |
| --- | --- |
| `queries` | `q` |
| `cameras` | `camera`、`camera_model` |
| `people` | `person`、`person_name`、`person_names` |
| `people_match` | `person_match` |
| `places` | `place`、`location` |
| `date_from` / `date_to` | `from` / `to` |
| `dir_prefixes` | `dir_prefix` |
| `limit` | `max_results` |
配列と `*_match` の代わりに、単一文字列の `千葉県or神奈川県`、`佐藤 and 鈴木`、`||`、`&&`、`または`、`かつ` も解釈します。曖昧さを避けるには配列と `*_match` を推奨します。

できること:

- `queries=["船の前", "ピースしている"]`, `query_match=all` で複数の画像内容を満たす候補を探す
- `cameras=["nubia Z80 Ultra", "iPhone 16 Pro"]`, `camera_match=any` でカメラのOR検索を行う
- `people=["佐藤", "鈴木"]`, `people_match=all` で両者が同じ写真に写ることを要求する
- `places=["千葉県", "神奈川県"]`, `place_match=any` で地名・施設名の部分一致OR検索を行う
- `date_from` / `date_to` で撮影日時範囲を指定する
- 結果の `path` を `read_file` や `present_files` に渡せる

例の「nubia Z80 Ultraで千葉県で撮影した、佐藤と鈴木が船の前でピースしている画像」は、`people=["佐藤","鈴木"]`, `people_match=all`, `cameras=["nubia Z80 Ultra"]`, `places=["千葉県"]`, `queries=["船の前","ピースしている"]`, `query_match=all` として検索します。

## 音声・動画のツール

ストレージの音声・動画と、チャットに添付した音声・動画の中身をモデルに渡します
(`docs/AI/plan/` の chat-media-input-2026-09-25.md)。どちらも読み取り専用で、確認待ちにはなりません。
読み取り専用のサブエージェント (`agent=explore`) からも使えます。

`target` には次のどれかを渡します。

| 形 | 対象 |
| --- | --- |
| `/` から始まる path | ストレージのファイル (ほかのファイルのツールと同じく、ルートから 1 段ずつ `check_visible` を通る) |
| `attachment:<id>` | チャットに添付した音声・動画 (添付の説明に書かれている id。会話の持ち主だけが引ける) |

### `media_transcript`

時刻付きの文字起こし (`[分:秒–分:秒] 発話`) を返します。

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | 上の表のとおり |
| `start` / `end` | No | 読む範囲。秒数 (`83.5`) か `分:秒` / `時:分:秒` |
| `query` | No | この語を含む区間と、その前後 1 区間だけを返す (空白区切りはいずれか) |
| `max_chars` | No | 既定 `8000`。溢れた分は落とし、続きの `start` を返す |

文字起こしを取る順:

1. 保存済み (インデックスが作ったもの。内容の指紋 `(size, mtime)` が今のファイルと一致するときだけ)
2. 埋め込みのテキスト字幕 (subrip / ass / webvtt / mov_text など)
3. Whisper でその場で起こす

Whisper で全編を起こした結果は、ストレージのファイルなら `media_transcriptions` に指紋付きで書き戻します。
インデックスはそれを再利用します。添付の場合は、添付の隣に置きます。

文字起こしは AI-Router の `media_transcript` が行い、音声のサービスが長い録音を自分で区切って全編を起こします (長さの上限の設定は RAG-System にはありません)。

Whisper を動かすときは、インデックスのバッチと同じ GPU の規約に従います。

1. Whisper の行のグループに優先権を立て、インデックスを止める。
2. 調停役の表で Whisper の「使用」を取る。同じグループのほかのモデルが使われている間 (ほかの利用者のチャットの呼び出しなど) は、その呼び出しが終わるまで待つ。使われていないモデルは、チャットモデルも含めて降ろされる。
3. 起こし終わったら使用を返す。Whisper は載ったままで、次にグループで別のモデルが要るときに降ろされる。待っているチャットの呼び出しは Whisper の後ろに並ぶ。

降ろしたチャットモデルは次のステップで読み直されるので、数秒かかります。
実測では、RTX 2060 で 25 分の音声が約 54 秒でした。
待っている間は、実行中のツールカードに進捗 (`tool_progress` イベント) を出します。

### `video_frames`

動画のフレームを JPEG (長辺 1024) で取り出して、モデルに渡します。
画面にもフレームの一覧として出します。

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | 上の表のとおり |
| `timestamps` | No | 取り出す時刻の一覧 (秒数か `分:秒`) |
| `start` / `end` / `count` | No | 範囲を `count` 枚 (既定 4) に均等に分けて取る |
| `query` | No | 映っている内容で場面を探す (インデックス済みのストレージの動画だけ) |

- 1 回で取れる枚数は 6 枚まで (AI-Router の `video_frames`)。
- `query` は、その動画のキーフレームごとの SigLIP 2 ベクトルとクエリの cosine で場面を選ぶ。
  - 残すのは、スコアが「その動画の中央値の 2 倍 (ただし 0.06 以上)」か「0.12」の低い方以上の場面だけ。
  - どの場面も届かなければ「見つからない」と返す (エラーではない)。
- ビジョン対応のチャットモデルには、画像をそのままツール結果に添付する。
  - 非対応のモデル、または `AI_CHAT_DIRECT_IMAGE_INPUT=0` のときは、画像モデルで 1 枚ずつ説明文にする (最大 4 枚)。
- フレームは会話の添付ストアに置き、トレースには id と時刻だけを載せる (`run_code` の図と同じ)。
  - ストレージの動画のフレームをクリックすると、その時刻で動画ビューアが開く。

### チャットへの音声・動画の添付

画像・文書は data URL でリクエストに入れますが、音声・動画は別の経路を通ります (12 MB の上限に収まらないため)。

文書 (PDF・Office・OpenDocument・RTF) の添付は、サーバーが本文を取り出してそのターンの文に入れます (6,000 字まで。続きは `read_file` に `chat:<id>` を渡して読む)。取り出しは RAG のインデックスと同じで、変換器の別の uid で走ります (タイムアウトは `AI_DOCUMENT_PDFTOTEXT_TIMEOUT_SECONDS`・`AI_DOCUMENT_SOFFICE_TIMEOUT_SECONDS`)。取り出せなかったときは、そう書いた 1 行をモデルに渡します。

1. 入力欄に添付すると、`POST /api/fs/ai/chat/uploads` にストリームで送る
   (上限 `AI_CHAT_MEDIA_ATTACHMENT_MAX_BYTES`、既定 2 GiB)。
   ファイルは `<pool>/ai-chat-uploads/<uid>/<id>` に仮置きされる。
   1 人が同時に送れるのは 3 件、送信を待てるのは 24 件までで、超えると 429 を返す。
   チャットに置けるファイルの合計 (仮置きの録音・添付・AI が作ったもの) は `AI_CHAT_FILES_MAX_BYTES_PER_USER` (既定 20 GiB。0 で検査しない) までで、
   超える録音と添付は 507 で断る。リクエストに入れる添付は 32 件・合計 32 MiB まで (1 件 12 MiB)、超えると 413 を返す。
2. アップロードが済んだ時点で、サーバーが文字起こしを始める。
   入力欄のチップが `GET /api/fs/ai/chat/uploads/:id` を見て、「文字起こし中 → 文字起こし済み」を出す。
3. 送信すると、リクエストは `upload_id` だけを持つ。
   サーバーは文字起こしを待ち (吹き出しに「文字起こし中」を出す)、
   次の内容をユーザーメッセージに入れる。
   - 添付の概要と `attachment:<id>`
   - 文字起こし (6,000 字まで。それを超えたら冒頭と、続きの読み方)
4. ターンが始まると、ファイルは同じ id のまま会話 (`ai-chat-attachments/<session>/<id>`) に移る。
   吹き出しではプレーヤーで再生できる (添付の配信は Range 対応)。
5. 送られなかった仮置きは 24 時間を過ぎると消える (全ユーザーの分を 1 時間ごとに掃除するほか、同じユーザーの次のアップロードのときにも掃除する)。

メッセージを編集しても、音声・動画の添付は入力欄に戻りません。もう一度添付してください。

## 生成のツール

`generate_image`・`generate_music`・`generate_music_turbo`・`cover_music` は、定義を省くツールです。`output=file` (既定) は確認待ちで、承認すると利用者のジョブが走り、できたファイルを保存先のフォルダに入れます。`output=chat` は確認なしにその場で作り、会話の添付に置きます (あとで `save_chat_files`)。呼び出しはファイルができるまで終わりません。

音楽の 3 つ (yue2-music-backends-2026-10-29.md):

- 送り先のエンジンで道具が分かれます。`generate_music` は `music-gen` の行 (YuE2 単体の層など、`docs/ai-service-protocols.md` の取り決め)、`generate_music_turbo` と `cover_music` は `yue2-turbo` の行 (YuE2-Turbo)。それぞれのエンジンの死活 (と、AI-Router がそのエンジンを使えると答えていること) で出し分け、両方が出ているときはモデルが選びます。
- 欄はエンジンの能力 (`GET /api/ai/music`) で変わります。YuE2 では `duration` が無く (長さは歌詞の量で決まり、約 6 分まで)、`plan` (full・melody・off)・`score`・`score_path`・`based_on` があります。`only_score` (楽譜だけ) は単体だけ、`candidates` (2 本) は Turbo だけです。
- 結果には、作った楽譜 (`.abc`) の要約 (小節・調・拍子・テンポ・区切り・和音) と全文が入ります。楽譜の頭には、作ったときの要求 (`% rag-music ...`) が書かれます。
- 手直し: 楽譜を書き換えて `score` に入れ、`based_on` に元の `.abc` の path かチャット欄のファイルの id を渡します。省いた `tags`・`lyrics`・`seed` は元の記録から引き継ぎます。楽譜は送る前に方言の解析器で確かめ、読めなければ理由 (行・声部・小節) を返して送りません。カードと結果に元との違いが出ます。
- `score_path` は `.abc`・MusicXML (`.musicxml`・`.xml`・`.mxl`)・MIDI (`.mid`、`track` でトラックを選べる) を受け、旋律を方言の楽譜にして使います。`lyrics` を省くと、ファイルに歌詞があればそれを歌います。`plan: melody` で送る楽譜は和音の記号を外します。
- 歌詞を省く (か空にする) と、歌の無い曲です。YuE2 では、区切りの見出しだけの歌詞で楽譜を作り、歌の旋律を楽器へ移して作ります (ジョブは 2 回)。
- `cover_music` は `source` (音声か動画の path) の `start`〜`end` (約 6 分まで) を 24 kHz モノラルの FLAC にして YuE2-Turbo に送ります。歌詞は必須で、元の歌詞を使うなら先に `media_transcript` で聞き取ります。カードは元のファイルを uuid で固定します。

## ffmpeg のツール

ffmpeg のツールは、Web の変換と同じジョブ管理で保存済みメディアを変換し、結果をストレージへ保存します。

### `ffmpeg_convert`

保存済みメディアを指定形式へ変換します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `source` | 条件付き | 1件のストレージ抽象化 path |
| `sources` | 条件付き | 複数 path の配列 |
| `target_format` | 条件付き | 変換先形式 |
| `quality` | No | `high`、`medium`、`low` |
| `advanced` | 条件付き | 詳細モード。`container` (拡張子と同じ id)、`video`・`audio`・`subtitle` ごとの扱い (`{"mode": "keep" \| "copy" \| "drop" \| "encode", "encoder": "libx264"}`)、`crf`・`video_bitrate_kbps`・`width`・`height`・`fps`・`audio_bitrate_kbps`・`sample_rate`・`channels`・`all_tracks`・`exclude_streams`・`drop_metadata`・`start_seconds`・`end_seconds` |

`source` または `sources` のどちらかが必要です。`target_format` と `advanced` はどちらか一方です。
`advanced` は、画面の変換ダイアログの「詳細」と同じ型 (`services::user_jobs::conversion_advanced::AdvancedConversion`) です。コンテナとエンコーダはサーバーの ffmpeg にあるものだけを名前で受け、カードを出す前に確かめます。ジョブを始める前には、生成した短い入力で ffmpeg に組み合わせを書かせ、書けなければ ffmpeg の理由を返します (ffmpeg-advanced-conversion-mode-2026-10-23.md)。1 回で変換できるのは 20 件までです (security-review-2026-10-07.md SC-58)。
このツールは確認待ちの操作を作ります。呼び出しだけでは実行せず、`pending_operation` を返します。カードの概要には件数と変換先の形式を、「送る引数」には変換する全部の path を出します。前は 1 件目だけを出していて、承認すると残りも全部変換していました。

対応形式:

- `mp3`
- `wav`
- `flac`
- `mp4`
- `webm`
- `gif`
- `jpg`
- `png`
- `webp`

別名:

- `jpeg` は `jpg` として扱う

できること:

- 1 回の呼び出しで、複数の path をそれぞれ変換ジョブにできる
- path から内部 ID (`file_uuid`) への解決はツールの中で行う (モデルが渡すのは path だけ)
- Web の `/api/fs/jobs` と同じジョブの開始 (`services::user_jobs::start_job`) で、`save_to_storage=true` のジョブを作る
- モデルには変換元の path と変換先の形式だけを返し、`job_id` や状態確認の URL は画面が進捗の追跡に使う

## ツールとストレージの境界

ファイルに触れるツールは backend のプロセスの中で動き、Web の API の処理と同じ関数で path を解決し、権限を確かめ、書き込みます。
ツール専用のストレージの経路を持たないので、ACL や保存先の判断は、同じ操作を Web からしたときと一致します。

- path の解決: 仮想パスをルートから 1 段ずつ辿り、各段で `check_visible` を通す (`fs_helpers.rs` の `resolve_inode_by_path`)
- 書き込みの権限: `check_writable`。移動と削除は `authorize_unlink` (どちらも `api/util.rs`)
- 名前を外す・動かす操作: 確かめた ino を渡す `unlink_child_if`・`remove_empty_directory`・`rename_entry_if` (`common/metadata.rs`)。名前だけで外す `unlink_child`・`rename_entry` は呼ばない。認可と実行の間に名前が別の ino に替わると、確かめていないものを外すため (`common/metadata.rs` の試験が呼び手を検査する)
- 新しいファイルの保存 (`write_file` の新規作成・yt-dlp のダウンロード): アップロードと同じ `import_uploaded_file` (`api/upload.rs`)
- 削除: Web・WebDAV と同じ `delete_and_announce` (`api/files.rs`)
- 変換・高解像度化: Web の `/api/fs/jobs` と同じ `services::user_jobs::start_job`
- 写真検索: 写真画面と同じ統合検索 (`api/photos/search_unified.rs`)

## 生ログ

チャットメッセージの「詳細を表示」(モデルの生の出力・提示したツール定義・MCP の状態を JSON で出す開発用の表示) は 2026-10-28 に廃止しました。終わりの `metadata` イベントは、答えの出典 (`sources`)・提示したファイル (`presented_files`)・文脈の使用量 (`context_usage`) だけを運びます (chat-media-output-and-noise-2026-10-28.md)。

入力欄のゲージを描く `context` イベントは、段の終わり (返事に付いた使用量) のほかに、段の初めにも来ます (chat-ui-feedback-2026-10-29.md U2)。Anthropic は流れの最初の `message_start` で読んだ量を言うので、それをそのまま送ります (`StreamEvent::PromptRead` → `ReplySink::prompt_read`)。ほかの API は返事と一緒にしか言わないので、送る本体の大きさから推定して `estimated: true` を付けて送ります (`agent_step.rs` の `estimate_prompt`: 同じターンの前の段の数え方に合わせ、無ければ 3 バイトで 1 トークン、画像は 1 枚 1,000)。画面は推定を薄く描き、本当の値が来たら置き換えます。会話に記録する値は本当の値だけです。

ツールの実行結果は、メッセージのトレース (`tool_trace`) に入ります。モデルの応答そのものは、チャットのトレースログ (`log_chat_trace`、有効なときだけ) に残ります。

秘密を伏せる処理は、キーの名前だけで判断します。
モデルに渡すツール結果 (`prompt.rs`) と、トレースのツールカードに出す引数の要約 (`runtime.rs`) からは、名前に `token` / `secret` / `password` / `authorization` / `cookie` / `api_key` を含むキーを除きます。
MCP の状態を返すとき (`mcp_host_status`) は、設定の同じ種類の名前のキーの値を `[REDACTED]` に置き換えます (`mcp.rs`)。
値の中身から秘密を見分ける処理 (高エントロピーの文字列の検出など) はありません。

## 現在の注意点

- ファイル系のツールは backend のストレージ抽象化を通して読み書きします。各ストレージバックエンドで正しく動くかどうかは、そのストレージ抽象化の実装に依存します。
- `yt-dlp` と `ffmpeg` は保存前提です。保存しない使い方に切り替える有効化フラグ (真偽値) はありません。
- `yt-dlp` のダウンロード系のツールと `ffmpeg_convert` は `pending_operation` を返します。権限モードが `ask` なら、`pending_operation` が返ったところでエージェントループは続きを生成せず、ユーザーの確認を待ちます。
- `yt-dlp` は外部サイトへアクセスするため、運用時は URL 制限、サイズ制限、タイムアウト、ACL、監査ログを確認する必要があります。
- `ffmpeg_convert` は非同期ジョブを返します。ジョブの進捗はモデルがツールで確かめるのではなく、フロントエンドが backend の変換ジョブ API をポーリングしてユーザーに表示します。

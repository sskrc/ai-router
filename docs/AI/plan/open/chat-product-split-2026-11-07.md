# チャットを AI-Router から別のプロダクトに分ける (2026-11-07)

元の調査: [harness-placement-2026-11-07.md](../../research/open/harness-placement-2026-11-07.md)・[rag-system-remnants-2026-11-07.md](../../research/open/rag-system-remnants-2026-11-07.md) (§1 がチャットの側)。
AI-Router の側の名残は [ai-router-rag-remnants-2026-11-07.md](ai-router-rag-remnants-2026-11-07.md) が、Web 検索のサービスは [ai-router-web-search-2026-11-07.md](ai-router-web-search-2026-11-07.md) が持つ。
実行するエージェントへのプロンプト (サブエージェントへの分け方を含む): [ai-chat-split-prompts-2026-11-07.md](ai-chat-split-prompts-2026-11-07.md)。
前の方針: [ai-router-2026-11-01.md](../done/ai-router-2026-11-01.md)。この文書は、そのうち次を覆す。§1 の表 (AI-Router がハーネスを持つ)・§5 のトークンの方針の `tools` と `mcp_servers`・§7 (ターン API を AI-Router が出す)・段 F と D1 (チャットの部品と SDK を AI-Router が配る)。覆すのは置き場所だけで、§7 の呼び手のツールの仕組みは ai-chat に引き継ぐ (§1 の「アプリ固有のツール」)。

## 決めたこと (2026-11-07、利用者)

今の AI-Router は 2 つのことを約束している。少ない GPU を複数の呼び手で公平に分ける基盤と、アプリにチャットを組み込む機能である。使い手・変わる速さ・信頼の境界が違うので、プロダクトを分ける。**リポジトリとディレクトリも分ける** (同じ日の追記)。

| プロダクト | 約束 | 使い手 |
| --- | --- | --- |
| AI-Router | 互換 API で、少ない GPU を複数の呼び手に公平に分ける。エージェントは持たない | 運用者・互換のクライアントすべて |
| ai-chat (チャット) | ハーネスのサーバー・chat-ui・SDK。アプリはツールと会話の保存だけを出す。AI-Router にも外部 API にもつなげる | アプリの開発者 |
| RAG-System | ファイル共有。チャットは、それを組み込んだアプリの 1 つ | 利用者 |

チャットは RAG-System 専用ではなく、外のプロジェクトに組み込むためのものである。RAG-System は、AI を使うシステムの 1 つに過ぎない (同じ日の利用者の確認)。そこで、チャットのコード・文・型・試験は、特定のアプリを知らないことにする (§7)。

チャットのプロダクトの名前は **ai-chat** とする (§8)。この文書では、ai-chat のサーバーを「チャットサーバー」、ai-chat のリポジトリ (`sskrc/ai-chat`) を「チャットのリポジトリ」と呼ぶ。

## 1. 出来上がりの形

```
アプリのブラウザ ─ chat-ui
   │
アプリのサーバー ─ ツール・会話の保存 (SDK か Rust のクライアント)
   │  ターン API・呼び手のツール (形は今のまま)
   ▼
チャットサーバー ─ ハーネス・組み込みツール・MCP・短いトークン・チャットのファイル
   │  互換 API (/v1/messages) と拡張 3 つ・ジョブ・ファイル・文字起こし
   ▼
AI-Router ─ 互換 API・窓・ジョブ・埋め込み・AI サービス・GPU の割り振り
```

RAG-System は 2 か所につなぐ。チャットはチャットサーバーへ、インデックス・検索・ジョブは AI-Router へ。URL とトークンは 2 組になる。

| 今 AI-Router にあるもの | 行き先 |
| --- | --- |
| `harness` (ループ・確認待ち・ask_user・サブエージェント・tool_search・todo・run_code・http_request・searxng・MCP) | チャットサーバー |
| `router/src/turns` (ターン API・呼び手のツールの中継・`transcript_append`・つなぎ直し) | チャットサーバー |
| `turns/media.rs` (メディアの道具) | チャットサーバー。AI-Router の HTTP API (`/v1/audio/transcriptions`・`/v1/jobs`・`/v1/files`) を呼ぶ形にする |
| `turns/ytdlp.rs` (yt-dlp) | チャットサーバー |
| 生成の道具 `generate_image`・`generate_music`・`cover_music` (`turns/media.rs`) | チャットサーバー。**生成そのもの** (モデル・GPU・`/v1/images/generations`・`/v1/jobs` の music と cover) は AI-Router に残り、道具はそれを HTTP で呼ぶ |
| Web 検索の道具 `web_search` (`harness/src/searxng.rs`) | チャットサーバー。ただし検索そのものは AI-Router のサービス `search` (`POST /v1/search`) を呼ぶ。SearXNG は AI-Router のインストーラが入れる ([ai-router-web-search-2026-11-07.md](ai-router-web-search-2026-11-07.md))。結果の画像のサムネイルを外から取る処理 (`attach_thumbnails`) は ai-chat に残す。AI-Router を使わない構成のために、SearXNG の URL を直に渡す道 (`searxng_url`) も残す |
| 外部 MCP のサーバーの定義 (`[harness.mcp_servers]`) とつながり | チャットサーバー |
| 短いトークン (`session_tokens`) | チャットサーバー |
| トークンの方針の `tools`・`mcp_servers`・`skip_confirmation`・`session_tokens_per_user`・`cors_origins` | チャットサーバーのトークン |
| 設定の `[turns]`・`[harness]` | チャットサーバーの設定 |
| `/v1/capabilities` の `tools` | チャットサーバーの `/v1/capabilities` |
| `host-contract` (呼び手の取り決め)・`chat-ui`・`ai-router-sdk-ts`・`example-minimal-chat`・型の `turn`・`hostTools`・`chatTools` | チャットのリポジトリ |

AI-Router に残るもの:

- 互換 API・窓・ジョブ・埋め込み・AI サービス
- 仮置き (ジョブと文字起こしの入出力)
- トークン (モデル・サービス・外部 API・クラス・同時数・回数・仮置きの容量)
- 管理画面 (arbiter・bundles・endpoints・tokens)・ai-worker・インストーラ・`ui-kit`

組み込みツールは、MCP の形 (JSON-RPC) に作り直さない。11-01 の判断のままである (前の方針の §7: 差分のカード・ファイルの固定・進捗・GPU の確保が失われる)。チャットに移ってもこれは変わらない。生成と検索も、MCP でなく組み込みツールのまま移す。

古い形を残す互換の層は作らない。順番で切り替える。RAG-System が S3 でチャットサーバーへ移り、S4 で実機を確かめてから、A1 で AI-Router から消す。

### アプリ固有のツール (呼び手のツール)

ai-chat の中心は、組み込む先のアプリが**自分のツール**をチャットに渡せることである。仕組みは前の方針の §7 のまま引き継ぐ。この方針が変えるのは、それを動かす場所 (AI-Router からチャットサーバーへ) だけである。

**今ある仕組み (引き継ぐ):**

- アプリは、ターンごとにツールの定義 (`HostToolSpec`) を渡す。欄は `name`・`description`・`input_schema`・`approval` (`none`・`always`・`after_read`)・`reads` (呼ぶと「読んだ」ことになるか)・`preview` (カードの中身をアプリが作るか)・`defer` (定義を `tool_search` で後から読むか)・`display` (表示名)。利用者の権限に合わせて、ターンごとに違う組を渡してよい。
- チャットサーバーは、アプリが開いた流れ (SSE) に `host_tool_call` (`phase`: `preview` か `execute`) を出す。アプリは自分のサーバーでツールを動かし、結果を `POST /v1/turns/{id}/host-results` で返す。チャットサーバーからアプリへはつながないので、NAT の後ろのアプリでも動く。
- 確認の要るツールは、プレビュー → カード (`approval_required`) → 利用者の判断 (`decisions`) → 実行、と進む。カードの中身とその操作を固定する印 (`operation_ref`) は、アプリが作る。
- 結果 (`HostToolOutcome::Done`) は、モデルが読む文 (`content`)・画面の要約 (`summary`)・出典 (`sources`)・モデルに見せる画像 (`images`)・画面に渡す欄 (`data`)。
- 組み込みツールと同じ名前のツールを渡すと、ターンを断る。チャットのトークンの `tools` が絞るのは組み込みツールだけで、アプリのツールは、アプリが渡す定義で決まる。
- アプリのツールの結果を待つのは、既定で 10 分まで。
- アプリの指示 (`instructions`) で、モデルにアプリのことを伝える。

**アプリの側の道具:**

| 置き場 | 道具 |
| --- | --- |
| サーバーの SDK (TypeScript、今ある) | ツールの登録 (`HostTools`: `validate`・`preview`・`execute`)・手元の MCP サーバーの中継 (`McpHostTools`: ツール名の接頭辞・`readOnlyHint` から確認の要否・出すツールの絞り・時間の上限)・会話の保存・短いトークン・試験の模擬 |
| サーバーの SDK (Python、G7) | TypeScript と同じ口を全部 |
| chat-ui | アプリのカードの描き方 (`cardKinds`。無い種類は汎用のカード)・ツールの表示名と言語ごとの名前 (`tools`) |

**画面の中で動くツールは持たない。** ツールはアプリのサーバーで動く。サーバーを持たない画面だけのアプリは、組み込みツールだけを使う (短いトークンで直接つなぐ)。実行・確認・結果の記録をサーバー 1 か所に置き、トークンを画面に出さないためである (前の方針の §7 の判断のまま)。

**足りないもの (段 G7・G8・G9):**

- 画面に渡す口 (`ChatHost`、`apps/chat-ui/src/chatHost.ts`) が、RAG-System の形をしている。`FilePreview`・`PathPicker`・`PresentedFiles`・`PresentedThumbnailSync` (inode の番号 `inos`)・`BackLayer`・`openInExplorer`・`jobs` (転送のジョブ) が、どれも必須である。ファイル共有を持たないアプリは、これらを用意できない (G9)。
  - G9 の実装 ([chat-product-split-g9-2026-11-08.md](../../prs/chat-product-split-g9-2026-11-08.md)): アプリの部品は 7 つの任意の口 (`jobs`・`FilePreview`・`FileThumbnail`・`ThumbnailSync`・`showInApp`・`PlacePicker`・`BackLayer`) で、渡さなければ chat-ui はそれが要る操作を出さない。アプリのファイルはアプリの id の行 (`AppFile`: `id`・`name`・`kind`・`size`・`place`・`note`、アプリのほかの欄はそのまま返す) で指す。楽譜は chat-ui が abcjs で描く。**`PresentedFiles` は口にせず、chat-ui が描く** (方針の上の行は口にすると読めた): 口にすると、答えが指したファイルの描き方が、アプリのものと口の無いアプリのための chat-ui のものの 2 つになり、アプリの描き方はほかの口の有無で出す操作を決め直すことになる。並べ方は前から chat-ui にあり、アプリが持っていたのは縮小画像だけだったので、それを口 (`FileThumbnail`) にした。§7 の G9 の言い方 (プレビュー・場所の選択・一覧で開く・サムネイル・ジョブ) と同じ分け方になる。
- Python の SDK が無い (G7)。
- RAG-System でないアプリで、アプリのツールを通したことが無い (G8)。

### run_code (コードの実行)

`run_code` は、組み込みツール (`builtin:code`) としてチャットサーバーへ移る。事実は [code-sandbox-oss-2026-11-07.md](../../research/open/code-sandbox-oss-2026-11-07.md)。

**層を分けて考える。** `run_code` は 2 つの層でできている。ツールの層 (`harness/src/run_code.rs`) は、会話のファイルを入力にし、出てきた図とファイルを会話のファイルにし、トークンと利用者ごとの上限を守る。隔離の層 (`harness/src/code_sandbox.rs`) は、モデルが書いたコードを使い捨てのコンテナで動かす。

**OSS で置き換えるのは、隔離の層だけにする (利用者が 11-07 に許した)。** 調べた OSS (E2B・Daytona・microsandbox・OpenSandbox・llm-sandbox・Anthropic の sandbox-runtime・mcp-run-python・gVisor) は、どれも隔離と実行の層を出すものである。ツールの層 (会話のファイル・出力の取り込み・保存の確認・トークンごとの上限) を持つものは無い。ツールの層は ai-chat のものとして残す。

**隔離の層は、gVisor (`runsc`) をコンテナのランタイムにする。** 今の制限 (ネットワーク無し・読み取り専用・`nobody`・権限を全部落とす・資源の上限・大きさに上限のある作業場所) はそのまま残し、その下で、モデルのコードとホストのカーネルの間にユーザー空間のカーネルを挟む。今より隔離が強くなり、ツールの層も、入れ物のイメージ (`deploy/code-sandbox`) も変えずに済む。Apache-2.0 で Google が保守しており、既定の platform (systrap) は KVM を要らない。

ほかの候補を採らない理由:

| 候補 | 採らない理由 |
| --- | --- |
| E2B (自前で建てる) | Terraform・Nomad・Consul の群れが要る。1 台の機械には重すぎる |
| Daytona | 2026-06 から自前で建てられない |
| microsandbox | beta で、壊れる変更を予告している。KVM が要り、LXD のコンテナに `/dev/kvm` を渡す必要がある |
| OpenSandbox | 有力だが、サーバーをもう 1 つ置き、それが Docker を握る。利点 (状態を持つインタプリタ・多言語の SDK・Kubernetes) は ai-chat に要らない。1 台の機械での隔離の強さは、結局どのランタイムを選ぶかで決まる |
| llm-sandbox | Python のライブラリ。チャットサーバーは Rust である |
| sandbox-runtime (`srt`) | research preview。ホストのファイルの木の上でプロセスを絞るもので、イメージが無い |
| mcp-run-python | アーカイブ済みで、2026 年の CVE 2 件に直しが無い |

**状態を持つインタプリタ (変数が呼び出しをまたいで残る形) は採らない。** チャットサーバーは、会話ごとの長く続く状態を持たない (§4)。カーネルを持ち続けると、小さな機械のメモリを会話の数だけ使う。呼び出しをまたいで残すものは、今どおり会話のファイルで渡す。複数の機械で動かすことになったら、OpenSandbox をもう一度見る。

**docker の socket は、チャットサーバーに渡さない。** socket に触れることは、root と同じ力を持つことである。そこで、入れ物を起こすのは小さな仲立ちにする。仲立ちは、決まった制限で決まったイメージを動かす要求だけを受ける。変換の仲立ち (`convert_broker`: systemd のソケットで起こす、決まった形の要求だけを受ける) と同じ形にする。チャットサーバーのユニットは、`docker` のグループに入らない。

**RAG-System のときからの抜けを 2 つ埋める。**

- 入力: RAG-System のときは、利用者の置き場のファイルをパスで渡せた。今は会話のファイル (`chat:<id>`) しか読めない。そこで、アプリのツールが結果としてファイルを会話に渡す口を足す (G11)。アプリは、自分の置き場のファイルを、アクセス権を確かめてから会話のファイルにする。そうすれば `run_code` もメディアの道具も、それを `chat:<id>` で読める。パスの解決を ai-chat に持ち込まないので、どのアプリでも同じ形で使える。
- 出力の保存: 出力は会話のファイルとして返る。アプリの置き場への保存は、アプリのツール (RAG-System の `save_chat_files`) か画面の操作で、アプリが確認を経て行う。今の形のままでよい。

## 2. チャットサーバーが AI-Router を呼ぶ形

**公開の API だけを使う。** チャットのクレートが AI-Router の側から読むのは、`ai-contract`・`ai-router-client`・`llm-wire` (§6) だけである。`ai-router` のクレートにも、`rag-core` の順番待ちの部品 (`arbiter`・`llm_slots`・`row_choice`・`gpu_group`・`ai_service_client`・`ai_backends`) にも頼らない。番人の試験で守る (C2)。中の部品を直に使うと、公開の API に要るものが欠けていても気づかない (調査 §3)。チャットサーバーが互換 API の最初の呼び手になれば、欠けはすぐに見える。

**LLM は Anthropic Messages の形 (`POST /v1/messages`) で呼ぶ。** 思考の署名・ツールの呼び出し・画像を、落とさずに運べる形だからである。行の形への書き換えは AI-Router がする。

**つなぎ先は「接続」の表に持つ。** チャットサーバーは `llm-wire` の `LlmClient` (OpenAI 互換と Anthropic の口) を使う。AI-Router も接続の 1 つで、Anthropic の形に下の拡張を足したもの。外部 API を直につなぐ接続も置ける。GPU を持たないアプリにもチャットを出すためである。

**互換 API に拡張を 3 つ足す (段 R)。**

| 拡張 | 中身 | 今ハーネスが中で使っているもの |
| --- | --- | --- |
| 利用者ごとの公平さ | 見出し `X-AI-End-User`。OpenAI の `user` と Anthropic の `metadata.user_id` も同じに読む。枠はトークンの間で順に回し、トークンの中では利用者の間で順に回す。トークンの取り分を分けるだけなので、名乗りを信じても、ほかのトークンには響かない | `slot_user(uid)` (`harness/src/llm_calls.rs:232`) |
| 行の指定 | 応答の見出し `X-AI-Row` (答えた行) と、要求の見出し `X-AI-Prefer-Row`。指定の行が空いていて生きていればその行、そうでなければ束の別の行。行が替わったら、AI-Router が前の思考を外す | `choose_member(…, previous)` (`llm_calls.rs:40`) |
| 待ちの知らせ | 要求に `X-AI-Wait-Events: 1` があるときだけ、流れの最初の中身の前に出来事 `ai_router_wait` (`ahead`) を出す。標準の SDK を壊さないよう、既定では出さない | `slot_wait` (`llm_calls.rs:241`) |

実装で決めたこと (R1〜R3、[chat-product-split-r-2026-11-07.md](../../prs/chat-product-split-r-2026-11-07.md)): 待ちの知らせには、枠を得たときの終わり (`done`) も足した (ハーネスが枠を得ると `inference` に戻すのに当たる)。OpenAI の形では名前の付いた出来事が SDK を壊すので、SSE のコメント行にした。利用者の名は、見出し・本文の欄・ターン API・短いトークンの全部で 1 つの決まり (`tokens::end_user_name`: 前後の空白を除いて 1〜256 文字・制御文字なし・`/` は使える) で、短いトークンでは短いトークンの利用者に決まる。本文の欄 (`user`・`metadata.user_id`) の使えない値は、断らずに名乗り無しとして読む。束の前の行の覚えは、トークンごとに 1,024 件まで (超えたらそのトークンの中の古いものから忘れる)。

**列の席は行ごと。** R1 の公平さは、行の枠を待つ列の中の順番にだけ効く。列に入れるかの上限 `MAX_WAITING_PER_ROW` (32) は行ごとで、トークンごとではない。同時数を高くしたチャットサーバーのトークンが席を埋めると、ほかのトークンは `429 queue_full` になる。C2 で、チャットサーバーに結び付ける AI-Router のトークンの同時数 (`concurrency`) と合わせて見る。

**サブエージェントに渡す行**は、`GET /v1/models` と `/v1/capabilities` (行の能力と死活) から選ぶ。足りない欄があれば R4 で足す。行のサーバーの答え (窓・画像・思考・ツールの呼び出し) は R5 で足す。R4 では、束が公開 API の行を含むか (`external`) を足した。R5 では、`/v1/models`・`/v1/capabilities` が、死活の巡回が聞いた行のサーバーの答え (窓・画像・思考と深さ・ツールの呼び出し) を、呼び出しと同じ欄ごとの決まり (`LlmClient::abilities_of`) で表の値と合わせて出すようにした ([chat-product-split-r5-2026-11-07.md](../../prs/chat-product-split-r5-2026-11-07.md))。無い欄は分からない (Anthropic と公開の OpenAI 互換の行は、ツールを呼べるかを言わない)。互換 API の画像の関門も同じ値を読む。同じ公開 API の行を示す不透明な印 (SR-45 の「親と同じ公開 API の行にだけ子を渡す」) は、R5 に入れない。それまでチャットサーバーは、公開 API の子を親と同じ行 (か束) に限る。サブエージェントを別の公開 API のモデルに任せたくなったら足す。

**メディアの道具**は、今も HTTP API と同じ道を通っている (`turns/media.rs` の冒頭)。それを `ai-router-client` の呼び出しに替える。**`web_search`** も、AI-Router の `/v1/search` を呼ぶ形にする。

**AI-Router のどのトークンで呼ぶか。** チャットのトークンごとに、運用者が AI-Router のトークンを 1 つ結び付ける。こうすると、AI-Router の方針 (使えるモデル・外部 API・クラス・同時数) がアプリごとに効く。利用者は `X-AI-End-User` で分かる。

**C1 で残した C2 の条件** ([chat-product-split-c1-2026-11-07.md](../../prs/chat-product-split-c1-2026-11-07.md))。C1 は、結び付けた AI-Router のトークンで capabilities を読み、互換 API の OpenAI の形を指す行を 1 本作ってハーネスに渡す (§6 の「実装で決めたこと (C1)」)。そのレビューで見つかり、C2 で塞ぐもの。各項目の【】は C2a ([chat-product-split-c2a-2026-11-08.md](../../prs/chat-product-split-c2a-2026-11-08.md)) でどうしたか:

- **束の行が替わったら確認を求め直す (SE-33)。** 束の名前が行の id になっているので、ハーネスの `card_row_id` と `runs_on_named_row` が常に通る。AI-Router が続きの呼び出しを束の別の行 (公開 API の行も含み得る) に回しても、承認した読み取りの結果がそこへ渡る。`X-AI-Row`・`X-AI-Prefer-Row` を使って、行が替わったら確認を求め直すか、行を固定して塞ぐ。【塞いだ。`X-AI-Prefer-Row` は行を固定しない (枠が空いていなければ束の別の行) ので、固定は行を名前で呼ぶこと。行は「接続 + 名前」の 1 つの値 (`ModelRow::key`、`router/gemma`) で名指し、カード・承認の覚え・委任のカードはこの値だけで比べる (別の接続の同じ名前の行に渡らない。前の名前だけの書き方のカードは読めないので結果を渡さない)。カードが名指す行 (`TurnModels::served`) は、行はその行、運用者のネットワークの中だけの束 (`external` が偽) は束、公開 API の行を含みうる束は答えた行 (`X-AI-Row`)。答えた行が分からない (`X-AI-Row` が無い) ときは、行の値になりえない印 (`<接続>:unanswered`) で、続きのターンはどこにも移らず結果を渡さない。続きのターンは名指した行に移る (`follow_on`。トークンが名前で呼べる行なら名前で呼び、`X-AI-Prefer-Row` も送る。公開 API の行を含みうる束には移らない)。移れなければ結果を渡さない (もう一度頼むよう伝える)。公開 API の行を含みうる束では、トークンが名前で呼べる行が答えたら、ターンをその行に固定する。C2a の残り (トークンが束しか呼べず、束が公開 API の行を含むとき、ターンの中の続きのステップは束の別の行に回りうる) は C2b で狭めた ([chat-product-split-c2b-2026-11-08.md](../../prs/chat-product-split-c2b-2026-11-08.md)): 固定できないターンでは「常に許可」を読み取りに効かせず、確認の要る読み取り (組み込みとアプリの読むツール) はカードにせず断る (押しても結果を渡せないため)。固定したターンの子は固定した行より広い束に委任しない。残る道は、運用者とアプリが選んだ 2 つだけ: `approval_mode: full` (どの行にも向けた全部の許可) と、`confirm_reads` を切った接続 (読み取りを確認しない)。運用者が束の行をトークンの `models` に挙げると、ターンを固定でき読み取りも使える】
- **トークンごとの同時数。** AI-Router の `turns` は、ターンの間ずっとトークンとクラスごとの `Permit` を持ち、多すぎれば始めに `429 too_many_running` で断れた。C1 にはそれが無い。結び付けた AI-Router のトークンの `concurrency` は互換 API の呼び出しごとに効くので、同じアプリの 5 つ目のターンが途中で 429 で失敗し、1 つのアプリが `max_running` を全部取れる。チャットのトークンの欄として同時数を持つ。【塞いだ。チャットのトークンの `concurrency` (ターンの数、既定 4) を超えるターンは始めに `429 too_many_running`。ターンの間ずっと席を持つ (`Turns::admit`)。途中の 429 は、結び付けた AI-Router のトークンごと・受けるクラスごとに、AI-Router の `concurrency` の数の席を持ち、呼び出しが席を待つことで、このチャットサーバーの中では起きなくした (サブエージェントで 1 つのターンが同時に呼ぶ分も、同じ AI-Router のトークンを結び付けた別のチャットのトークンの分も数える。席を待つ間に止めたターンは何も送らない)。残り: 同じ AI-Router のトークンをチャットサーバーの外でも使うと、AI-Router の数はそちらとも分けるので、途中の 429 はありうる】
- **クラスと答えた行。** `turn_started.class` は要求の `priority` か `interactive` のままで、AI-Router へ送っていない (効くのは結び付けたトークンの `default_class`)。`turn_started.row`・`turn_end.row` は答えた行でなく要求の名前で、SDK の `row_id` と RAG-System の `FsHost` が保存している。`X-AI-Row` から答えた行を埋め、`X-AI-Priority` を送る。【`X-AI-Priority` を送り、`turn_end.row` は最後に答えた行 (`X-AI-Row`)。`turn_started.row` は、ターンが動くと分かっている行 (固定した行・カードの行、無ければ束の名前): `turn_started` は最初の呼び出しより前に出るため (遅らせると、モデルの読み込みの間に画面が何も出せず、続きのターンでは呼び手のツールの呼び出しが先に来る)。残した: SDK は `turn_started.row` だけを `row_id` に保存する。`turn_end.row` で書き直すのは P2、RAG-System の `FsHost` は S3】
- **互換 API の拡張と形。**
  - `X-AI-End-User` (または `user`・`metadata.user_id`) を送る。チャットの `end_user_name` は ASCII でない名前も受けるが、R1 の見出しは ASCII だけ。本文の `metadata.user_id` で送るか、決まりを揃える (長さ 256・trim・制御文字なしは同じ)。【塞いだ。本文の `metadata.user_id` だけで送る (見出しは送らない)。決まりは同じなので、チャットが受けた名は AI-Router でも名として読まれる】
  - `X-AI-Wait-Events` を使う。今は、ハーネスの `status` が AI-Router の順番待ちを映さない。【塞いだ。`ai_router_wait` を `status` の `slot_wait` (`ahead`) と `inference` にする】
  - Anthropic の形にして、思考の署名を運ぶ。OpenAI の形の要求では、AI-Router が `thinking_blocks` を読まない。【塞いだ。`llm-wire` の Anthropic の口 (本文・変換・読み手・`bind_blocks`) を使い、思考は答えた行に結び付けて返す。`max_tokens` は送らない】
  - 読み取りの確認 (`confirm_reads`、SR-25) を接続ごとに持つ。C1 は、AI-Router を使うこと自体を「別の所へ出す」と見なして、いつも確認を求める。【塞いだ。`[[connections]] confirm_reads`。既定は AI-Router が確認する、外部 API が確認しない】
  - `/props` への GET をやめる (AI-Router は 404 で答える)。【塞いだ。AI-Router の行の窓・画像は capabilities の値で、行のサーバーに尋ねない】
  - サブエージェント (`task`) を出す。行が 1 つなので出ない。R5 と `/v1/models` から選ぶ。【塞いだ。ターンの行は接続の行と束の全部 (capabilities の `rows`・`bundles`。死活とツールを呼べるかで絞る)。公開 API の行・束は親と同じものだけ】
  - つながらないときの誤りの文から URL を外す。`llm-wire` の誤りの文 (`llm.rs` の `openai-compatible chat request failed for {model}: {error}`) が reqwest の誤りの URL を含み、AI-Router の URL がアプリに届く。`llm-wire` の側の直しと合わせる。【塞いだ。AI-Router への呼び出しは誤りの文を自分で作り (コードだけ、アドレスなし)、外部 API の `llm-wire` の文はループの `shown_error` が URL を外す (前から)。アプリに届かないことを試験で見る。`llm-wire` の側は変えていない】

## 3. トークンと方針

| 欄 | 置き場所 |
| --- | --- |
| `models`・`services`・`external_providers`・`default_class`・`max_class`・`concurrency` | AI-Router |
| `tools`・`mcp_servers`・`skip_confirmation`・`session_tokens_per_user`・`cors_origins` | チャットサーバー |
| `connections` (新しく作る。使ってよい接続。外部 API を直につなぐ接続は利用者のデータが外に出るので、既定では許さない) | チャットサーバー |
| `rate_per_minute`・`files_bytes`・`files_ttl_seconds`・`admin` | 両方 (それぞれ自分のもの) |
| 結び付ける AI-Router のトークン | チャットサーバー (秘密) |

- 短いトークンは、チャットサーバーが出す。今の AI-Router の短いトークンを使うのは、RAG-System のターンだけである (RAG-System の `apps/backend-rs/src/ai_chat/router_turn.rs:87`)。RAG-System が移ったあと、A1 で AI-Router から消す。
- `cors_origins` を AI-Router から消すのは、AI-Router に直接つなぐ画面がほかに無いことを確かめてから (A1)。
- RS-2 (確認の省略を禁じる手段が無い) の直しの `skip_confirmation` も、チャットのトークンへ移る。
- AI-Router の `external_providers` が止めるのは、AI-Router の外部 API の行だけである。チャットサーバーが外部 API を直につなぐ道は、チャットのトークンの `connections` が止める。

### 組み込みツールの有効と無効

組み込む先のアプリは、どの組み込みツールを使うかを自分で決められる。仕組みは今の AI-Router の実装 (`router/src/turns/settings.rs` の `TurnPolicy`・`router/src/policy.rs` の `ToolPolicy`) にあり、そのままチャットサーバーへ移す。RAG-System も、管理者の設定 `ai_tool_policy` から、ターンごとの `builtin` を組み立てて使っている (RAG-System の `apps/backend-rs/src/ai_chat/router_turn.rs` の `builtin_of`)。

絞る段は 4 つある。下の段は、上の段が許した中でだけ狭める。広げることはできない。

| 段 | 決める人 | 置き場 | 中身 |
| --- | --- | --- | --- |
| 1. 機械 | 運用者 | チャットサーバーの設定 | その機械に有るか。`web_search` は、運用者のスイッチ (`[harness] web_search`) が最上位で、切ればどの道も無い。入っていれば、`searxng_url` を書いた機械はいつもその SearXNG を直に呼び (AI-Router を使わない構成のため)、書いていなければ結び付けた AI-Router のトークンが `search` を使えて死活が上のときだけ出して `/v1/search` を通す (C3)・`[turns] code_sandbox` (`run_code`)・`[turns] yt_dlp` (`yt_dlp_*`)・`http_allow_hosts` (`http_request`)・MCP のサーバーの定義と `allowTools`・`denyTools`。生成とメディアの道具は、結び付けた AI-Router のトークンがそのサービスを使えて、死活が上のときだけ出す |
| 2. アプリ | 運用者 (アプリごと) | チャットのトークンの `tools`・`mcp_servers` | 提供元ごとの on/off と、ツールごとの off。**書いていない提供元は off** なので、作ったばかりのトークンは組み込みツールを 1 つも使えない |
| 3. 利用者 | アプリのサーバー | 短いトークンの `narrow.tools`・`narrow.mcp_servers` | 利用者ごとに、さらに狭める |
| 4. ターン | アプリのサーバー | ターンの要求の `builtin` (TypeScript の SDK は `TurnExtras.builtin`、Python の SDK も同じ欄) | 提供元 (`builtin:web`・`mcp:<サーバー>`) か、ツールの名前の一覧。ツールの名前だけを挙げると、その提供元のほかのツールは出ない。知らない名前は `invalid_builtin` で断る |

提供元と、その下の組み込みツール (今の `ai-types` の `chatTools` の表から):

| 提供元 | 組み込みツール |
| --- | --- |
| `builtin:web` | `web_search`・`http_request`・`yt_dlp_search`・`yt_dlp_info`・`yt_dlp_download`・`yt_dlp_download_search` |
| `builtin:media` | `media_transcript`・`video_frames`・`ffmpeg_convert`・`image_upscale`・`separate_audio`・`view_image` (C3 で AI-Router の `turns/media.rs` から写した。画像の写しを作る子が来る I1 まで出ない) |
| `builtin:generate` | `generate_image`・`generate_music`・`generate_music_turbo`・`cover_music`・`create_simulation` |
| `builtin:code` | `run_code` |
| `builtin:agent` | `task`・`todo_write`・`ask_user`・`tool_search` |
| `mcp:<サーバー>` | そのサーバーのツール |

- 今の一覧 (`ai-contract` の `ToolProvider`・`router/src/policy.rs` の `BUILTIN_PROVIDERS`) には、`builtin:files`・`builtin:photos` もある。これは RAG-System のファイルと写真のツールの分類で、その下に組み込みツールは無い (RAG-System のツールは呼び手のツールである)。チャットの一覧から消し、RAG-System は自分のツールの分類を自分のコードに持つ (G10)。
- アプリのツール (呼び手のツール) は、この 4 段の外にある。アプリが渡すかどうかで決まる (§1 の「アプリ固有のツール」)。
- アプリと chat-ui は、効いている組を `/v1/capabilities` の `tools` (`providers`・`off`・`names`) で知る。トークンでも短いトークンでも、狭めた後の組を返す (C6)。chat-ui の「できること」の一覧も、これから組み立てる (G1)。
- 方針の型 (`ToolProvider`・`ToolPolicy`) は、今は `ai-contract` にある。組み込みツールはチャットのものなので、チャットの側 (`ai-host-contract`) へ移す (C2)。

実装で決めたこと (C2b、[chat-product-split-c2b-2026-11-08.md](../../prs/chat-product-split-c2b-2026-11-08.md)):

- **型の置き場。** チャットは `ai-host-contract` の `tool_policy` だけを読む (番人 `the_chat_reads_the_tool_policy_of_its_own_contract`)。中身は、提供元 `ToolProvider` (`builtin:media`・`web`・`generate`・`code`・`agent` の 5 つ。初めから `files`・`photos` を持たない: G10)・ループが読む方針 `ToolPolicy` (`ai-contract` から写した。書いていないものは on)・トークンの `tools` の形 `ToolGrant` (AI-Router の `router/src/policy.rs` の `ToolPolicy` に当たる。書いていない組み込みの提供元は off)・段 2〜3 の持ち物 `ToolAccess` (`tools` と `mcp_servers`)・段 3 の `ToolAccess::narrow`・段 4 の `TurnTools` (`builtin` で切り、ループの `ToolPolicy` を作る。知らない名前は `unknown_entries`)。AI-Router の `ToolPolicy` が 2 つの読み方 (トークンとループ) で同じ名前だったので、チャットではトークンの形を `ToolGrant` と呼び分けた。`ai-contract` の元の型は、AI-Router の router・凍結の写し・管理画面・RAG-System が読むので A1 まで残り、2 つが並ぶ。
- **段 1 (機械)。** 今あるスイッチ (`code_sandbox`・`http_request`・`searxng_url`・MCP のサーバーの定義と `allowTools`・`denyTools`) はハーネスの行の `Switch` と MCP の層のまま。AI-Router のサービスを呼ぶ道具には、ハーネスの `Reachability::router_service` (既定は「分からない」) と `router_offers` を足した。分からなければ出さない。チャットサーバーの `ChatReach` は、C3 から、ターンの初めに読んだ AI-Router の `capabilities` で答える (それまでは答えず、AI-Router の道具は出なかった。巡回で持つ形は C6)。`web_search` の Switch に AI-Router の `search` を足したのも C3 (呼び出しを `/v1/search` に替えるのと同時に)。
- **段 3 (利用者)。** `narrow.tools` はトークンの `tools` と同じ形 (書いていない組み込みの提供元は off)、`narrow.mcp_servers` はトークンの一覧の部分。両方が持つものだけが残る。トークンが持たないもの (提供元・サーバー・トークンが off にしたツール) を on にする要求は、狭めたとも読まずに `Widens(欄)` で断る (C5 が `400 narrowing_widens` にする)。
- **段 4 (ターン)。** 知らない名前は、提供元の形でないもの (`builtin:files`・`builtin:photos`・`mcp:` だけ)・表に無いツール・`mcp__<サーバー>__<ツール>` の形でないもの。`mcp:<サーバー>` はこの機械に無いサーバーでも形で知っている名前とした (AI-Router と同じ。運用者がサーバーを外しても、アプリのターンが断られない)。
- **アプリのツールの `provider`。** chat-ui の `ChatHostTool` (アプリが自分のツールに付ける表示) は `ChatToolInfo` の `provider` を要していた。組み込みの提供元しか書けず、アプリのツールは 4 段の外なので、`provider` を消した (`Omit<ChatToolInfo, 'provider'>`。chat-ui は `class`・`job` だけを読む)。G9 で `ChatHost` を任意の口にするとき、ここは済んだものとして扱う。
- **MCP のツールの名前だけの指定。** 名前の中のサーバーの部分 (`mcp__<安全名>__…`) は設定の名前の安全な形で、2 つのサーバーが同じ形になりうる (`server` と `メール`)。そこで名前からは読まず、機械の MCP の層の名前の表 (`McpHost::tool_of`。公開名 → 設定名、表に無ければ安全名が 1 つのサーバーに決まるときだけそのサーバー) で読む。host-contract は MCP の層を知らないので、口は `McpToolNames` (サーバーは表を作って渡す)。どのサーバーとも決まらない名前は出さず、どのサーバーにも無い名前は `invalid_builtin`。
- **読み取りが使えない構成。** 固定できない公開 API の束では、確認の要る読み取りをカードにせず、運用者ができること (束の行をトークンの `models` に挙げる・`confirm_reads` を切る) を書いた道具の誤りで断る (`UNHELD_READ`)。押しても結果を渡せないカードを出さないため。
- **アプリの読むツールの「常に許可」の鍵は行を含む** (`host_read:<行>:<アプリ>:<鍵>`、SD-73 と同じ)。読まないツールの鍵はアプリの操作で、行によらない (`host:<アプリ>:<鍵>`) まま。chat-ui は `host_read:` を行の鍵として会話とモデルの間だけ送る。

実装で決めたこと (C3、[chat-product-split-c3-2026-11-08.md](../../prs/chat-product-split-c3-2026-11-08.md)):

- **`web_search` の段 1。** 運用者のスイッチ `[harness] web_search` と、機械の SearXNG の URL (`searxng_url`) は別の値で、スイッチが上: 切れば、URL があっても AI-Router の `search` を使えても出さず、呼ばれても動かない。入っていれば、`searxng_url` を書いた機械はいつもその SearXNG を直に呼び、書いていなければ AI-Router の `/v1/search` (結び付けた AI-Router のトークンが `search` を使えて答えるとき)。
- **サーバー自身の道具の段 1。** 行の `Switch` (`router_offers(ServiceKind)`) と、機械の残り (曲のエンジン・AI-Router の仮置きの量・`[turns] yt_dlp`・画像の写しを作る子・持ち主の量・ffmpeg と yt-dlp を封じ込めて動かせること (サーバーが root)) を、出すときと呼ぶとき (クリックしたカードも) に確かめる。
- **作る道具はカードにしない** (AI-Router の決めのまま。トークンの方針・同時数・量で縛る)。種類は Bookkeeping で、画面の型の `class` は `outbound` から `bookkeeping` に替わった (`job` は同じ)。ハーネスの「`job` があれば Outbound」は、ハーネスの行 (`tool_spec.rs` の `the_shown_arguments_are_in_the_schema`) だけの決めで、サーバー自身の道具の行には当てない。

実装で決めたこと (C5、[chat-product-split-c5-2026-11-08.md](../../prs/chat-product-split-c5-2026-11-08.md)):

- **段 3 の形。** `narrow.tools` は C2b のとおり `ToolGrant` (トークンの `tools` と同じ形)。AI-Router の提供元の一覧 (`["builtin:web"]`) は読まない。狭めるのは `ToolAccess::narrow` の 1 つで、広げる要求は短いトークンを作らずに `400 narrowing_widens`。要求のたびに、そのときのトークンの方針で狭め直し、トークンが狭められて広げる形になった短いトークンは断る。
- **狭める欄。** `connections`・`tools`・`mcp_servers`・`skip_confirmation` (書かなければ `false`)・`files_bytes` (利用者の量。トークンが 1 人に許す量以下)・`files_ttl_seconds`・`cors_origins`・`concurrency_per_user`。トークンの `rate_per_minute`・`concurrency` は狭めず、短いトークンのターンは元のトークンの数に入る。1 人の利用者のターンの同時数は、トークンの方針の `concurrency_per_user` (既定 2、`concurrency` 以下) で、短いトークンのターンもアプリのトークンが利用者を名指すターンも数える (利用者ごとの 1 分の数は足していない。V1)。
- **利用者。** 短いトークンの要求は署名の中の利用者のもの。`X-AI-End-User`・ターンの `end_user` は、書かないか同じなら通し、別の利用者なら `403 end_user_mismatch` (`TokenRecord::end_user_for` の 1 か所)。

実装で決めたこと (C6、[chat-product-split-c6-2026-11-08.md](../../prs/chat-product-split-c6-2026-11-08.md)):

- **答えの形。** AI-Router の `/v1/capabilities` に倣い (`token`・`rows`・`services`・`tools` の `providers`・`off`・`names`・`mcp_servers`)、チャットの欄だけを持つ (`ai_host_contract::capabilities`、TypeScript は `@sskrc/chat-types/capabilities`)。`server` (`ai-chat` と版)・`router` (AI-Router を使うトークンだけ、巡回が聞いた状態)・`connections` (接続の状態)・`rows` (接続の順に「接続/名前」の行と束、窓・画像・思考・ツール・死活)・`services` (トークンの道具が呼ぶ AI-Router のサービスだけ)。短いトークンには `short` (`end_user`・`expires_at`) を付け、元のトークンの `id`・`name`・署名は出さない。URL・鍵・結び付けた AI-Router のトークンとその指紋・上流のモデルの名前・ほかのトークンの設定は出さない。上限の 1 つのファイルは `max_file_bytes` (バイト。同じ `token` の `files_bytes` と同じ単位)。
- **`tools`。** 4 段の 3 つ (機械・アプリ・利用者) の後で、ターンと同じ部品で作る (`settings::steps_policy`・`offered_tools`・`ChatMedia::offered`・MCP の最後の一覧)。ターンの `builtin` は外。
- **巡回。** ターンの初め・`/v1/capabilities`・道具の出し分けは、巡回 (`server/src/liveness.rs`) が最後に聞いたものを読むだけで、AI-Router にも外部 API にも聞かない (AI-Router に `capabilities` を聞くのは巡回の 1 か所。番人 `ai_routers_capabilities_are_asked_by_the_round_alone`)。`[router] poll_seconds` (既定 15、1〜3600) ごとに、AI-Router を使いうるトークンに結び付けた AI-Router のトークンのうち、要求が一度でも読んだものを聞き (使われていない結び付けと外部 API だけのトークンは聞かない)、答えはその AI-Router のトークンの指紋ごとに持つ。`[router] stale_seconds` (既定 45) の間聞けなければ「分からない」。**まだ聞いていない・分からない・AI-Router がまだ調べていない (`unknown`) ものは出さない** (C3 は「まだ聞いていない」を出す側にしていた)。まだ聞いていない結び付けを要求が読むと巡回を起こし、ターンだけはその答えを 2 秒まで待つ (席を取る前。来なければ `503`、1 分の数には数えない)。**AI-Router の足止め (送り元のアドレスごとに 1 分 30 の断り、RS-13) を招かないよう、巡回が断られる数はどの 1 分でも 5 まで** (前に聞けた結び付けに 2 を残す)。断られた結び付けは巡回から外し、待ち (60 秒から倍々で 1 時間まで) の後に要求が読んだときだけ聞き直す。1 回の巡回は、前に聞いてから長い順に 256 まで、鮮度の半分を超えない。外部 API の接続は**別の周期**で、その鍵でモデルの一覧の道と能力を (モデルを一度に、接続ごとに 8 秒まで) 尋ねる (結果は答えだけで、ターンは止めない)。
- **`/v1/models` は作らない。** チャットサーバーは互換 API をアプリに出さないので、その一覧の形は要らない。ターンの `model` に書けるものは `rows` が言う。

## 4. データの持ち主

**原則: 会話の正本は、アプリだけが持つ。** チャットサーバーと AI-Router が持つのは、設定と、処理の途中のもの (期限つき) だけである。どちらが落ちても、会話は失われない。

| データ | 持ち主 | 残る期間 |
| --- | --- | --- |
| 会話 (メッセージ・`transcript_append`・思考の署名) | アプリ | アプリが決める。チャットサーバーも AI-Router も保存しない |
| 添付の元のファイル・生成物を保存した先 (RAG-System の「フォルダに保存」など) | アプリ | アプリが決める |
| チャットのファイル (添付の写し・道具が作ったもの・`chat:<id>`) | チャットサーバー | 期限つきの仮置き。容量と期限はチャットのトークン (と利用者) ごと |
| 確認待ちのカード | チャットサーバー (DB) | カードの期限まで |
| 走っているターンと、その出来事の記録 | チャットサーバー (メモリ) | ターンが終わってから 10 分 (`turns::RETAIN`) |
| ターンの記録 (trace) | チャットサーバー | 設定で決める (RS-22) |
| run_code の作業場所 | チャットサーバー (使い捨ての入れ物と、1 回の実行だけの tmpfs) | 1 回の実行の間だけ。残るのは、出力を写したチャットのファイルだけ |
| MCP のサーバーの定義とつながり | チャットサーバー (設定) | 設定にある間 |
| チャットのトークン・方針・結び付けた AI-Router のトークン | チャットサーバー (DB) | 取り消すまで |
| ジョブと文字起こしの入出力 (仮置き) | AI-Router | チャットサーバーが結果を写したら消す。消し損ねても期限で消える |
| 中身から作ったものの覚え | 作った側。文字起こしは AI-Router、LLM が作った説明はチャットサーバー | それぞれの仮置きの期限 |
| AI-Router のトークン・方針・エンドポイントの表・束 | AI-Router (DB) | 取り消すまで |
| 載っているモデル・順番待ち・GPU の状態 | AI-Router (メモリ) | 動いている間 |

- 外に出るデータ: `web_search` の問い合わせは、AI-Router の SearXNG を通って外の検索エンジンへ出る (チャットのトークンの `builtin:web` と、AI-Router のトークンの `services` の `search` で止まる)。外部 API へ出る道は 2 つあり、AI-Router の行は `external_providers`、チャットサーバーの直の接続は `connections` が止める (§3)。
- 中身はログに残さない (前の方針の §8 のまま)。両方に当てはまる。

### チャットのファイル

- 添付・ツールが作ったファイル・`chat:<id>` は、チャットサーバーの置き場が持つ。容量と期限は、チャットのトークン (と利用者) ごと。
- AI-Router の仮置きは、ジョブと文字起こしの入出力だけに使う。チャットサーバーは、道具を動かす直前にファイルを上げる。結果は自分の置き場に写し、AI-Router の分を消す。
- 置き場のコード (同じ中身を 1 つにまとめる・容量・期限) は、`router/src/files.rs` から写して、チャットのものとして直す (§6 の基盤と同じ扱い)。
- RAG-System の `src/ai_chat/router_files.rs` (画像と録音を AI-Router に上げ、道具の結果を写し戻す) は、相手がチャットサーバーになる。

実装で決めたこと (C4・G11、[chat-product-split-c4-2026-11-08.md](../../prs/chat-product-split-c4-2026-11-08.md)):

- **持ち主。** トークンと、要求が名指した利用者 (ファイルの道は見出し `X-AI-End-User` を UTF-8 の percent-encode で、ターンは本文の `end_user`)。別のトークン・別の利用者・名指さない要求 (アプリ自身) のファイルは、見る・読む・消すのどれでも、無い id と同じ問い合わせと答え (`404 file_not_found`)。ターンの `input.files` も、ターンの持ち主のものだけ (AI-Router のターンにあった「アプリ自身のファイルへ落ちる」道は持たない。アプリは利用者のファイルとして置く)。
- **利用者ごとの上限。** 新しい欄は足さなかった。`files_bytes` は**トークンの利用者全部を合わせた量**で、1 人の利用者もそれまで (利用者を名指し替えても増えない)。利用者ごとに狭めるのは、C5 の短いトークンの絞り (`files_bytes` を狭める) の役目 (`files::Holder` の `room` と `token_room`)。数の上限は機械の `[files] files_per_token`。
- **同じ中身。** 1 人の持ち主の同じ中身は 1 つだけ置き、量も 1 回だけ数える。持ち主が違えば別に置く (AI-Router の置き場は持ち主の間で写しを分けるが、量・置き場の上限・時間から同じ中身の有無を知られないよう、チャットでは分けない)。
- **容量の検査と書き込み。** 持ち主とトークンの量・数・置き場全体の上限を、ファイルを記録するのと同じトランザクションで数える (C1 の「鍵が無い」を塞いだ)。中身は先に一時の置き場に書き、そのトランザクションの中で名前を替えて取り込む。断るときは一時のファイルを消し、何も取らない。消える行の中身はコミットの後に消す (AI-Router の置き場は、断るトランザクションの中で中身を先に消していた。範囲外として報告)。
- **道具が作ったファイル。** バイトが来たときに持ち主のファイルとして置く (`TurnFiles::write_bytes`)。`turn_end.presented_files` と検索のサムネイルの id は、ターンの後も期限まで読める。`files` の出来事は、作ったファイルと、名前を言われたのにバイトの来なかったものの名前 (`not_kept`)。
- **画像。** `input.files` の画像は、画像を作り直す子 (`ImageCopies`、SC-25) の写しだけをユーザーのメッセージに付ける (ハーネスの `TurnInput::user_images`。`transcript_append` には入れない)。子は I1 が入れるまで無い (`NoPictures`) ので、今は見せず、モデルに道具で `chat:<id>` を読むよう伝える。
- **G11。** `HostToolOutcome::Done.files` は id の一覧。ループが `ChatFiles::find` (ターンの持ち主のものだけを見つける) で確かめ、モデルには `chat:<id>` の行で、画面には道具の結果の `generated` (MCP の道具や生成が会話に置いたファイルと同じ欄) で渡す。持ち主のものでない id は渡さず、数をモデルに伝える。chat-ui は `generated` をどの道具でも描くので、`ChatHost` は変えていない (G9 の範囲に入らない)。

## 5. 設定・管理画面・インストーラ

- **設定:** チャットサーバーの TOML に、`[turns]`・`[harness]` (サンドボックス・trace)・MCP のサーバー・ファイル・接続の表を置く。
- **管理画面:** チャットのリポジトリに管理画面を作る (トークンと方針・MCP のサーバー)。`ui-kit` の上に、AI-Router の管理画面と同じ作りで建てる。AI-Router の管理画面のトークンの編集 (`screens/tokens/PolicyFields.tsx`・`policyForm.ts`) からは、移った欄を外す。
- **インストーラ:** チャットのリポジトリの `setup/` に置き、チャットサーバーを単独で入れられるようにする。ユニットの封じ込めは初めから入れる (RS-6 の形)。run_code の子と MCP の子は、利用者を分ける。
  - [ai-router-security-fixes-remaining-2026-11-02.md](ai-router-security-fixes-remaining-2026-11-02.md) の RS-5 (MCP) (サーバーごとの uid とネットワーク) は、ここで行う。
  - [installer-remaining-2026-11-07.md](installer-remaining-2026-11-07.md) の I-5 (Docker の無い `run_code`) は、下の表のとおりに決めた。
- **組み込みツールが要るものは、インストーラが入れて設定まで済ませる** (利用者の希望、11-07)。入れた直後から、組み込みツールが全部動く形にする。どれも設定のスイッチで止められ、止めたものは §3 の「機械」の段で出なくなる。

  | 入れるもの | 中身 | 今どこにあるか |
  | --- | --- | --- |
  | (SearXNG は入れない) | Web 検索は AI-Router のサービス `search` で、SearXNG は AI-Router のインストーラが入れる ([ai-router-web-search-2026-11-07.md](ai-router-web-search-2026-11-07.md) の W3)。AI-Router を使わない構成では、運用者が `searxng_url` を渡す | — |
  | `run_code` の入れ物 | Docker と gVisor (`runsc`) を入れ、`deploy/code-sandbox` からイメージを作る (名前は `ai-chat-code-sandbox`、G5)。入れ物を起こす仲立ちのユニットを置く。`[turns] code_sandbox` は既定で入れる | イメージを作る手順は、RAG-System のインストーラが段 5 まで持っていた。ai-router のインストーラには無い。Docker も入れていない (I-5) |
  | yt-dlp (`yt_dlp_*`) | 専用の venv に、`deploy/yt-dlp` の固定した版で入れる | ai-router のインストーラ (`setup/container/10-packages.sh`) にある。そのまま移す |
  | stdio の MCP サーバーを動かす道具 | Node・npm・uv。MCP の子の利用者 | ai-router のインストーラにある。そのまま移す |
  | 画像を作り直す子・変換用の子 | モデルに見せる画像を、作り直した写しにする子 (今の `ai_router_image`、SC-25) と、変換用の利用者 | ai-router にある。AI-Router も高解像度化で使うので、チャットが使う分を写す |
- **置き方:** 本番では、少なくとも AI-Router と利用者とユニットを分ける。インターネットに開くなら、別のコンテナを勧める。任意のコードと外への HTTP を、GPU とモデルのある場所から離すためである。dev も別のコンテナ (`ai-chat-dev`) にして、`ai-router-dev` と RAG-System の dev につなぐ。ビルドは、ほかのコンテナのビルドと同時に流さない。

## 6. リポジトリとディレクトリ

### チャットのリポジトリ

チャットは新しいリポジトリ `sskrc/ai-chat` (非公開) に移す (§8 の N-1・N-2)。手元では `~/Desktop/ai-chat` に置き、`~/Desktop/ai-router`・`~/Desktop/RAG-System-2` と並べる。

木の形 (チャットのリポジトリの根から。括弧の中は、クレートとパッケージの名前):

```
apps/
  backend-rs/            Cargo の workspace
    base/                基盤の写し (ai-chat-base。下の「写す基盤」)
    harness/             ハーネス (ai-harness。今の apps/backend-rs/harness)
    host-contract/       呼び手の取り決め (ai-host-contract。今の apps/backend-rs/host-contract)
    server/              チャットサーバー (ai-chat-server。バイナリ ai_chat)
    client/              アプリのサーバー向けの Rust のクライアント (ai-chat-client。RAG-System が使う)
  chat-ui/               画面の部品 (@sskrc/chat-ui。今の apps/chat-ui)
  chat-sdk-ts/           サーバー用の TypeScript の SDK (@sskrc/chat-sdk。今の apps/ai-router-sdk-ts)
  chat-sdk-py/           サーバー用の Python の SDK (ai-chat-sdk。新しく作る、G7)
  chat-types/            ts-rs の型 (@sskrc/chat-types。今の ai-types の turn・hostTools・chatTools)
  chat-admin/            管理画面 (新しく作る)
  example-minimal-chat/  最小の例 (今の apps/example-minimal-chat)
  e2e-kit/               台本の Chrome の道具 (今の apps/e2e-kit の写し)
setup/                   インストーラ
docs/                    文書 (docs/AI を含む)
CLAUDE.md                作業記録の規約 (ai-router のものを写す)
```

### ほかのリポジトリから読むもの

チャットは AI-Router のクライアントである。そこで、AI-Router の Release の crate と package を、RAG-System と同じ形 (`vendor/` の path 依存と `file:`) で読む。`ui-kit` だけは、`ui-kit` のリポジトリの Release から同じ形で読む。

| 読むもの | 中身 |
| --- | --- |
| `ai-contract` | サービスとジョブの型 |
| `ai-router-client` | AI-Router の HTTP のクライアント |
| `llm-wire` (新しく切る、L1) | LLM の API の口。`rag-core` の `llm`・`openai_compat`・`anthropic_compat`・`tool_draft` を、順番待ちの部品に頼らない形で切り出す |
| `ui-kit` | chat-ui と管理画面が使う。独立のリポジトリ `sskrc/ui-kit` に移る ([ai-router-rag-remnants-2026-11-07.md](ai-router-rag-remnants-2026-11-07.md) の U-1・RN9)。チャットのリポジトリは、初めから `sskrc/ui-kit` の Release を `@sskrc/ui-kit` として読む (D1 は RN9 の後) |

LLM の口は写さない。約 5,100 行 (`llm` 2,396・`openai_compat` 1,364・`anthropic_compat` 1,114・`tool_draft` 267) あり、写すと、提供元の形が変わるたびに 2 か所を直すことになる。口の持ち主は、モデルの API を話すのが仕事の AI-Router にする。

実装で決めたこと (L1、[chat-product-split-l1-2026-11-07.md](../../prs/chat-product-split-l1-2026-11-07.md)): `llm-wire` には 4 つのほか、`llm_call` (呼び出しの欄)・`ollama` (Ollama の口)・`keyed_locks` も入れた。行は呼び出しが読む欄だけの `LlmRow` で受け、AI-Router の表の行 (`LlmModel`) は `wire()` で渡す。GPU のグループの名前・管理画面の欄の表・Ollama に頼む窓の範囲の環境変数は core に残し、`llm-wire` は系統の事実を答えるだけにした。道具の呼び出しと 1 歩で読んだ量 (`ToolCall`・`ContextUsage`) は、`ai-host-contract` (チャットの側へ移る) から `ai-contract` の `call` に移した。`llm-wire` が逆向きに ai-chat の crate に頼らないためである。上限つきの HTTP の読み取りは、`ai-router-client` と同じく `llm-wire` に写しを持ち、同じ試験を 3 か所に置いた。

### 写す基盤

基盤は、RAG-System を分けたときの決めごと ([ai-router-remaining-2026-11-02.md](ai-router-remaining-2026-11-02.md) の D2 の (3)) と同じく、写してそれぞれのリポジトリで直す。対象は `env`・`http`・`process`・`scratch`・`converter`・`converter_sandbox`・`convert_broker`・`egress_proxy`・`config`・`data_dir`・`language`・`util`・`setup_constants` のうち、チャットが使う分である。ずれて困るもの (`converter`・`scratch`・`http`・`egress_proxy`) には、同じ形の試験を両方のリポジトリに置く (D2 の `http` と同じ)。

### 分ける手順

D2 の手順に倣う。分ける前に、依存の向きを同じリポジトリの中で切っておく。そうすると、試験を 1 か所で流せて、確かめやすい。

1. **ai-router の中で `chat/` の木に集める (C0)。** `chat/` の中身は、上の木の形のとおりにする。自分の Cargo と pnpm の workspace を持たせる。`chat/` が `apps/` から読んでよいのは、`ai-contract`・`ai-router-client`・`llm-wire`・`ui-kit` だけにする (番人)。移したハーネスは、AI-Router の `turns` が A1 まで読む (C2 より前に、凍結の写し `router/turns-frozen/` に向けた。下の「実装で決めたこと (凍結)」)。
2. **`chat/` で C1〜C7・B1・P1・P2・P4・K2・G1〜G5・G9〜G11 を済ませ、試験を通す。**
3. **チャットのリポジトリを作る (D1)。** 作る前に、`sskrc/ai-chat` を非公開で作ってよいかを利用者に確かめる (N-2)。`git filter-repo` で、`chat/` (と、移す前の古いパス) を履歴ごと写して push する。AI-Router の crate と package への path 依存は、Release の資産 (`vendor/`) に替える。v0.1.0 の Release を出す。
4. **この後、チャットの正はチャットのリポジトリになる。** ai-router の `chat/` は凍らせ、AI-Router の `turns` を A1 まで動かすためだけに残す。
5. **RAG-System が移って実機を確かめたら (S4)、A1 で ai-router から `turns` と `chat/` を消す。** 通常のコミットで消し、履歴は書き換えない。

実装で決めたこと (C0、[chat-product-split-c0-2026-11-07.md](../../prs/chat-product-split-c0-2026-11-07.md)): 木は §6 のとおり (`chat/apps/backend-rs/{harness,host-contract}`・`chat/apps/{chat-ui,chat-sdk-ts,example-minimal-chat}`・`chat/deploy/{code-sandbox,yt-dlp}`)。Cargo の根は 2 つで、`chat/` が `apps/backend-rs` の下にないので `exclude` は要らず、ai-router の側は harness と host-contract を members から外して `router` が path 依存で読む。チャットの workspace は `cargo test --workspace --locked --all-features` で流す (host-contract の型の書き出しの試験が feature `ts` の下にあるため)。pnpm は `chat/` に 1 つで、`@sskrc/ai-router-types` は版で書き、`chat/package.json` の overrides が `link:../apps/ai-types` を名指す (P1 まで)。Release の crate の tarball は、host-contract をこれまでの場所に置いたまま、元を `chat/` から取る (S2 まで)。番人の例外は `ai-router-core` (C2・B1)・ai-types (P1)・e2e-kit (P4) で、外す段がその項目を消さないと試験が落ちる。

実装で決めたこと (C1、[chat-product-split-c1-2026-11-07.md](../../prs/chat-product-split-c1-2026-11-07.md)):

- **LLM の道 (C2 まで)。** ターンの初めに、結び付けた AI-Router のトークンで `GET /v1/capabilities` を読む (`ai-router-client`)。モデルが無ければ `404 model_not_found`、落ちていれば `503 model_down` で、AI-Router のターン API と同じ。そのうえで、互換 API の OpenAI の形 (`<router>/v1`) を指す行を 1 本作り、ハーネスに渡す。
- **読み取りの確認。** その行の読み取りは、AI-Router がどこにあってもクリックを待つ (`confirm_reads`)。
- **断られた結び付け。** AI-Router に断られた結び付けは、チャットのトークンごとに 60 秒覚えて送らない (AI-Router の足止めは送り元のアドレスごとなので)。結び付けを変えたら、すぐに試す。
- **新しいコード。** `router_not_configured` (500)・`router_token_missing` (403)・`router_token_refused` (424)・`router_unavailable` (503)。運用者が直すまで続く誤りは、SDK と `ai-router-client` が一時的と読む状態 (502・503) にしない。
- **名前。** CLI の語は AI-Router に合わせて `token`、設定のファイルは `/etc/ai-chat/ai-chat.toml`。設定は TOML とデータベースだけで、サーバー自身のコードは環境変数を読まない (core の部品が読むものは B1・G5)。
- **URL。** ターン API の URL は今のコードと同じ `stream`・`stop`。プロンプトの文にあった `events`・`cancel` は誤りだった。
- **後の段の道。** `/v1/capabilities`・`/v1/models`・`/v1/session-tokens`・`/v1/files…` は、埋める段まで `501 not_yet`。

### 配布

| リポジトリ | Release の資産 |
| --- | --- |
| ai-router | `ai-contract`・`ai-router-client`・`llm-wire` (新)・`ui-kit` (`sskrc/ui-kit` へ移るまで、RN9)・AI-Router の型 |
| チャットのリポジトリ (`sskrc/ai-chat`) | `ai-host-contract`・`ai-chat-client`・`@sskrc/chat-ui`・`@sskrc/chat-sdk`・`@sskrc/chat-types`・Python の SDK |
| `sskrc/ui-kit` | `@sskrc/ui-kit` |

RAG-System は、3 つのリポジトリ (ai-router・ai-chat・ui-kit) の Release を読む。資産の表を 3 つにする (S2)。

**`ai-types` は持ち主で分ける。** `turn`・`hostTools`・`chatTools` はチャットのリポジトリ、`arbiter`・`aiSettings` は AI-Router が持つ。`aiApi`・`userJobs` は `contract` が生成している。行き先は P1 で決める (`userJobs` は §7 の G2 も見る)。

実装で決めたこと (P1・G2・P4・G4、[chat-product-split-p-2026-11-08.md](../../prs/chat-product-split-p-2026-11-08.md)): チャットの型の置き場は `chat/apps/chat-types` (`@sskrc/chat-types`。`turn`・`hostTools`・`chatTools`・`chatApi`・`chatJobs`)。`aiApi` は `ChatModelRow` ごと `chatApi` へ移した (`AiStatus` が `ChatModelRow` を持つので、一部だけ動かすと AI-Router の型がチャットの型に頼る逆向きになる。Rust の `chat_api.rs`・`conversations.rs` も `ai-contract` から `ai-host-contract` へ)。`ThinkingLevel`・`ThinkingSupport` は Rust の定義を `ai-contract` に残し (`llm-wire`・`ai-router-client`・`core` が使う)、チャットの TS には同じ型から宣言を書く。`userJobs` は AI-Router (`ai-contract`) に残り (RAG-System が使う)、チャットのジョブの行は同じ形の新しい型 `ChatJob` ほか (`host-contract/src/jobs.rs`)。ターンの型 (`turn`・`chatTools`) を書く試験は、チャットサーバーの `turns/ts_tests.rs` (サーバーの型に試験でだけ `TS` を付ける)。**短いトークンの 3 つの型 (`Narrowing` ほか) はチャットの型に無い**: AI-Router の形はチャットの形 (§3) と違い、形は C5 が決めるので、SDK だけが当面 `@sskrc/ai-router-types/turn` から読む (番人の例外、C5・P2 で外れる)。AI-Router の `apps/ai-types` の `turn`・`chatTools`・`hostTools` は、`router/src/turns/wire.rs` の試験が書くので A1 まで凍った写しで残る。`e2e-kit` の写しの指紋の試験は chat-ui に置いた。

実装で決めたこと (凍結、[chat-product-split-freeze-2026-11-08.md](../../prs/chat-product-split-freeze-2026-11-08.md)): `chat/` の C2 より前に、`turns` が読むハーネスと host-contract を `apps/backend-rs/router/turns-frozen/{harness,host-contract}` に凍結した (a14c801 の写し。パッケージ名はそのまま)。`router` の `ai-harness` はこの写しを読み、ai-router の workspace の members になる (workspace の中の path 依存は自動で members になる) ので、`cargo test --workspace`・clippy が写しも流す。写しの中では、`chat/` の木と `chat/apps/chat-types` を前提にする試験 (harness の `the_chat_reads_only_the_crates_it_is_allowed_of_ai_router`、host-contract の型の書き出し 3 件と `testing.rs`) を削った。生きた側にある。番人 `ai_router_says_nothing_of_the_app_that_calls_it` の `LEFT_OUT` に写しを足した。**写しは直さない。A1 で `turns` と一緒に消す。** C0 の「ai-router の側は harness と host-contract を members から外して `router` が `chat/` を path 依存で読む」はこれで置き換わった。`chat/` の側の凍結 (D1 の後、手順 4) は、リポジトリを分けるときの残りの扱いで、このことと別である。

## 7. RAG-System の名残を取る (チャットの側)

調査 [rag-system-remnants-2026-11-07.md](../../research/open/rag-system-remnants-2026-11-07.md) の §1 の名残を、分ける作業の中で取る。分ける作業で同じファイルを触るからである。

- **G1 文:** chat-ui の文から、RAG-System の道具と概念 (RAG の検索・ファイルの操作・フォルダ) を外す。
  - 「できること」の一覧 (`chat.capabilities.sections`) は、チャットサーバーの capabilities (出す組み込みツール) と、アプリが渡す項目から組み立てる。
  - 保存の操作 (`saveToFolder`・`saveTitle`) の名前は、アプリが渡す。
  - 確認の文 (`permission.askHint`・`operations.deleteWarning`・`instructions.hint`) は、どのアプリにも当てはまる文にするか、アプリが渡す。
- **G2 型:** chat-ui が RAG-System のジョブの型 `userJobs` を読むのをやめる。チャットの道具の進み (ジョブの行) は、チャットの型として持つ。RAG-System の「利用者が待つジョブ」と転送のウィジェットは、RAG-System に残す。`aiApi` の `ChatModelRow` と、`aiSettings` の `ThinkingLevel` も、チャットの型へ移す。
- **G3 番人:** chat-ui に、ハーネスの `the_harness_says_nothing_of_the_app` と同じ番人を置く。本番のコードと文が、アプリの名前・道具の名前・`/api/fs`・「フォルダ」を言わないことを見る。ハーネスの番人の語に、小文字の `rag-system` と `RAG_` も足す。
  - 実装 (G3、[chat-product-split-g3-2026-11-08.md](../../prs/chat-product-split-g3-2026-11-08.md)): ハーネスの番人には `RAG_` を足さなかった。G5 の番人 `the_chat_goes_by_names_of_its_own` が、ハーネスを含むチャットの全部のクレートの製品のコードと文字列から、ほかのプログラムの変数として `RAG_` を見つけている。前の名前 (`GONE`、`rag-system.run-code` を含む) も G5 の番人に任せ、1 つの名前は 1 つの番人の発見にした。
- **G4 試験の模擬:** chat-ui の試験の模擬 (`testing/fakeChatTransport.ts` と試験 5 つ) の `/api/fs` を、作り物のアプリの道に替える。
- **G5 名前:** チャットに移る名前を、ai-chat の名前 (環境変数 `AI_CHAT_*`・利用者とユニット `ai-chat-*`・置き場 `/etc/ai-chat`・`/var/lib/ai-chat`・`/opt/ai-chat`) に替える。対象は `CONTAINER_LABEL` (`rag-system.run-code=1`)・`RAG_MCP_*`・利用者 `rag-mcp`・`rag-code-sandbox`・`rag-yt-dlp`・`/var/lib/rag-mcp`、それに B1 で写した基盤の名前。
- **G6 見た目:** chat-ui がアプリに求める CSS 変数を、取り決めとして文書にする。RAG-System と違う色のアプリに組み込んで、`ui-kit` の見た目が混ざらないことを確かめる。
- **G7 SDK:** ターン API と呼び手のツールの取り決めを、仕様の文書にする。欄・流れ・確認・結果の形・待つ時間・つなぎ直し・名前の衝突までを、SDK を使わずに実装できる詳しさで書く。そのうえで、Python の SDK を出す (N-3)。口は TypeScript と同じにする (ツールの登録・MCP の中継・会話の保存・短いトークン・試験の模擬)。
- **G8 2 つ目の組み込み先:** RAG-System と `example-minimal-chat` のほかに、実のプロジェクトとして DiscordMCP (`sskrc/DiscordTranscription`) にチャットを組み込んで、最後まで通す (N-4)。これを完成の条件にする。
  - DiscordMCP の自前のループ (`vc_scribe/agent.py`)・確認 (`approval.py`)・質問 (`ask.py`)・文脈の予算 (`ctxbudget.py`) を、ai-chat に置き換える。
  - Discord を読むツール (`discord_mcp/server.py` の MCP、38 個) は、Python の SDK の MCP の中継で呼び手のツールにする。
  - 文字起こしのツール (`discord_mcp/scribe_tools.py`、20 個) は、Python の関数として登録する。
  - `vc_scribe` の Web UI に chat-ui を組み込み、確認の要るツールのカードを通す。
- **G9 画面に渡す口:** `ChatHost` を、どのアプリでも満たせる形にする。
  - ファイルのプレビュー・場所の選択・一覧で開く・サムネイル・ジョブは、持っているアプリだけが渡す任意の口にする。渡さなければ、chat-ui はその操作を出さない。
  - ファイルの指し方は、inode の番号 (`inos`) でなく、アプリが決める id・名前・種類にする。
  - 楽譜の表示 (`ScoreViewer`) は chat-ui に入れる。楽譜は ai-chat の組み込みツール `generate_music` の出力だからである。
- **G11 アプリのツールが会話にファイルを渡す口:** `HostToolOutcome::Done` に `files` を足す。アプリは、ツールを動かす間に SDK でチャットのファイルの置き場へ上げ、その id を結果に入れる。モデルは `chat:<id>` を受け取り、`run_code` やメディアの道具に渡せる。アクセス権の確認はアプリがする (§1 の「run_code」)。両方の SDK に、上げて id を返す補助を置く。DiscordMCP では、Discord の添付を文字起こしや `run_code` に渡すのに使う。
- **G10 提供元の一覧:** 組み込みツールの提供元の一覧から、RAG-System の分類 `builtin:files`・`builtin:photos` を消す (§3 の「組み込みツールの有効と無効」)。RAG-System は、自分のツールの分類と管理者の設定 (`ai_tool_policy`) を自分のコードに持ち、`builtin_of` の中の `builtin:files`・`builtin:photos` の除外もやめる。
- **G12 契約の名前:** 線の上の欄・属性・型から、RAG-System の言い方 (ファイルの id を `uuid`、置き場を storage、索引の説明の行を caption、写真の検索を photo) を外す。替える名前と案は G3 の記録 ([chat-product-split-g3-2026-11-08.md](../../prs/chat-product-split-g3-2026-11-08.md)) の「契約の名前」の表のとおり (2026-11-08、親が決めた)。契約 (host-contract と生成した型)・SDK と最小の例にも、chat-ui と同じ種類の番人を置く。D1 の最初の Release の前に行い、RAG-System は S2/S3 で新しい名前だけを取り込む。

## 8. 決めたこと (2026-11-07、推奨のとおり)

利用者が「推奨で良い」とした。外に見える操作 (リポジトリを作る・ほかのリポジトリを変える) だけは、実行の直前に改めて確かめる。

| 番号 | 決めたこと | 理由 | 実行の前に確かめること |
| --- | --- | --- | --- |
| N-1 | 名前は **ai-chat**。リポジトリ `ai-chat`・手元 `~/Desktop/ai-chat`・クレート `ai-chat-server` (バイナリ `ai_chat`)・`ai-chat-client`・`ai-chat-base` (`ai-harness`・`ai-host-contract` はそのまま)・ユニット `ai-chat`・環境変数 `AI_CHAT_*`・dev のコンテナ `ai-chat-dev`・タグは ai-chat のリポジトリの `vX.Y.Z` | ai-router と対になり、何のプロダクトかが名前で分かる。RAG-System の `src/ai_chat` はチャットを組み込む側の部品で、名前が合う | なし |
| U-2 | パッケージの scope は **`@sskrc`** ([ai-router-rag-remnants-2026-11-07.md](ai-router-rag-remnants-2026-11-07.md) と共通)。`@sskrc/chat-ui`・`@sskrc/chat-sdk`・`@sskrc/chat-types` | 3 つのリポジトリの持ち主の名前で、どのプロダクトにも偏らない。npm に出さず Release の tarball で配るので、持ち主の名前で足りる | なし |
| N-2 | `sskrc/ai-chat` に**非公開**で置く | ai-router と同じ | リポジトリを作ることと push (D1 の直前) |
| N-3 | 2 つ目の SDK は **Python** (`apps/chat-sdk-py`、パッケージ `ai-chat-sdk`) | 手元のほかのプロジェクトに Python が多く、N-4 も Python | なし |
| N-4 | 2 つ目の組み込み先は **DiscordMCP** (`sskrc/DiscordTranscription`) | Ollama と MCP をつなぐ対話のループ (`chat.py`・`vc_scribe` のアシスタント Crux) を自前で持つ Python のプロジェクトで、Web UI もある。置き換えると、Python の SDK・アプリのツール (Discord と文字起こしの道具)・chat-ui の組み込み・会話の保存を 1 か所で確かめられる | そのリポジトリを変えること (G8 の前) |

## 9. 段と進捗

✅ は、検証が通ってから付ける。

- C0〜P4・K2 と G1〜G5・G9〜G12 は、ai-router の `chat/` で行う。K1 は今の `ai-router-dev` で行う。
- D1 から後のチャットの段 (P3・I1・I2・G6〜G8) は、チャットのリポジトリで行う。
- RAG-System の段 (S1〜S4) は RAG-System のリポジトリで行い、記録はそちらの `prs/` に書く。

| 番号 | 内容 | 先に要る | 状態 |
| --- | --- | --- | --- |
| R1 | 互換 API: 利用者ごとの公平さ (`X-AI-End-User`・`user`・`metadata.user_id`) | | ✅ 2026-11-07。行の枠をトークンの間・トークンの中では利用者の間の 2 段で回す (`llm_slots::Caller`)。試験: 同じトークンの 2 人が枠 1 の行で交互 (`a1, b1, a2, b2, a3`)・3 人を名乗るトークンと名乗らないトークンで取り分が分かれる (`x1, y1, x2, y2, x3`)・名の決まりは 1 つ (`tokens::end_user_name`。見出しは 400、本文の欄は読み飛ばす)・短いトークンは自分の利用者。記録 [chat-product-split-r-2026-11-07.md](../../prs/chat-product-split-r-2026-11-07.md) |
| R2 | 互換 API: 行の指定 (`X-AI-Row`・`X-AI-Prefer-Row`)。行が替わったら思考を外す | | ✅ 2026-11-07。試験: 名指しの行が空いていればその行・枠が埋まる/落ちると別の行で思考は外れる・行を名前で呼んで別の行を書くと思考が外れる・使えない行と無い行が同じ答え・利用者ごとの前の行・断られた要求は覚えない・トークンの覚えはほかのトークンの名乗りで消えない |
| R3 | 互換 API: 待ちの知らせ (`X-AI-Wait-Events`) を、両方の形で | | ✅ 2026-11-07。OpenAI はコメント行、Anthropic は `event: ai_router_wait`。試験: 頼まなければ出ない・待たなければ出ない・SDK の読み方で返事が同じ・`ahead` が `1, 0, done`・待ちきれないと誤りの出来事・待つ間に切れると列を出る。公式の Python の SDK (`openai` 2.48・`anthropic` 0.125) で手でも確かめた |
| R4 | `/v1/models`・`/v1/capabilities` が、サブエージェントの行選びに要るもの (能力・死活) を返すか確かめ、足りなければ足す | | ✅ 2026-11-07。束と `/v1/models` に `external` を足した (`models::reaches_out`)。試験 `models.rs`・`capabilities.rs`。サーバーの答え (窓・画像・思考・ツール) は出ておらず、残りは R5 |
| R5 | `/v1/models`・`/v1/capabilities` が、ハーネスが使っているサーバーの答え (窓・画像・思考・ツールの呼び出し) を、ハーネスと同じ欄ごとの合わせ方 (画像はサーバーの答えを先・Anthropic の窓は表を先、など欄で違う。規則は `LlmClient` の中の 1 か所にあるものをそのまま使う) で出す。死活の巡回 (`liveness.rs`、`engine_info::warm` と同じ形) で、答えた LLM の行について `facts_without_pull`・`window`・`image_capability` を呼んで 1 か所に持ち、`models.rs`・`capabilities.rs` はそれを読む。ツールは Ollama の `/api/show` の `capabilities` の `"tools"`、llama-server は `/props` で確かめられる欄を調べる。サーバーが何も言わない行は null。管理画面は変えない | R4・L1 | ✅ 2026-11-07。規則は `LlmClient::abilities_of` の 1 か所 (`image_capability`・`window`・呼び出しの思考もこれを読む)。巡回 (`row_facts::warm`) は `window`・`image_capability` の結果でなく `facts_without_pull` の答えを、尋ねたときの行と組で持ち (答えに効く欄が同じ間だけ使う、`LlmRow::same_facts_as`)、`/v1/models`・`capabilities`・互換 API の画像の関門が `Heard::abilities` で今の行と読む。聞けなかった行は表の値だけ (持ち越さない)、答えなかった行は 1 分尋ね直さない。`tools` は Ollama の能力 `tools`、llama-server は `chat_template_caps` の 2 つが両方真・両方偽のときだけ (片方だけは LFM2 の雛形などがあり決めない)、ほかは null。束は `llm_bundles::least` (型は `llm-wire` の `Abilities` 1 つ)。試験 `llm-wire` 89・router 361 (`row_facts/tests.rs` 5 件ほか、5 回揺れなし)・core 304、clippy 警告 0、`check-pack-crates.sh`、チャットの workspace の check。記録 [chat-product-split-r5-2026-11-07.md](../../prs/chat-product-split-r5-2026-11-07.md) |
| L1 | AI-Router: `rag-core` から LLM の口を `llm-wire` に切り出す (順番待ちの部品に頼らない形)。Release の資産に入れる | | ✅ 2026-11-07。`llm`・`openai_compat`・`anthropic_compat`・`tool_draft` と `llm_call`・`ollama`・`keyed_locks` を `llm-wire` へ。行は `LlmRow` で受け、AI-Router は `LlmModel::wire()` で渡す。`ToolCall`・`ContextUsage` は `ai-contract` の `call` へ。core の再エクスポートは無し。試験: workspace 914 件 (core 304・`llm-wire` 83・router 341・harness 186。前は core 374 で計 901)・clippy 警告 0・番人 (`llm-wire` が `ai-contract` にしか頼らない・環境変数とクライアントを作らない・系統の見分けと Ollama の道は `llm-wire` の中だけ・上限つきの読み取りの 3 つの写しの試験が同じ)・`check-pack-crates.sh` (tarball の workspace で `llm-wire` の 83 件が通る)。記録 [chat-product-split-l1-2026-11-07.md](../../prs/chat-product-split-l1-2026-11-07.md) |
| L2 | `llm-wire` (`apps/`) に AI-Router の互換 API を呼ぶ口を足し、chat の `router_call` の写し (流れの読み手) を消す。AI-Router の拡張の綴り (`X-AI-*`・`ai_router_wait`) は `ai-router-client` の `extensions` の 1 か所に置き、`llm-wire` は 1 つも名指さない (呼び手の見出しを送り、答えの頭を返し、読まない出来事を `ReplySink::other_event` に渡すだけ。番人 `the_wire_names_no_extension_of_a_server`)。`llm-wire` の口: `anthropic_compat::send_message` (呼び手の見出し・何も届かない間の上限 `idle`・全体の `timeout`・止め。失敗は `MessageError` で分けて返し、呼び手がコードだけの文にする)・`apply_user` (`metadata.user_id`)・`message_delta` の読んだ量 (`message_start` が 0 か無いとき)・下書きを出す道具の名前は呼び手が `tool_draft::Drafted` で渡す (`*_with`・`drafting`・`with_drafted`・`MessageCall::drafted`)。段は 3 つ: L2a (`llm-wire` と `ai-router-client`)・L2b (chat の `router_call` の写しを `send_message` と `extensions` に替え、道具の名前を chat に移し、`the_readers_of_the_stream_agree` の `#[ignore]` を外して反転する)・L2c (router の綴りを `ai_router_client::extensions` の定数に読み替える。`class_name` の写し 2 つ (`completion.rs`・`policy.rs`) も。`router/src` を書いている W7 のコミットの後に。それまでは `router/src/client_tests.rs` の `the_extensions_are_asked_and_read_in_the_clients_spellings` が、client と router の綴りを突き合わせる)。`tool_draft::is_drafted` は L2a で消した。組を渡さない口の既定 (`Drafted::harness_files`) は、凍結の写しと互換 API が頼るので A1 まで残す | C2a | ✅ 2026-11-08 (L2a・L2b・L2c)。L2a 済み (2026-11-08。`send_message`・`MessageError`・`idle`・`Drafted`・`extensions`。chat の `the_readers_of_the_stream_agree` は L2a で落ちるので `#[ignore]` を付けた。記録 [chat-product-split-l2a-2026-11-08.md](../../prs/chat-product-split-l2a-2026-11-08.md))。L2c 済み (2026-11-08。router の綴りと `class_name`・`parse_class` の写しを `ai_router_client::extensions` の 1 か所に。番人 `the_router_spells_no_extension_of_its_own`。記録 [chat-product-split-l2c-2026-11-08.md](../../prs/chat-product-split-l2c-2026-11-08.md))。L2b 済み (2026-11-08。chat の `router_call` の写し (流れの読み手・`Lines`・`reply_from`・`read_in`・`class_word`) を消し、`send_message`・`MessageCall`・`MessageError` と `extensions` (`Extensions`・`answered_row`・`Wait`) に替えた。AI-Router の待ちは `other_event` で読む。**道具の名前は chat に置かず、アプリが言う**: 方針の「道具の名前を chat に移す」は、ハーネスの番人 `the_harness_says_nothing_of_the_app` (ハーネスはアプリの道具の名前 `write_file`・`edit_file` を書かない) とぶつかる。ファイルの本文を引数に書く道具かどうかは、その道具を持つアプリが知っている。そこで `HostToolSpec` に `drafts` (任意、既定は偽) を足し、ハーネスはターンのアプリの道具のうち `drafts` を言うものの組 (`HostToolSet::drafted`) を、AI-Router の呼び出し (`MessageCall::drafted`・`build_chat_body_with`) と外部 API の `LlmClient::with_drafted` に渡す。チャットは `Drafted::harness_files` に頼らない。SDK に `drafts`、型を書き直した。`the_readers_of_the_stream_agree` は `one_reader_gives_the_turn_what_it_expects_on_either_connection` に反転した。記録 [chat-product-split-l2b-2026-11-08.md](../../prs/chat-product-split-l2b-2026-11-08.md)) |
| C0 | ai-router の中に `chat/` の木を作る。harness・host-contract・chat-ui・SDK・example・`deploy/code-sandbox`・`deploy/yt-dlp` を移す (`scripts/hashed-locks.py` の `PROJECTS` も)。自分の Cargo と pnpm の workspace を持たせ、`apps/` から読むものを番人で絞る | AI-Router の名前の段 (ai-router-rag-remnants の RN1〜RN7) |✅ 2026-11-07。`chat/apps/{backend-rs/{harness,host-contract},chat-ui,chat-sdk-ts,example-minimal-chat}`・`chat/deploy/{code-sandbox,yt-dlp}`。Cargo は 2 つの根 (`apps/backend-rs` は harness と host-contract を members に持たず、`router` が path 依存で読む。lock は 2 つに分かれ、版は動かず)、pnpm は `chat/` に 1 つ (ui-kit は `file:../vendor/…`、`@sskrc/ai-router-types` は `link:../apps/ai-types`)。番人は Rust の `harness/src/guards.rs` と画面の `chatWorkspaceBoundary.test.ts` (例外は `ai-router-core` が C2・B1、ai-types が P1、e2e-kit が P4 で外れる)。試験: ai-router の workspace 765 件 (core 304・`llm-wire` 83・router 341・contract 14・client 9・image 7+7)・チャットの workspace 191 件 (harness 187・host-contract 4、`--all-features`)・clippy 警告 0・`check-pack-crates.sh`・chat-ui 314・SDK 71・管理画面 47・chat-ui と例の `check:example`・`hashed-locks check`・文書の検査。記録 [chat-product-split-c0-2026-11-07.md](../../prs/chat-product-split-c0-2026-11-07.md) |
| C1 | チャットサーバーのクレートとバイナリ (`chat/apps/backend-rs/server`)。`router/src/turns` のターン API・中継・`transcript_append`・つなぎ直しを写す (AI-Router の `turns` は A1 まで残す)。設定・トークンの表・管理の CLI・`/healthz` | C0 | ✅ 2026-11-08。`ai-chat-server` (バイナリ `ai_chat`)。URL・要求・出来事・コードは AI-Router のターン API と同じ。トークン `aic_…` と §3 のチャットの欄・結び付ける AI-Router のトークン・`ai_chat token create/set-policy/set-router-token/list/revoke`・`/etc/ai-chat/ai-chat.toml`。LLM は結び付けたトークンで capabilities を読み、互換 API の OpenAI の形の行 1 本で呼ぶ (§6 の「実装で決めたこと (C1)」、C2 の条件は §2)。レビューの指摘 (読み取りの確認・断られた結び付けの 60 秒・`max_running` の場所・番人が読まない所・期限切れのカード・置き場の権限・状態コード) を直した。試験: チャットの workspace 269 件を 3 回 (server 78・harness 187・host-contract 4)・clippy 警告 0・release の実行ファイルで CLI と `serve` を模擬の AI-Router につないで確かめた。記録 [chat-product-split-c1-2026-11-07.md](../../prs/chat-product-split-c1-2026-11-07.md) |
| C2 | ハーネスの LLM の呼び出しを、接続の表と互換 API に替える (`llm-wire`)。トークンの `connections` で使える接続を絞る。順番待ちの部品への依存を外す (C2a。記録 [chat-product-split-c2a-2026-11-08.md](../../prs/chat-product-split-c2a-2026-11-08.md)。AI-Router の `turns` は §6 の「実装で決めたこと (凍結)」の写しを読むので、`chat/` のハーネスの口を替えても組める)。`tool_policy` など、AI-Router が読まなくなる `rag-core` の部品と、`ai-contract` の方針の型 (`ToolProvider`・`ToolPolicy`) をチャットの側へ移す。組み込みツールを絞る 4 段 (§3) と、その試験 (`router/src/turns/settings.rs`) も。**C1 で残した条件 (§2 の最後) を全部塞ぐ**: 束の行が替わったら確認を求め直す (SE-33)・チャットのトークンごとの同時数・答えた行 (`X-AI-Row`) とクラス (`X-AI-Priority`)・`X-AI-End-User`・`X-AI-Wait-Events`・Anthropic の形と思考の署名・`confirm_reads` を接続ごとに (C1 の暫定はいつも確認)・`/props`・サブエージェント・誤りの文の URL。C1 の口は `server/src/turns/upstream.rs`。C2a のレビューで C2b に回したもの: サブエージェントの `permitted` (子に渡してよい行) は、親が固定した行でなく束を見る (C7 の試験と一緒に)。固定できない (トークンが行を名前で呼べない) 公開 API の行を含む束では、「常に許可」が効かない。4 段の絞り込みと一緒に見る | R1〜R5・L1・C1 | ✅ 2026-11-08。C2a: 接続の表・AI-Router の互換 API・順番待ちの部品を外す・C1 で残した条件 (§2)。試験 server 95・harness 199・host-contract 6 を 3 回、clippy 警告 0、release の実行ファイルを模擬の AI-Router と外部 API につないで確かめた。記録 [chat-product-split-c2a-2026-11-08.md](../../prs/chat-product-split-c2a-2026-11-08.md)。C2b: `ToolProvider`・`ToolPolicy` ほかを `ai-host-contract` の `tool_policy` へ (番人つき)・4 段 (§3 の「実装で決めたこと (C2b)」)・MCP のツールの名前は機械の名前の表で読む・固定できない公開 API の束では読み取りに「常に許可」を効かせず、カードにせず断る・アプリの読むツールの「常に許可」の鍵に行・固定した親の子は固定した行より広い束に委任しない。レビューの指摘 (MCP の名前・番人のすり抜け・子の側の試験・鍵の行・README・`provider`・代わりの行) を直した。試験 server 100・harness 208 (ignore 1)・host-contract 15 を HEAD に `chat/` の変更を重ねた木で 3 回 (作業ツリーでは L2a の書きかけで `the_readers_of_the_stream_agree` だけが落ちる)、clippy 警告 0、release、chat-ui 316・SDK 71・chat-ui の `check:example`。記録 [chat-product-split-c2b-2026-11-08.md](../../prs/chat-product-split-c2b-2026-11-08.md) |
| C3 | メディアと生成の道具 (`turns/media.rs`。`generate_image`・`generate_music`・`cover_music` を含む) を `ai-router-client` の呼び出しに替える。`web_search` を AI-Router の `/v1/search` に向ける (サムネイルの取得と `searxng_url` の道は残す)。yt-dlp を移す。C2b の注記: `web_search` の `Switch` に `router_offers(offer, ServiceKind::Search)` を足すのは、呼び出しを `/v1/search` に替えるのと同時に (先に足すと、出るのに SearXNG の URL が無いまま呼ぶ)。自分の道具の行の `Switch` は `router_offers` (呼ぶサービス) で作り、出すときと呼ぶときに `ToolSpec::refusal(offer, true)` (スイッチと方針) を通す (`ChatOwn` が `HostToolSet` に足す道具は、今は方針を見ずに出る)。C4 の注記 ([chat-product-split-c4-2026-11-08.md](../../prs/chat-product-split-c4-2026-11-08.md)): `TurnFiles` には、パスで取り込みながら `made` にも記録する口が無い (今は `ChatFiles::write_bytes(&[u8])` だけで、大きな結果はメモリに載る)。`Files::adopt` を `TurnFiles` 経由で呼べるようにする。`Files::temp_path()` の一時のファイルは spool の上限の外にあり、失敗した道では次の起動まで残る (取り込みの前に消す)。`chat:<id>` を読むメディアの道具は、`run_code_reads_inputs` と同じく読み取りに数える (`tool_reads`)。文字起こしの覚え (AI-Router の memo) は写していない (要れば `Files` に足す)。【C3 で ([chat-product-split-c3-2026-11-08.md](../../prs/chat-product-split-c3-2026-11-08.md)): サーバー自身の道具 14 (`server/src/turns/media.rs`・`ytdlp.rs`。AI-Router の `turns/media.rs`・`ytdlp.rs` の 12 に、§3 の表の `generate_music_turbo`・`yt_dlp_download_search` を足した。`view_image` (`builtin:media`) は AI-Router の `media.rs` にあったので写し、§3 の表に足した (画像を作り直す子が無い間は出ない)。`cover_music` は §3 の表どおり `builtin:generate`)。AI-Router の公開の API は `services::RouterSide` (結び付けた AI-Router のトークンの `RouterClient`・ターンの初めに読んだ `capabilities`・呼び出しの席・クラス) だけから呼び、`ai-router-client` に口は足していない。C2b の注記: 行の `Switch` は `router_offers(ServiceKind)` で作り、機械の残り (曲のエンジン・AI-Router の仮置きの量・`[turns] yt_dlp`・画像を作り直す子・持ち主の量) と合わせて、出すときも呼ぶとき (クリックしたカードも) も `ChatMedia::refusal` (`ToolSpec::refusal(offer, true)` を含む) を通す。`ChatOwn::build` は出した道具の行だけをループに渡す。`web_search` の `Switch` に `router_offers(Search)` を足し、呼び出しも同時に `/v1/search` (ハーネスの口 `RouterSearch`。`[harness] searxng_url` があれば直に SearXNG) に替えた。`ChatReach::router_service` はターンの初めに読んだ `capabilities` で答える (`Availability::answers`: 上か、まだ聞いていない)。C4 の注記: `TurnFiles` に `input` (持ち主のファイルとそのパス)・`read_input`・`scratch` (一時の置き場の `Scratch`。落とすと消える・上限 `room_for_one`)・`keep` (パスで取り込み `made` に記録)・`keep_bytes` を足した。会話のファイルを入力にする作る道具は `ToolSpec::reads_args` (ハーネスに足した欄) で `tool_reads` に数える。文字起こしの覚えは AI-Router の `/v1/audio/transcriptions` が中身ごとに持つので、チャットには足さない。W1 の注記 (`answers`・`infoboxes`・`suggestions`): `/v1/search` には足さず、AI-Router を通す検索の要約には出さない (AI-Router の `router` の変更になり、要約に要る欄かを確かめる場が無いため。web-search の方針の W9)。ハーネスが `thumbnail_src` を読まなかった件は直した。レビューで: 運用者のスイッチ `[harness] web_search` を最上位に・カードから動いた道具も止めると落とす (`unless_turn_stopped`)・ffmpeg の入力の守りの番人と試験・AI-Router の `code` は `plain_code` に合うものだけ・root でないサーバーは ffmpeg と yt-dlp の道具を出さない・AI-Router を使えないターンは `capabilities` を読まない】 | C1・W1 (ai-router-web-search) | ✅ 2026-11-08。試験 server 163・harness 215 (ignore 2)・host-contract 15 を 3 回 (揺れなし)、変異 9 つでそれぞれの試験が落ちる、clippy 警告 0、release の実行ファイルを `ai-router-dev` の AI-Router (W7 の入ったもの) につないで `web_search` (`/v1/search`)・`media_transcript` (本物の whisper)・root の変換の子の `ffmpeg_convert`・模擬の yt-dlp の `yt_dlp_info`、chat の画面のパッケージの ESLint・tsc・vitest・build。記録 [chat-product-split-c3-2026-11-08.md](../../prs/chat-product-split-c3-2026-11-08.md) |
| C4 | チャットのファイルの置き場 (`router/src/files.rs` から写して、チャットのものとして直す)。C1 の注記: C1 はツールが作ったファイルをターンの終わりに消し、`files` の出来事の `not_kept` で知らせるだけ (`TurnFiles::settle`)。`turn_end.presented_files` と検索結果のサムネイルが、消えた `chat:<id>` を指したままになる。容量の検査と書き込みの間に鍵が無い (同じターンの道具が並んで書くと `files_bytes` を少し超えうる)。置き場を作るときに両方を塞ぐ。ターンの `input.files` と `/v1/files…` は今 `501 not_yet`。【C4 で: 道具のファイルはバイトが来たときに持ち主のファイルとして置き、`not_kept` はバイトの来なかったものの名前だけになった。量はファイルを記録するトランザクションで数える。`/v1/files…` と `input.files` を実装した (§4 の「実装で決めたこと (C4・G11)」)】 | C1 | ✅ 2026-11-08。`chat/apps/backend-rs/server` の `files`・`file_api` (置き場・`/v1/files…`・`input.files`・道具のファイルをバイトが来たときに置く・`[files]`・`files_bytes_per_user`)。試験 server 134・harness 210 (ignore 2)・host-contract 15 を 3 回 (揺れなし)、ミューテーション 3 つで落ちる、clippy 警告 0、release の実行ファイルを模擬の AI-Router につないで (アップロード→ターンに添付→取得→期限切れ・別のトークンと別の利用者から見えない・見出しの終わらない 200 MiB の本文で RSS の増えは約 1.5 MiB)。記録 [chat-product-split-c4-2026-11-08.md](../../prs/chat-product-split-c4-2026-11-08.md) |
| C5 | 短いトークンを移す (RS-9 の残りもここで見る)。C2a の注記: ターンの数 (`Turns::admit`、トークンの `concurrency`) はチャットのトークンの id で数える。短いトークンのターンは、元のトークンの id で数える。C2b の注記: 組み込みツールの段 3 は `ai-host-contract` の `ToolAccess::narrow` (トークンの `Policy::access()` を `narrow.tools` (トークンの `tools` と同じ形) と `narrow.mcp_servers` で狭める)。広げる要求は `Widens(欄)` なので `400 narrowing_widens` にし、`narrow.tools` の名前は `ToolGrant::problems("narrow.tools")` で検める。`narrow.tools` の形を `ToolGrant` (トークンの `tools` と同じ) にしたのは C2b が先に決めたもの。AI-Router の短いトークンは組み込みの提供元の一覧の形 (`["builtin:web"]`) なので、C5 が妥当か確かめる。ターンは、狭めた `ToolAccess` を `turns::settings::tool_policy` に渡す (今はトークンの `access()`)。C4 の注記: 短いトークンでは `files::Holder::of` が見出し `X-AI-End-User` を無視し、トークンの利用者に決める (食い違えば断る)。`narrow.files_bytes` は `Holder::room` に入れる (`files_bytes_per_user` より狭いほう)。C4 の指摘 1 (multipart の見出し)・5 (送られている途中の量と時間) の守りが、短いトークンで画面の利用者から直に届くようになる (トークンごとの席・量・`upload_idle_seconds` は効く)。画面から `Range` で読むなら、CORS の `EXPOSED` に `content-range` を足すか決める。【C5 で ([chat-product-split-c5-2026-11-08.md](../../prs/chat-product-split-c5-2026-11-08.md)): `server/src/session_tokens.rs`。`aics_1.<主張>.<印>` (HMAC-SHA256、鍵は `chat.db` の `secrets` の秘密から HKDF でこの用途だけに作る・世代つき・`ai_chat token rotate-session-key` で入れ替え、猶予なし)。作るたびに `session_tokens` に行を置き (期限の後も 24 時間残し、それで始めたターンが取り消しで止まるように)、1 つ・利用者ごとに取り消せる (`DELETE /v1/session-tokens/{id}`・`?end_user=`)。`session_tokens_per_user` は行を作るトランザクションで、期限の来ていない行だけを数え、超えたら断る。トークンの層の 1 か所で確かめる (番人は Rust の字句で読む。ハーネスと共有の `source_tokens`)。ターンの数は `LiveTurn::token` (元のトークン) で、1 人の利用者のターンは方針の新しい欄 `concurrency_per_user` (既定 2) で数える。`narrow.files_bytes` は `Holder::of` の `room`。C4 の縛りは元のトークンの席で効く。`EXPOSED` に `content-range` を足した。SDK の短いトークンの型をチャットの型 (`@sskrc/chat-types/sessionTokens`) に替え、`@sskrc/ai-router-types` の例外を外した】 | C1 | ✅ 2026-11-08。読むだけの子のレビューの指摘 (期限の後の取り消し・番人のすり抜け・印の範囲の試験・`?end_user=` の `+`・`mcp_servers` の順・文書) を直し、利用者ごとの同時数 (`concurrency_per_user`) を足した。試験 server 194・harness 217 (ignore 2)・host-contract 15 を 3 回 (揺れなし)、変異 28 個でそれぞれの試験が落ちる、clippy 警告 0、release の実行ファイルを模擬の AI-Router につないで (発行→短いトークンでターン→期限 1 秒の後に利用者で取り消すとターンが `stopped`・同じ利用者の 2 つ目は 429)、chat-types・SDK の ESLint・tsc・vitest (74)・build。記録 [chat-product-split-c5-2026-11-08.md](../../prs/chat-product-split-c5-2026-11-08.md) |
| C6 | チャットサーバーの `/v1/capabilities` (出す道具・接続の先のモデル・上限・死活)。`tools` は、トークンでも短いトークンでも、狭めた後の組を返す。C2a の注記: 接続の先のモデルは `turns::upstream::rows_for` が作る行 (AI-Router の行と束、外部 API の `[[connections.models]]`) をトークンの `connections` の順に並べたもの。AI-Router の分はターンの初めに capabilities を読んでいる (C1 のまま)。死活の巡回と一緒に持つ形にする。外部 API のモデルの能力 (窓・画像・思考) は、ターンの初めには尋ねず、`LlmClient` が呼ぶときに尋ねる (設定の値が先)。`/v1/capabilities` に出すなら、巡回で尋ねる。C2b の注記: `tools` は、トークンか短いトークンの `ToolAccess` を `TurnTools` (`builtin` なし) にかけた `ToolPolicy` と、機械の段 (ハーネスの行の `Switch`: `offered_tools`) から作る。AI-Router のサービスを呼ぶ道具の機械の段は `Reachability::router_service` で、チャットサーバーの `ChatReach` が今「分からない」と答えるところを、結び付けた AI-Router のトークンの capabilities (`services` の使えるかと死活) で埋める。C3 の注記: `ChatReach::router_service` は、ターンの初めに読んだ `capabilities` で答える (`upstream::router_for` の `services::RouterSide`)。巡回で持つ形に替えるときも、ターンの道具 (サーバー自身の道具・`web_search`) が呼ぶ `RouterSide` (結び付けた AI-Router のトークンの呼び出しの席とクラス) は要る。`tools.names` には、サーバー自身の道具の出す組 (`media::ChatMedia::offered`。機械の段の残り `Needs` と持ち主の量を含む) を入れる。C5 の注記: 短いトークンの `TokenRecord.policy` はもう狭めてある (`connections`・`tools`・`mcp_servers`・`cors_origins`・`files_*`) ので、`tools` はトークンと同じ作り方でよい。答えに短いトークンの利用者と期限 (`TokenRecord.short`) を入れるかを決める。`/v1/capabilities`・`/v1/models` は短いトークンでも使える道 (今は `501 not_yet`)【C6 で: `/v1/models` は作らない (§3 の「実装で決めたこと (C6)」)。短いトークンの `short` は入れた】 | C2 | ✅ 2026-11-08。`/v1/capabilities` (§3 の「実装で決めたこと (C6)」) と巡回 (`liveness`)。読むだけの子のレビューの指摘 (A: 断られた結び付けが AI-Router の足止めを招く・B: 外部 API が AI-Router の巡回を遅らせる・C〜L) を直した。試験 server 209・harness 220 (ignore 2)・host-contract 17 を 3 回と `taskset -c 0` で 1 回 (揺れなし)、変異 20 個 (レビューの前 10・後 10) でそれぞれの試験が落ちる、clippy 警告 0、release の実行ファイルを模擬の AI-Router (1 分 30 の断りで足止めする) と外部 API につないで (最初のターンは巡回を待って 1.0 秒で `done`・断られる結び付け 40 本と正しい 1 本で 65 秒、正しい方はずっと `up`・断り 6・429 は 0・外部 API を止めても AI-Router は `up`)、chat-types・SDK の ESLint・tsc・vitest・build。記録 [chat-product-split-c6-2026-11-08.md](../../prs/chat-product-split-c6-2026-11-08.md) |
| C7 | 試験: `router/src/turns/tests.rs` (1,076 行) を写し、互換 API の模擬のサーバーで流す。ハーネスの試験はそのまま。C2a の注記: サーバーの模擬の AI-Router に足す場面: サブエージェントと AI-Router の同時数 (子が親と並んで席を待つ)・席の返し (失敗と止めたとき)・流れの途中の `event: error`・`X-AI-Row` を言わない AI-Router・本物の `message_start` の形 (`input_tokens` 0 と `output_tokens`)。ハーネスの `FakeRouter` には入れた。C4 の注記: ファイルの場面 (`input.files`・道具のファイルがターンの後も読める・トークンに量が無い道具・アプリのツールが渡すファイル・画像の写し) は C4 で `server/src/turns/tests.rs` に書いた。AI-Router の `tests.rs` のファイルの試験を写すときは、重ねない。C3 の注記: サーバーの模擬の AI-Router に、AI-Router のサービス (`/v1/files`・`/v1/jobs`・`/v1/audio/transcriptions`・`/v1/images/generations`・`/v1/search`) を足した (`server/src/turns/tests/media.rs` の `services`)。AI-Router の `tests.rs` のメディア・画像・ffmpeg・yt-dlp の試験は C3 がそこに写した (重ねない)。C5 の注記: 短いトークンのターン (利用者・道具・数・取り消し) の試験は `server/src/turns/tests/short.rs` (重ねない)。G9 の注記: ハーネスの `merge_unique_items` (`harness/src/prompt.rs`) は `presented_files` を `source_key`・`path`・`uuid` でまとめ、`id` を見ない (G9 からアプリのファイルの行は `id` で指す。`id` だけの行は鍵が `item-<n>` でまとまらない。RAG-System は自分の `uuid` を行に足すのでまとまるが、ほかのアプリでは重なる。重さは低い)。鍵に `id` を足す。C6 の注記: 巡回と capabilities の試験は `server/src/turns/tests/capabilities.rs` (外部 API の答えの鮮度・巡回が鮮度より長くなる場面 (外部 API が遅い・結び付けが多い) も)、模擬の AI-Router に鍵ごとの答え (`capabilities_of`)・黙る (`silent`)・遅れと同時の数・`air_ok-` の鍵。試験の `Env::bound_token` は作ったあと要求のように結び付けを読んで巡回を 1 回流し (`Env::hear`)、`Env::unheard_token` はどちらもしない。途中で模擬の答えを替えたら `hear` する。B1 の注記: サーバーの試験の土台で替わったのは `Clients::new()` (引数なし) と `ai_harness::llm_http(&clients)` (前の `clients.llm()`) だけ。W9 の注記 (C3 の残り、[ai-router-web-search-w9-2026-11-08.md](../../prs/ai-router-web-search-w9-2026-11-08.md)): ハーネスの `harness/src/searxng.rs` は、(a) 答えを `clean_text_value` で読むが、固定の SearXNG の版では答えはオブジェクト (文は `answer` の欄) なので、モデルに JSON の文字列が 240 字で切れて渡る、(b) `parse_infobox` は題を `label`・`title` から読むが、固定の版では題は `infobox` の欄で `title` はいつも空、(c) `router_search_payload` を `ai-router-client` の `search_answer` (W9。答え・情報の箱・候補つき) に替えれば、AI-Router を通す検索でも直に呼ぶときと同じ要約になる。C7 で直す (repo-split の SearXNG の行も) | C2〜C6 | ✅ 2026-11-08。AI-Router の `tests.rs` の 28 の試験を振り分けた (写す 6: 呼び手の変更の失敗・断ったカード・外部 MCP・`[harness]` の設定・`view_image` の写し・yt-dlp の何も読む前のカードと「常に許可」。写し済み 20 (C1〜C6、3 つに確かめを足した)・写さない 2 (アプリ自身のファイル (C4 で挙動が違う)・Ollama の取得 (チャットは呼ばない)))。模擬の AI-Router に C2a の 5 場面 (サブエージェントと席・席の返し (失敗・流れの途中で止める・席を待つ間に止める)・流れの途中の `event: error`・`X-AI-Row` を言わない AI-Router・本物の `message_start`) を足した (`server/src/turns/tests/compat.rs`)。G9 の `id` を鍵に。W9 の (a)〜(c) と、URL・制御文字・上限を AI-Router と同じに (答え・情報の箱の URL も要約に)。試験 server 210→220・harness 217→221 (ignore 2)・base 75・host-contract 17 を 3 回、変異 13 (全部落ちる)、clippy 警告 0、release、`apps/backend-rs` の `cargo check`、`check-pack-crates.sh`。記録 [chat-product-split-c7-2026-11-08.md](../../prs/chat-product-split-c7-2026-11-08.md) |
| B1 | 基盤を `chat/apps/backend-rs/base` に写し、`rag-core` への path 依存を外す。ずれて困るものには同じ形の試験を置く。C2a の注記: 写すのは、番人 `the_chat_names_none_of_ai_routers_queue` (ハーネスの `guards.rs`) の `FOUNDATIONS` に並ぶ部品だけ (`http`・`egress_proxy`・`util`・`language`・`process`・`scratch`・`setup_constants`・`data_dir`・`env`・`converter`・`converter_sandbox`・`logging`)。順番待ちの部品と表の行 (`config`) は、チャットのソースが直に名指していない。ただし、基盤の部品が裏で読んでいる (`process`・`converter` は `arbiter::media`、`converter_sandbox` は `config::BackendConfig`、`converter` は `convert_broker`・`source_scan`)。写すときにその糸を切る (写した基盤が順番待ちと表の行を読まない形にする)。C1 の注記: チャットサーバー自身のコードは環境変数を読まないが、使っている core の部品が読む (`logging::init` の `RUST_LOG`・`FS_LOG_FORMAT`、変換の子の `FS_CONVERTER_*`、Ollama の窓の `AI_OLLAMA_NUM_CTX_*` ほか)。写すときに、チャットの読む所を 1 つにする。C3 の注記: `ffmpeg.rs` の入力の守り (`DEMUXERS`・`fd_input_args`・`Converter::ffmpeg_input` の impl) を `converter` と一緒に、試験ごと写す。チャットはそれをメソッド (`Converter::ffmpeg_input`) で使い、名前で探す番人には見えないので、`FOUNDATIONS` に `ffmpeg` を載せた (試験が `concat_list_beside_a_blob` を名指す)。チャットの側の番人はサーバーの `ffmpeg_starts_in_one_place_through_the_input_guard` (ffmpeg を名指すのは `run_ffmpeg` だけで、入力は `ffmpeg_input` を通す) と、試験 `ffmpeg_reads_a_file_through_the_input_guard`・`every_conversion_target_is_written_through_a_descriptor` (`CONVERT_FORMATS` は `output_format_args` の写し: repo-split の写しの表)。B1 の実装で決めたこと ([chat-product-split-b1-2026-11-08.md](../../prs/chat-product-split-b1-2026-11-08.md)): `chat/apps/backend-rs/base` (`ai-chat-base`) に `env`・`http`・`egress_proxy`・`process`・`scratch`・`converter`・`converter_sandbox`・`ffmpeg`・`language`・`util`・`setup_constants`・`logging` を、チャットが使う分だけ写した (`config`・`data_dir`・`convert_broker`・`arbiter` は写さない)。`converter` は `arbiter::media` を読まず (チャットの数は `[turns] media_runs`)、`converter_sandbox` は `BackendConfig` を読まずにデータの置き場と `hide_paths` だけを覆う。`CONVERT_FORMATS` は `base` の `ffmpeg::CONVERSIONS` の 1 つの表。`base` は AI-Router のクレートにもチャットのクレートにも頼らない (`Clients::llm` はハーネスの `llm_http` に)。ずれて困る写し (`http`・`egress_proxy`・`scratch`・`converter*`) は、写したときの本体のままの試験 24 を指紋で固定し (`base/src/guards.rs`)、ffmpeg の入力の守り (`DEMUXERS`・`LEFT_OUT`・`fd_input_args`) と seccomp の拒否表の宣言 6 つも指紋で固定して、repo-split の表に行を足した。AI-Router の側に同じ指紋の番人を足すのは親 (`apps/` の変更)。HTTP のクライアントは環境の proxy を読まない (`.no_proxy()`。core にも同じ穴がある: 親が直す)。基盤の番人は字句で別名も読む (`source_tokens` をハーネスから基盤へ移した) | C2 | ✅ 2026-11-08 (★、レビューの A〜H を直した)。`ai-chat-base` (試験 75)、harness と server は `ai-router-core` に頼らない (`cargo tree` に 0)。試験 base 75・server 210・harness 217 (ignore 2)・host-contract 17 を 3 回、clippy 警告 0、クレートごとの feature なしの check、release、root で base の 62 件 (`ai-router-dev`、skipped 0)、変異 18 がそれぞれ落ちる。記録 [chat-product-split-b1-2026-11-08.md](../../prs/chat-product-split-b1-2026-11-08.md) |
| P1 | `ai-types` を持ち主で分ける (チャットの型は `chat/apps/chat-types`)。生成の試験を合わせる | C0 | ✅ 2026-11-08。`chat/apps/chat-types` (`@sskrc/chat-types`: `turn`・`hostTools`・`chatTools`・`chatApi`・`chatJobs`)。生成はチャットの側の試験 (`host-contract` と `server/src/turns/ts_tests.rs`) が `chat/apps/chat-types/src/` に書き、作り直した結果は前の `ai-types` と同じ (見出しと import だけ違う)。番人の例外 2 つ (`hostTools` の書き出し先・chat-ui の `link:`) を外した。残るのは SDK の短いトークンの型だけ (C5・P2)。AI-Router の `apps/ai-types` の `turn`・`chatTools`・`hostTools` は凍った写しで A1 まで。chat 4 つのパッケージの tsc・ESLint・vitest (chat-ui 315・SDK 71)・build、`cargo test --workspace --all-features` (harness 187・host-contract 6・server 80)・clippy 警告 0、`pack-packages.sh`。記録 [chat-product-split-p-2026-11-08.md](../../prs/chat-product-split-p-2026-11-08.md) |
| P2 | SDK をチャットサーバーに向け、名前を `@sskrc/chat-sdk` にする。`example-minimal-chat`・chat-ui の文書も。C1 の注記: SDK は `files` の出来事の `event.files` しか読まず、`not_kept` を捨てている (`chat-sdk-ts/src/chat.ts`)。【C4 で直した: `onFiles` の第 2 引数の `notKept`。ファイルの道の `endUser` (`X-AI-End-User`)・`fileContent` の `range`・`ChatBackend.uploadFile`・`fileContent` も足した。P2 で、チャットサーバーの新しいコード (`files_*`・`file_id_taken`・`invalid_end_user`・`range_not_satisfiable`) を `errors.ts` と文書に入れる】 C1 と C2a の新しいコード (`connection_not_allowed` 403・`connection_not_configured` 500・`router_token_missing` 403・`router_token_refused` 424・`router_unavailable` 503・`not_yet` 501) を SDK の誤りの読み方 (`errors.ts` の `temporary`) と文書に入れる。C1 の `router_not_configured` は C2a で無くなった (接続の表の `connection_not_configured` になった)。C4 の注記: `errors.ts` に新しいコード (`files_*`・`file_id_taken`・`invalid_end_user`・`range_not_satisfiable`・`upload_idle` (408)) を入れる。`X-AI-End-User` の綴りが 2 つある (AI-Router は ASCII をそのまま、チャットサーバーのファイルの道は percent-encode: `a%41` は別の利用者) ことを文書に。`ChatBackend.fileContent` の答えを、見出し (`content-disposition`・`content-security-policy`・`x-content-type-options`・`content-range`) を落とさずにアプリの道へ返す補助を置くか文書にする (本文と型だけを写すと、道具が作った `text/html` がアプリのオリジンで開いて動く)。C5 の注記: 短いトークンの型は C5 でチャットの型 (`@sskrc/chat-types/sessionTokens`) に替え、`CHAT_NARROWING` をチャットの形 (`{tools: {}, mcp_servers: [], skip_confirmation: false}`) にした。残り: 新しいコード (`end_user_mismatch` 403・`session_token_not_found` 404・`invalid_ttl`・`narrowing_widens`・`too_many_session_tokens`) を `errors.ts` と文書に、取り消しの補助 (`SessionTokens.revoke(user)` が `DELETE /v1/session-tokens?end_user=` を呼んで覚えも捨てる)、401 で覚えを捨てて作り直す、短いトークンの答えの `id`。**C5 以降、SDK の既定 (`CHAT_NARROWING`) と例は、P2 まで AI-Router に対して使えない**: AI-Router の `Narrowing` は `tools` が提供元の一覧 (`Vec<String>`) で知らない欄を断るので、チャットの形の狭め方 (`tools: {}`・`connections`) は `400 invalid_session_token_request` になり、`ChatBackend` は短いトークンを作れないターンを失敗にする (`narrow: 'inherit'` だけが通る)。例のサーバーのターンは全部失敗し、`check/check.mjs` は 2 つ目の確かめで落ちる。P2 でチャットサーバーに向け、`check.mjs` の `airs_`・`rate_per_minute`・capabilities の確かめも直す。C6 の注記: `client.ts` の手書きの `Capabilities` (AI-Router の形) を `@sskrc/chat-types/capabilities` に替え、`chatStatus` を新しい形で読む (`rows[].kind` の意味が変わる: AI-Router は `llm`、チャットは `row`・`bundle` で束も `rows` に入るので、今の `kind === 'llm'` の絞りでは行が 0)。`/v1/models` は無いので `AiRouterClient.models()` と `ChatBackend.defaultModel` を `capabilities().rows` に。`not_yet` (501) は返らない。`router_unavailable` は `Retry-After: 1` (巡回を起こした) と `5` で、どちらもトークンの 1 分の数に数えない (C6 で直した) | C5・C6 | ✅ 2026-11-08。`@sskrc/chat-sdk` (`ChatClient`・`ChatServerError`・`CHAT_ERROR_STATUS` はサーバーのソースと突き合わせ・`temporary` は 0/408/429/502/503/504・`SessionTokens.revoke`/`revokeOne`/`renew` と 401 で 1 回作り直す・`fileResponse`/`proxyFile` は `attachment`・`nosniff`・`sandbox` を強制し `ChatBackend.fileContent` が通す・`chatStatus` は新しい capabilities (`callableRows`・`defaultModelOf`)・`turn_end.row` で `row_id`・tarball に `dist/` (`files` と `prepack`、chat-ui も))。例は本物の `ai_chat` と台本の AI-Router で `check:example` 18 件 (「できること」・短いトークン・ファイルの見出し)。SDK vitest 95。記録は [chat-product-split-p2-2026-11-08.md](../../prs/chat-product-split-p2-2026-11-08.md) |
| P4 | `e2e-kit` を `chat/apps/e2e-kit` に写す | C0 | ✅ 2026-11-08。写しを chat-ui の `examples/check.mjs` と最小の例の `check/check.mjs` が読む。番人の例外 (`apps/e2e-kit/chrome.mjs`) を外した。ずれは同じ指紋の試験 (`e2eKitCopy.test.ts`)。chat-ui の `check:example` 8 件・最小の例 15 件。記録は P1 と同じ |
| G1 | chat-ui の文から RAG-System の道具と概念を外す。「できること」は capabilities とアプリが渡す項目から組み立てる (§7)。C6 の注記: 読むのは `tools.names` (いまターンに出る組み込みツール。`tool_search` は仕組みなので「できること」に出さない)、出ない理由には `services[].state`・`router.state`・`connections[].state`、モデルの選びは `rows` (`name` をターンの `model` に、`label`・`state`・`images`・`thinking`・`thinking_levels`・`context_length`)、短いトークンの画面の作り直しは `short.expires_at`。注意: 同じ `name` が 2 つの接続にあると後の接続の行はターンの `model` から呼べない (メニューに出さない)・`checked_at` はミリ秒で `expires_at` は秒・`names` の `task` はターンのモデルの接続しだいで出ないことがある。アプリのツールはここに無い (アプリが渡す項目)。G9 の注記: `chat.presentedFiles.openInExplorer` (「エクスプローラーで開く」) は口 `showInApp` のボタンの名前、`chat.attachments.saveToFolder`・`saveTitle` は口 `PlacePicker` の保存の名前 (どれも RAG-System の語のまま。アプリが渡すか、一般の文に) | C6 | ✅ 2026-11-08 G1 済み。固定の節 11 をやめ、パネルを開いたとき `ChatTransport.fetchCapabilities` (`/v1/capabilities`) を読んで `tools.names` (`tool_search` は出さない・MCP のツールは名前だけ)・`rows` (同じ `name` は先の接続だけ)・`router`/`connections`/`services` の down (「いま使えないもの」)・`ChatHost.tools` の `labels`/`descriptions` から組み立てる (`capabilityGuide.ts`)。読めないときは汎用の 1 文。保存・「アプリで開く」の名前は `ChatHost.words` (任意、無ければ一般の文)。確認の文 3 つを一般に・使われていない `chat.sources.*`・`deleteWarning` を削除。chat-ui vitest 347 → 370・ESLint・`tsc`・`build`・`build:bundle`・`check:example` 10 件 (台本で「できること」を英語と日本語で開き、画面を見た)。記録 [chat-product-split-g1-2026-11-08.md](../../prs/chat-product-split-g1-2026-11-08.md)。S3 に渡す文言の写しは記録にある。G3・SDK の例の `fetchCapabilities` (P2) が残る |
| G2 | chat-ui が `userJobs` を読むのをやめ、道具の進みをチャットの型にする。`ChatModelRow`・`ThinkingLevel` もチャットの型へ | P1 | ✅ 2026-11-08。道具の進みは `ChatJob` ほか (`host-contract/src/jobs.rs`、`userJobs` と同じ形)。`ChatModelRow` は `AiStatus` の中の型なので `aiApi` ごと `chatApi` へ (Rust の `chat_api.rs`・`conversations.rs` も `ai-contract` から `host-contract` へ)。`ThinkingLevel` は `chatApi` に宣言。chat-ui は `@sskrc/ai-router-types` を読まない。記録は P1 と同じ |
| G3 | chat-ui の番人を置く。ハーネスの番人に小文字の `rag-system` と `RAG_` を足す。G9 の注記: `FileKind` の `'folder'` と `ask_user` の `pick: 'folder'` はコードの値 (文ではない)。chat-ui のコメントに `RagSystemChat` が残る。名前の `selected_file_uuid` (`<ai-chat>` の `selected-file-uuid`)・`ToolTraceItem.source_uuid`・`ChatJobOutput.uuid` は RAG-System の言い方 | G1・G2・G4・G5 | ✅ 2026-11-08。chat-ui の番人 `appWords.test.ts`: 配るもの (`src`・`assets`・README) と例のページを、コメント・文字列・辞書のキーまで読み、アプリの名前 (どの綴りも)・`RAG`/`RAG_`/`rag-`/`rag_`/`Rag…`・RAG-System の道具 17・道 (`/api/fs`・`/api/v1/`・`/ai/chat`・`/ai/status`)・置き場の言葉 (folder・explorer・ストレージ・`_storage`)・`uuid`・索引の caption の行を見る。例外は理由つきの表 (コードの値 `'folder'`・アイコン名、契約の名前 6 つは「S3 と一緒に替える」)。直したもの: 注釈の RAG-System の道 12 か所 → `ChatTransport` のメソッド・文の folder 5 か所・キー `pickFolder` → `pickPlace`・README の RAG-System 5 か所 (`RagSystemChat` はここだけに残っていた)。ハーネス: 語を `(?i:rag[-_ ]?system)` にし、`GONE` の名前は G5 の番人に任せる。**`RAG_` は足さない** (G5 の `foreign_variable_findings` がハーネスを含む全部のクレートで見ていて、足すと 1 つの変数で 2 つの番人が落ちる)。`deployment.rs` の注釈を今の事実に・使い手の無い `roots_from_text` を削除。**契約の名前は替えていない** (案と影響の範囲と手順は記録。替えるかは親が利用者に確かめる)。chat-ui vitest 371 → 381・harness 228 → 229・変異 12 がそれぞれ落ちる。記録 [chat-product-split-g3-2026-11-08.md](../../prs/chat-product-split-g3-2026-11-08.md)。G1 の注記の「直さず残したもの」は記録の例外の表と「契約の名前」が引き継いだ。契約の名前は G12 で替え、chat-ui の番人の `contract` の例外は消えた |
| G4 | chat-ui の試験の模擬の `/api/fs` を、作り物のアプリの道に替える | C0 | ✅ 2026-11-08。`/api/app/chat/attachments/<id>`・`/api/app/files/<uuid>`、起点は `https://app.example`。chat-ui の `src/` に `/api/fs` は無い。chat-ui vitest 315 件。記録は P1 と同じ |
| G5 | チャットに移る名前 (`CONTAINER_LABEL`・`RAG_MCP_*`・`rag-mcp`・`rag-code-sandbox`・`rag-yt-dlp`・写した基盤の名前) を ai-chat の名前 (`AI_CHAT_*`・`ai-chat-*`) に。C1 の注記: チャットサーバーが core を通して読む環境変数 (ログの `FS_LOG_FORMAT`、`FS_CONVERTER_*` ほか、B1 の注記) も `AI_CHAT_*` にする。サンドボックスの像の既定の名前は、C1 から `ai-chat-code-sandbox:1`。C3 の注記: `rag-yt-dlp` は yt-dlp の uv のプロジェクトの名前 (`chat/deploy/yt-dlp/pyproject.toml` の `name`) で、利用者ではない (ai-chat の名前に替える)。yt-dlp と ffmpeg は、変換の子 (`Converter::with_network`・`Converter::new`。`ai-router-core` の `setup_constants` の `converter_user` と uid の束) で動く (AI-Router の `ytdlp.rs` のまま)。B1 で写す基盤の変換の利用者の名前も、ここで ai-chat の名前にする。B1 の注記: `base` に持ち込んだ名前は B1 でチャットの名前にした (変換の子の利用者 `ai-chat-convert`・作業場所 `/var/lib/ai-chat-convert`・uid の取り合い `/run/ai-chat/converter-uids`・uid の束 3,100,000〜3,104,095・作業場所の名前 `ai-chat-convert-`・`.ai-chat-dev`・覆わない置き場 `/opt/ai-chat`・MCP の子の利用者 `ai-chat-mcp` と家 `/var/lib/ai-chat-mcp`・ログ `AI_CHAT_LOG`・`AI_CHAT_LOG_FORMAT`。`FS_CONVERTER_*` は読まない)。G5 に残るのはハーネスの名前: `CONTAINER_LABEL` (`rag-system.run-code=1`)・`code_sandbox.rs` の `rag-code-sandbox`・MCP の子の `RAG_MCP_HIDE`・`/run/rag-mcp-dev.XXXXXX`・`rag-mcp-dev`・`mcp.rs` の注釈の `rag-mcp`・`ai-convert@`・yt-dlp の uv のプロジェクト `rag-yt-dlp`・`code_sandbox.rs` の入れ物の名前 `rag-code-<run_id>` (506・674・685・817 行)・`deployment.rs` の `rag_ai_chat_trace.log` (60 行) と像の名前 `rag-code-sandbox:1` (81 行)・`chat/deploy/code-sandbox/pyproject.toml` の `rag-code-sandbox`・`mcp.rs` の `AI_MCP_*`・`rag-mcp-hide-`・`testing.rs` の `rag-mcp-probe-`・試験の文字列 (`AI_ROUTER_TEST_SR69_INTERNAL_TOKEN`・`AI_ROUTER_TEST_SD64_INTERNAL_TOKEN`・`rag-sc49`・`/var/lib/ai-router`)。**`CONTAINER_LABEL` (`rag-system.run-code=1`) と `rag-code-*` は G5 で必ず変える**: AI-Router の `router/turns-frozen` と同じ名前なので、同じ機械では `sweep_containers` と起動のときの掃除が、互いの走っている `run_code` の入れ物を消す | B1 | ✅ 2026-11-08。入れ物のラベル `ai-chat.run-code=1`・入れ物と作業場所の接頭辞 `ai-chat-code-` (`code_sandbox::RUN_PREFIX`)・像の既定 `ai-chat-code-sandbox:1` (`DEFAULT_IMAGE`、サーバーの既定も同じ定数)・trace の既定 `ai-chat-trace.log`・MCP の子の `AI_CHAT_MCP_HIDE`・`/run/ai-chat-mcp-dev.*`・uv のプロジェクト `ai-chat-code-sandbox`・`ai-chat-yt-dlp`・生成の型を書く試験の切り替え `AI_CHAT_WRITE_GENERATED` (チャットの `settle_generated`。`ai-contract` の書き手は読まない)・試験の名前。番人 (ハーネスの `guards.rs`): 凍結の写しの名前を源から読んで比べる・掃除が凍結の写しと RAG-System の作業場所を残す・前の名前とほかのプログラムの環境変数が戻らない (D1 の後は凍結の写しを `skipped`)。試験 base 75・server 221・harness 228 (+4、ignore 1)・host-contract 17、変異 12 がそれぞれ落ちる。G10 のチャット側は C2b で済み (変えるものなし)。記録 [chat-product-split-g5-2026-11-08.md](../../prs/chat-product-split-g5-2026-11-08.md) |
| D1 | チャットのリポジトリを作る: `filter-repo`・push・Release の資産への path 依存・CLAUDE.md と `docs/AI`・検査の道具・v0.1.0 の Release。手元の `~/Desktop/ai-chat`。B1 の注記: `chat/` が AI-Router の木から読むのは `ai-contract`・`ai-router-client`・`llm-wire` だけになった (`ai-router-core` の例外は消えた)。`base` は依存に path も AI-Router のクレートも持たない (番人 `the_base_builds_on_no_crate_of_ai_routers_or_the_chats`)。`base` の注釈が AI-Router の文書の名前 (`security-review-*`・`repo-split-2026-11-02.md` ほか) を指す所の扱いを決める | C7・B1・P1・P2・P4・K2・G1〜G5・G9〜G12・RN9・N-2 の確認 | |
| G6 | chat-ui が求める CSS 変数を取り決めとして文書にし、違う色のアプリで確かめる。G9 の注記: G9 の `PresentedFiles.module.css`・`ScoreViewer.module.css` が読む変数 (`--chat-surface-hover`・`--chat-warning-soft`・`--chat-code-bg`・`--chat-on-media-plate`・`--chat-accent-soft` ほか、どれも `chatTheme.skin.css` に前からあるもの) も一覧に入れる | D1 | G1 の注記: 新しい `CapabilityGuide.module.css` は前の `ChatHeader.module.css` の「できること」の規則を移したもので、読む変数は同じ (`--chat-border-color`・`--chat-surface-color`・`--chat-accent-primary`・`--chat-text-primary`・`--chat-text-muted`) に、警告のアイコンの `--chat-warning` を足した (どれも `chatTheme.skin.css` に前からある) |
| G7 | ターン API と呼び手のツールの仕様の文書。Python の SDK (`apps/chat-sdk-py`)。口は TypeScript と同じ (ツールの登録・MCP の中継・会話の保存・短いトークン・試験の模擬) | D1 | |
| G9 | `ChatHost` を任意の口にし、ファイルの指し方をアプリが決める id にする。`ScoreViewer` を chat-ui に入れる。RAG-System の画面の側も合わせる (S3 で) | C0 | ✅ 2026-11-08 G9 済み (chat-ui 側)。RAG-System の画面 (S3) が残る。アプリの部品は 7 つの任意の口 (`jobs`・`FilePreview`・`FileThumbnail`・`ThumbnailSync`・`showInApp`・`PlacePicker`・`BackLayer`。`PresentedFiles` は口にせず chat-ui が描く)。アプリのファイルは `AppFile` (`id`・`name`・`kind`・`size`・`place`・`note`、アプリのほかの欄は返す)。楽譜は abcjs 6.7.2 で chat-ui が描く (16,000 文字・`(` 1,000 個まで、1 回だけ読む、誤りの境界、`style-src 'self'` で断られない)。`useChatSessions` の最初の読み込みが利用者の選択と送信を上書きしないようにした。試験: chat-ui vitest 317 → 347・ESLint・`tsc`・`build`・`build:bundle`・`check:example` 9 件・変異 5 つが落ちる・最小の例の `check:example` は P2 まで作業ツリーでは通らないので、写しで `inherit` にして 15/16 (800 ms の遅い作成でも)。D1 の前の小さな直し (後でよい): `scoreDrawing.ts` の付け替えを abcjs の `Svg.prototype` の `createDummySvg`・`text`・`insertStyles` だけに狭める。記録 [chat-product-split-g9-2026-11-08.md](../../prs/chat-product-split-g9-2026-11-08.md) |
| G11 | アプリのツールが会話にファイルを渡す口 (`HostToolOutcome::Done.files`・SDK の補助・chat-ui の表示)。Python の SDK の補助は G7 | C4 | TS 側済み (2026-11-08。`HostToolOutcome::Done.files`、ループの `hand_over_files` (1 つの呼び出し・並べた読み取り・承認したカード・サーバーの道具)、TypeScript の SDK の `context.files.upload`・`files`・`filesOf`・`ChatBackend.uploadFile`・`fileContent`、chat-ui は `generated` をそのまま描く。試験は C4 と同じ・SDK 74・chat-ui 317。記録 [chat-product-split-c4-2026-11-08.md](../../prs/chat-product-split-c4-2026-11-08.md))。Python の SDK の補助は G7 |
| G10 | 提供元の一覧から `builtin:files`・`builtin:photos` を消す。RAG-System の側は S3 で、自分のツールの分類を自分で持ち、`builtin_of` の除外をやめる | C2 | チャット側済み (2026-11-08。チャット側の型は C2b で済み: `ai-host-contract` の `ToolProvider` は初めから `files`・`photos` を持たない。それを書いた方針・`builtin` は断る。chat-types の `ToolProvider` からも消え、chat-ui の `ChatHostTool` は `provider` を持たない。記録 [chat-product-split-c2b-2026-11-08.md](../../prs/chat-product-split-c2b-2026-11-08.md))。RAG-System の側 (S3) と `ai-contract` からの削除 (A1) が残る |
| G12 | 契約の名前 (線の上の欄・属性・型) から RAG-System の言い方を外す。G3 の記録の「契約の名前」の表の案のとおり、改名と削除をする (2026-11-08、親が決めた): `selected_file_uuid`・属性 `selected-file-uuid`・prop `selectedFileUuid` → `selected_file_id`・`selected-file-id`・`selectedFileId` (ハーネスの `RequestNote` からは消す)・`JobPayload.source_uuid`・`source_path` を消す・`ChatJobOutput.uuid` → `id`・`save_to_storage` → `save_to_app` と辞書のキー `chat.toolTrace.storage` → `savedInApp`・chat-ui の `SourceItem` を `AppFile` の形にして `id` でまとめる・`ChatModelRow.caption`・`AiModels.caption`・`CaptionModelState`・`CaptionModelRow` と `AiStatus.photo`・`tools` を消す。chat-types・host-contract・SDK にも、RAG-System の言葉が戻らない番人を置く (G3 の指摘) | G3・G1・G11 | ✅ 2026-11-08。名前は表のとおり。`RequestNote.selected_file_uuid` は欄ごと消した (チャットサーバーはいつも `None` で、trace に書くだけ)。`source_path` は `ToolTraceView` が出していたので、元は `source_label` だけを出す。`AiStatus.photo` の型 `FeatureState` も消えた。chat-ui の `sources` は `AppFile[]` (`appFilesOf`・`mergeAppFiles`)、カメラは `images` だけ。番人: host-contract の `guards.rs` (契約のソースの試験より前と `chat-types` の全部を、`RAG`・アプリの名前・道・`uuid`・`caption`・`photo`・`_storage` で読む。例外は `uuid` のクレートと G10 の `builtin:photos` の 2 つ)・SDK の `appWords.test.ts` (SDK と最小の例。例外なし)。chat-ui の番人の `contract` の例外 6 つは消した。試験 host-contract 17 → 21・SDK 95 → 102・chat-ui 381 → 380 (消した caption の行の試験 1)・harness 229・server 221・base 75、変異 13 がそれぞれ落ちる、clippy 警告 0、release、`check:example` (chat-ui 10・最小の例 18)、`check-pack-crates.sh`・`pack-packages.sh`。RAG-System が S2/S3 で替える所は記録の「RAG-System が取り込むとき」。記録 [chat-product-split-g12-2026-11-08.md](../../prs/chat-product-split-g12-2026-11-08.md) |
| P3 | チャットのリポジトリの管理画面 (トークンと方針・MCP のサーバー) | D1 | |
| I1 | チャットのリポジトリのインストーラ (ユニットの封じ込め・子の利用者・RS-5 (MCP)・I-5)・`apply-config`。§5 の表のもの (Docker と gVisor と `run_code` のイメージと仲立ち・yt-dlp・Node と uv・画像と変換の子) を入れて設定まで済ませる。C4 の注記: 画像を作り直す子を `Turns::new` の `pictures` に渡す (今は `NoPictures`)。`run.rs` の `pictures_for_the_model` は `ImageCopies` の誤りの文を debug のログに出している (子の文に中身や名前を含めない)。ユニットのメモリの上限 (アップロードの途中は 1 つ 1 MiB 程度と spool のファイル)。C3 の注記: ffmpeg と、yt-dlp の venv (`deploy/yt-dlp`) を入れ、`[turns] yt_dlp`・`yt_dlp_program` を書く。変換の子の利用者と uid の束・作業場所を、チャットサーバーの機械にも作る (yt-dlp と ffmpeg はその子で動く。`ai-router-dev` で root のチャットサーバーが変換の子として ffmpeg を動かせることは確かめた)。画像を作り直す子を `Turns::new` に `Some` で渡すと、`view_image` も出る。`[turns] media_runs`・`media_runs_per_token` の既定 (2・1) を機械に合わせる。C3 のレビューの注記: 変換の子が封じ込められる (専用の利用者・空のネットワークの名前空間・データの置き場が見えない) のは、チャットサーバーが root のときだけ (`ai-router-core` の `converter`: root でなければ `Identity::Keep` で、サーバー自身の利用者のまま動く)。そこで C3 は、root でないチャットサーバーでは ffmpeg と yt-dlp の道具を出さない (`Turns::confines_children`)。I1 で決めること: チャットサーバーを root で動かすか (動かさないなら ffmpeg と yt-dlp の道具は出ない)・変換の uid の束と作業場所の置き場を AI-Router と分けるか (今は同じ `setup_constants` を読む)・作業場所の残りを掃く `sweep_workspaces` を呼ぶ所 (チャットサーバーには無い)・yt-dlp の実行ファイルを変換の利用者が実行できる場所に置くこと。C5 の注記: 短いトークンの鍵は、初めて要るときにサーバーが `chat.db` の `secrets` に作るので、インストーラは何も足さない。`chat.db` を写す運用では、`secrets` の行を秘密として扱う (印の鍵の元)。C6 の注記: 設定に `[router] poll_seconds`・`stale_seconds` (既定のままでよい)。B1 の注記 ([chat-product-split-b1-2026-11-08.md](../../prs/chat-product-split-b1-2026-11-08.md)): 変換の子と MCP の子の名前はチャットのもの (`ai_chat_base::setup_constants`): 利用者 `ai-chat-convert`・`ai-chat-mcp`、置き場 `/var/lib/ai-chat-convert` (root の 0711)・`/var/lib/ai-chat-mcp`、uid の取り合いの `/run/ai-chat/converter-uids` (root のサーバーが作る)。変換の子の uid の束は 3,100,000〜3,104,095 で、AI-Router の束 (3,000,000〜3,004,095) と別なので、AI-Router の loopback の規則 (`meta skuid … oifname != "lo" drop`、RS-5) に入らない: チャットのインストーラが同じ規則をこの束に書く。C3 の「変換の uid の束と作業場所を AI-Router と分けるか」は分けた。ログはユニットの `AI_CHAT_LOG`・`AI_CHAT_LOG_FORMAT` (書かなければ `info` と人の読む形)。変換の子の cgroup の上限は定数 (2048・8G、`Delegate=yes` のとき) で、設定の欄にするかは I1 で決める。`sweep_workspaces` を呼ぶ所は C3 の注記のまま。B1 のレビューの注記: **I1 までは `[turns] yt_dlp` を切るか、運用者が `meta skuid 3100000-3104095 oifname != "lo" drop` を手で足す** (チャットの束は AI-Router の規則の外なので、チャットの yt-dlp の子は LAN や `169.254.169.254` に直に出られる)。`/var/lib/ai-chat-mcp` は持ち主 `ai-chat-mcp` の 0700。cgroup の 8G は小さな機械では実質上限なしなので、`[turns]` の欄にするかを決める。同じ機械の RAG-System の `AUTHENTIK_LDAP_GID_START` が 3,000,000 以上だと、LDAP の gid が束の gid と重なりうる | D1・K2 | |
| K1 | 試し: gVisor (`runsc`) が LXD のコンテナ (`ai-router-dev`) の中で、今の制限 (ネットワーク無し・tmpfs・資源の上限) と一緒に動くか。起動の遅れ、numpy などの数値計算、matplotlib の日本語の図も見る。動かなければ、ここで隔離の層の選び直しを方針に書く | | ✅ 2026-11-07。動いた (runsc release-20261102.0・systrap。LXD の設定は変えていない)。`ai-router-dev` に docker-ce と runsc を入れ、`run_python` と同じ `docker run` に `--runtime=runsc` を付けて、ネットワーク・作業場所の外への書き込み・作業場所と `/tmp` の大きさ・メモリを超えるものが、どれも失敗することを見た。Docker の既定を runsc にして `code_sandbox_tests` 20 件が通る。起動の遅れは無い (`print` だけで中央値 157 ms、runc は 176 ms)。日本語の図は runc と同じ PNG で、0.33 秒遅い。runc と違う 2 点 (`--pids-limit` を超える `fork` で入れ物ごと落ちる・64 KiB を超える 1 回の書き込みが `PYTHONUNBUFFERED=1` の下で切れる) は K2 で扱う。事実は [gvisor-in-lxd-2026-11-07.md](../../research/open/gvisor-in-lxd-2026-11-07.md) |
| K2 | `run_code` の隔離の層を gVisor と仲立ちにする (チャットサーバーは docker の socket に触れない)。`code_sandbox_tests.rs` を `runsc` で通す。G5 の注記: チャットサーバーは `code_sandbox::sweep_containers` (起動のときと数分ごとの掃除、SC-49。起動のときは `sweep_run_directories` も) をまだどこからも呼ばない (AI-Router の `turns` も呼ばない)。残った入れ物は時間の上限なしで走り続け、作業場所の tmpfs も残る。仲立ちを置くときに、起動のときと周期で呼ぶ所を作る (掃除はラベル `ai-chat.run-code=1` と接頭辞 `ai-chat-code-` だけを見る) | K1・C0 | |
| I2 | dev: `ai-chat-dev` のコンテナを作り、`ai-router-dev` と RAG-System の dev とつなぐ。入れた直後に、何も足さずに `web_search` (`ai-router-dev` の検索のサービス経由)・`run_code`・`yt_dlp_info` が動くこと | I1・W3 (ai-router-web-search) | |
| S1 | RAG-System: 設定 `ai_chat_url`・`ai_chat_token` (秘密。`ai_router_url`・`ai_router_token` と対)・インストーラ・セットアップの画面 | D1 | |
| S2 | RAG-System: 資産の表を 3 つ (ai-router・ai-chat・ui-kit) にする。`ai-host-contract`・`ai-chat-client`・`@sskrc/chat-ui` は ai-chat の Release から取る。scope の替えは ai-router-rag-remnants の RN12 と一緒に。`ToolCall`・`ContextUsage` は L1 で `ai-host-contract` から `ai_contract::call` へ移ったので、RAG-System の `src/ai_chat` の読み方を替える (v0.2.0 の写しを読む間は壊れない。新しい Release を取るときに要る)。G12 の注記: ai-chat の Release の契約の名前は G12 で替わった (`selected_file_uuid` → `selected_file_id`・`ChatJobOutput.uuid` → `id`・`save_to_storage` → `save_to_app`・ジョブのカードの `source_uuid`・`source_path` と `/ai/status` の `caption`・`photo`・`tools` は無い・`sources` の行は `AppFile` の形)。新しい Release を取り込むときは、前の名前を読む互換を書かずに一度に替える。一覧と RAG-System の読み手のファイルは [chat-product-split-g12-2026-11-08.md](../../prs/chat-product-split-g12-2026-11-08.md) の「RAG-System が取り込むとき」 | D1・RN9 | |
| S3 | RAG-System: `router_turn.rs`・`router_files.rs`・`router_cards.rs` をチャットサーバーへ向ける。`/ai/status` の道具は、チャットサーバーの capabilities から読む。置き場のファイルを、アクセス権を確かめて会話のファイルにする呼び手のツールを足す (G11 の口を使う。RAG-System のときの `run_code` のパス入力の代わり)。C5 の注記: RAG-System は狭め方なしで短いトークンを作り (`apps/backend-rs/src/ai_chat/router_turn.rs` の `narrow: None`)、管理者が許せば `approval_mode: "full"` を送る。チャットサーバーの短いトークンの `skip_confirmation` は「書かなければ `false`」なので、そのままでは `403 approval_mode_not_allowed` になる。S3 では、`narrow.skip_confirmation: true` を書くか、サーバー側がアプリのトークンで `end_user` を名指す (短いトークンを使わない) かを決める (AI-Router が eda40dd で「書かなければ元のまま」に戻したのは同じ不具合のため。チャットは安全側に倒しているので、RAG-System の側で直す)。G9 の注記: `ChatHost` の新しい形 (任意の口・`AppFile` の id・楽譜は chat-ui) に合わせる。直すところの一覧は [chat-product-split-g9-2026-11-08.md](../../prs/chat-product-split-g9-2026-11-08.md) の「RAG-System の画面 (S3) で直すこと」(`useRagChatHost`・行の形 `String(ino)`・`RagFilePreview`・同期の `ids`・`lookUpJob` の型・`presentedFileInode`・`thumbnailArrival`・transport の `fileRecord`/`saveAttachment`、チャットの楽譜で DAW の再生と要約の行を失うこと、id が 2 種類になること)。L2b の注記: ファイルの本文を引数に書く道具 (`write_file`・`edit_file_replace`・`edit_file_lines`) は `HostToolSpec` の `drafts: true` を言う。言わなければ、チャットサーバーは書きかけ (`tool_draft`) を出さず、Anthropic の形の行に引数を流すよう頼まない ([chat-product-split-l2b-2026-11-08.md](../../prs/chat-product-split-l2b-2026-11-08.md))。G12 の注記: 画面と要求とジョブの名前は G12 で替わった。S3 で替える所は、要求の `selected_file_id` (`ai_chat/mod.rs`・`turn_context.rs`)・`PreviewAiChatPanel.tsx` の属性と prop (`selected-file-id`・`selectedFileId`)・ジョブのカード (`ai_chat/host_schema.rs`。`source_uuid` は無く、元は `source_label`)・`ChatHost.jobs` の写し (`useRagChatHost`。`JobOutput.uuid` → `id`・`save_to_storage` → `save_to_app`、`services/user_jobs`・`ai_chat/persistence.rs`・`UserJobsProvider.tsx`)・`search_rag` の当たりの行 (`rag_search.rs`。`id`・`name` を持つ形に)・`/ai/status` (`ai_chat/status_payload.rs`・`provider.rs`。`caption`・`photo`・`tools` を出さない)。表は [chat-product-split-g12-2026-11-08.md](../../prs/chat-product-split-g12-2026-11-08.md) | S1・S2・G11 | |
| S4 | RAG-System の dev の実機: ファイルの道具・確認待ちのカード・ask_user・メディアの道具・つなぎ直し・止める。置き場の CSV を会話のファイルにして `run_code` で図にし、その図をフォルダに保存する。`web_search` | I2・S3 | |
| A1 | AI-Router から外す: `turns`・`ai-harness` への依存・`router/turns-frozen/` (凍結の写し)・`[turns]`・`[harness]`・方針の移った欄・capabilities の `tools`・短いトークン・`chat/` の木。C2b の注記: `ai-contract` の `tool_policy` (`ToolProvider`・`ToolPolicy`・`mcp_provider`。`builtin:files`・`builtin:photos` を含む) と、core の `tool_policy` の再エクスポート (使い手が無くなれば `check_tool_policy` と設定の `ai_tool_policy` も) と router の `BUILTIN_PROVIDERS`・`ToolPolicy` も消す。チャットは C2b から `ai-host-contract` の `tool_policy` を読み、A1 まで 2 つが並ぶ (消すのは、RAG-System が S3 で自分の分類に移ってから) | S4 | |
| A2 | AI-Router の管理画面のトークンの編集から、移った欄を外す | A1 | |
| A3 | AI-Router のユニットの封じ込めを締め直す (MCP・yt-dlp・run_code の子が居なくなった分) | A1 | |
| G8 | DiscordMCP (`sskrc/DiscordTranscription`) の自前のループ・確認・質問を ai-chat に置き換える。Discord のツールは MCP の中継で、文字起こしのツールは Python の関数で呼び手のツールにする。`vc_scribe` の Web UI に chat-ui を組み込む (N-4) | I2・G6・G7・G9・N-4 の確認 | |
| V1 | セキュリティの見直しを、両方のプロダクトで回し直す (セキュリティの残りの関門-4 はここで行う)。C2b の注記: MCP のツールの結果は、`confirm_reads` の行でも読み取りのカードにならない (`reads_storage` は表の `Read` と `run_code` の入力だけ。SR-25 の範囲は「ファイルを読むツール」だった。一方 `tool_reads` は SC-51 で MCP の結果を「読んだ」と数え、扱いが揃っていない)。運用者が置いた MCP の中身を `confirm_reads` の行へ黙って渡してよいかを、ここで決める。C4 の注記 (AI-Router の `router/src/files.rs`、低): (i) `commit_in`・`remove_row`: 追い出しのループの `remove_row` がトランザクションの中で中身を消し、消せる行が尽きて `Full` を返すとロールバックで行だけが戻る (その行は 404 なのに量に数え続け、起動時の `remove_unheld_blobs` は行の無い中身しか消さないので期限まで残る。失われるのは置こうとした持ち主自身の古いファイルだけ)。(ii) `let shared = blob.exists()` で同じ中身の写しを置き場全体の量に数えないので、置き場が満ちかけているとき、同じ中身なら追い出しも `Full` も起きずに通り、ほかの持ち主が同じ中身を持っているかが分かる (当て推量した中身の確認。低〜中)。AI-Router の置き場にも、C4 の指摘 1 (multipart の見出しが本文の上限までメモリに積まれる)・5 (spool を 1 つのトークンが全部取れ、時間の上限が無い)・6 (全体の量を書くたびに全部の行から数え直す) と同じ形の問題がある。`/v1/files` は 200 件を超えても `has_more: false`。C3 の注記 ([chat-product-split-c3-2026-11-08.md](../../prs/chat-product-split-c3-2026-11-08.md)): (i) yt-dlp の「常に許可」の鍵は行を含まない (`yt_dlp_info:<host>` ほか。AI-Router のまま)。`web_search` の鍵は行を含む (SD-73) ので揃っていない。直すには、ハーネスの `own_card` に `seen_by` を渡す。固定できない束では、何かを読んだ後の調べる・検索するは `UNHELD_READ` で断られ、結果には `outside_data` が付く (クリックの後はカードの行にだけ渡る) ので、漏れは狭い。(ii) 道具の一時の置き場 (`Scratch`) は、アップロードの spool の上限の外にある (同時に走る道具の数 × `room_for_one` が上限)。(iii) yt-dlp に playlist の URL を渡したときの扱い (`--no-playlist` だけ。`--playlist-items 1`・`--ignore-config` を付けるか)。(iv) AI-Router のジョブの `warnings` の文をモデルに渡していた件と、AI-Router の `code` を検めずにモデルとログに渡していた件は、C3 のレビューで直した (`warnings` は件数だけ、`code` は `ai_harness::plain_code` に合うものだけ)。C5 の注記 ([chat-product-split-c5-2026-11-08.md](../../prs/chat-product-split-c5-2026-11-08.md)): (i) 利用者ごとの 1 分の数を足すか (同時数は C5 で `concurrency_per_user` を足した。1 分の数は RS-9 の「回数をアプリの全利用者で分け合う」がチャットでもそのまま。足すなら方針の欄にし、`Limits::admit` を `(トークン, 利用者)` でも数える)。(ii) 印の鍵の元の秘密は `chat.db` (0600) にある。`chat.db` を読めるだけの者は、行の要る短いトークンを新しく作れないが、今ある短いトークンの狭め方 `n` を元のトークンの範囲まで広げて印を付け直せる (期限・利用者・元のトークン・id は行と照らすので変えられない)。そもそも `chat.db` には結び付けた AI-Router のトークンが平文で入っているので、守りは 0600 とユニットの封じ込め。(iii) 期限の来た短いトークンで始めたターンは止めない (取り消したものは、期限の後でも止める。行は期限の 24 時間後に消し、そのときターンも止まる)。(iv) `narrow.cors_origins` は大文字小文字まで同じでないと通らない (固い側なので記録だけ)。C6 の注記 ([chat-product-split-c6-2026-11-08.md](../../prs/chat-product-split-c6-2026-11-08.md)): (i) 巡回は、使われている結び付けの AI-Router のトークンを 15 秒ごとに AI-Router へ、外部 API の鍵をその API の `/models` と (OpenAI 互換では) `/props`・(Anthropic では) `/v1/models/{id}` へ送る (同じ相手、R5 の巡回と同じ)。(ii) レビューの A (断られた結び付けを巡回ごとにまとめて聞き直し、AI-Router の足止めを招いて全アプリを止める) は、1 分の断りを 5 まで・倍々の待ち・要求が読んだときだけ聞き直す形で直した。前に聞けた結び付けがまとめて取り消されたときは、1 分 5 で止めるので、その間ほかの結び付けの答えも古くなりうる (安全側で道具が消える)。(iii) B (外部 API が AI-Router の巡回を遅らせる) は別の周期・接続ごと 8 秒で直した。(iv) 短いトークンの画面にも、アプリ全体の上限・AI-Router のサービスの死活・`server.version` が見える (低)。(v) `/v1/capabilities` に回数の上限は無い (メモリを読むだけ。MCP の一覧が古いと取り直しを後ろで起こすが、走っている間はほかを起こさない: E で直した)。(vi) ターンの出来事 (カードの文・サブエージェントの `model_label`) に上流のモデルの名前が出ていた (C2a から) のを、行の名前を `label`、無ければ `name` にして直した (H)。B1 の注記 ([chat-product-split-b1-2026-11-08.md](../../prs/chat-product-split-b1-2026-11-08.md)): (i) ハーネスの `~` は環境変数 `HOME` でなくパスワードのデータベースの家。(ii) 変換の子の cgroup の上限は定数。(iii) データの置き場が覆えない場所 (`/tmp` の下など) なら覆わず、ログで言うだけで、起動を止めない点が AI-Router と同じ。(iv) `base` の写し (`converter`・`egress_proxy`・`http`・`scratch`・ffmpeg の入力の守り・seccomp の表) と `ai-router-core` の同じ試験と宣言は、AI-Router の側の番人が入るまで、チャットの側の指紋だけが見る。(v) 番人の穴の残り: 指紋は属性 (`#[test]` が無くなる・`#[ignore]` が付く) を見ない、試験の補助 (`closed_directory` ほか) は指紋の外、CI は root でないので converter の試験のうち 8 つが中身を流さずに通る。(vi) `std::env::temp_dir()` (`TMPDIR`) が、root でないときの変換の子の作業場所とハーネスの `run_code` の置き場を決める。`parse_lossy` は読めない指示を stderr に出す。(vii) `Workspace::open` の `O_NOFOLLOW` を外しても落ちる試験が無い (変換の uid 自身のファイルへのリンク `ln -s out.png l2` が断られる試験)。指紋が変わるので AI-Router と同時に足す。(viii) I1 までの yt-dlp の子 (I1 の行)。(ix) MCP の SSE・streamable HTTP の口 (`rust-mcp-transport` 0.9.1) は自分で `reqwest::Client::new()` を作るので、環境の proxy を読み、リダイレクトを追う。(x) AI-Router の `core/src/http.rs` の `base_builder` も環境の proxy を読む (親が直す) | A3・I1 | V1a 済み (2026-11-08。AI-Router の `router/src/files.rs`・`file_api.rs`・`schema.sql`・`config.rs` に、C4 の置き場の直し方を当てた: `/v1/files` の multipart の読み手を `Gauged` で縛る (席は本文を読む前)・預ける途中の量をトークンの `files_bytes` まで・`[files] upload_idle_seconds` (`408 upload_idle`)・全体の量は `blobs` と `files_held` を同じトランザクションで足し引き・消える行の中身は commit の後・起動で中身の無い行も消す・実体の名前を持ち主と中身から (`blob_of`。共有は同じ持ち主の中だけ)。C4 の注記の (i)・(ii) と指摘 1・5・6 に当たる。`router.db` の形が変わった (作り直し)。`blobs` に `token` の列は置かなかった (AI-Router の `files_bytes` は持ち主ごとで、トークン全体の量が無い)。記録 [chat-product-split-v1a-2026-11-08.md](../../prs/chat-product-split-v1a-2026-11-08.md))。V1b 済み (2026-11-08。AI-Router の入力の道: V1a の `Gauged`・`within` を `router/src/upload_guard.rs` の `Parts` 1 つにまとめ、`/v1/files` と `inputs::read_form` (`/v1/audio/transcriptions`・`/v1/ocr`・`/v1/faces`・`/v1/clip/image`) がどちらもそれで読む (見出しは 1 MiB まで・文字の部分は片ごとに 64 KiB まで・`upload_idle_seconds` で `408`。番人 `a_multipart_body_is_read_under_the_guard`)・`[files] spool_mb_per_token` (既定は `spool_mb` の 1/4、ただし `max_file_mb` 以上): 1 つのトークンの要求が一時の領域に持つ分。**入力の道だけでなく預ける道にも効かせた**: 型 `app` のトークンは `files_bytes` が 10 GiB で `spool_mb` の既定 4 GiB より大きく、V1a の `files_bytes` の縛りでは預ける道だけで一時の領域を全部取れたため・`[files] files_per_owner` (既定 10,000。持ち主の行の数。トークンの欄は足さず設定だけ、チャットの `files_per_token` と同じ形。`used_by` は行から数えるが、行の数に上限ができた)・`GET /v1/files` の `has_more` は 1 件多く読んで決める。`router.db` の形は変わらない。記録 [chat-product-split-v1b-2026-11-08.md](../../prs/chat-product-split-v1b-2026-11-08.md))。V1 の残り: AI-Router 側は `GET /v1/jobs` の `has_more` (100 件を超えても `false`、V1b の範囲の外)。チャット側と両方: 両方のプロダクトのセキュリティの見直し (関門-4)・C2b と C3 の注記・A3・V1 の再レビュー |
| V2 | 文書: リポジトリごとの README。`docs/ai-router.md` のチャットの節を、チャットのリポジトリへ移す | A1 | |

## 10. 確かめ方

- R・L1: AI-Router の試験に加え、標準の SDK (OpenAI・Anthropic) で、拡張の見出しが無い要求が今までどおり通ること。
- C・B1: ハーネスの試験 (`testing::drive` ほか) と、写したターンの試験を、互換 API の模擬のサーバーに向けて流す。番人の試験で、`chat/` が `apps/` から決めた 4 つしか読まないことを見る。
- D1: チャットのリポジトリだけを取ってきた手元の写しで、`cargo test`・clippy・画面のパッケージ・example の検査・文書の検査が通ること (CI は動かないので手元で流す)。
- S4・I2: 実の LLM で、RAG-System のチャットを最後まで通す。枠が 1 の行に 2 人が同時に送り、順番が交互になること (R1 の実機)。
- K1・K2: `run_code` の中から、ネットワーク・作業場所の外への書き込み・上限を超える出力が、どれも失敗すること。チャットサーバーのユニットが `docker` のグループに居ないこと。
- I2: まっさらなコンテナに入れた直後に、`web_search` (AI-Router の検索のサービス経由)・`run_code`・`yt_dlp_info` が、設定を足さずに動くこと。
- G8: RAG-System でないアプリで、組み込み・アプリのツール (Python の関数と MCP の中継の両方)・確認待ちのカード・会話の保存・見た目を通す。RAG-System だけで確かめたものを、完成とは呼ばない。
- G9: `ChatHost` の任意の口を 1 つも渡さないアプリで、chat-ui が落ちずに動き、渡されない操作を出さないこと (chat-ui の試験)。
- 組み込みツールの 4 段 (C2・C6): 下の段が上の段を広げられないこと・作ったばかりのトークンが組み込みツールを出さないこと・ツールの名前だけの `builtin`・知らない名前の `invalid_builtin`・短いトークンの `capabilities` が狭めた組を返すことを、チャットサーバーの試験で見る。G8 では、DiscordMCP が `builtin` で使う組み込みツールを選んで、選ばなかったものが出ないことを実機で見る。

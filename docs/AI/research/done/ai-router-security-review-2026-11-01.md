# AI-Router の、インターネットに開く前のセキュリティの見直し (2026-11-01)

方針 [ai-router-2026-11-01.md](../../plan/done/ai-router-2026-11-01.md) の段 D3 の調査。直し方は別の文書 [ai-router-security-fixes-2026-11-01.md](../../plan/done/ai-router-security-fixes-2026-11-01.md) にある。この文書は事実だけを書く。

## 結論

- **高 (トークン無しで他人のデータが読める・任意のコード実行・外への通信の制限の完全な抜け) は、見つからなかった。**
- 見つかったのは 27 件 (中 6・低 21) と、確かめきれていない 3 件。(11-02 に、3 件は実ブラウザと実測で確かめ、3 件とも欠陥だった: RS-28 中・RS-29 低・RS-30 低。合わせて 30 件 (中 7・低 23)。)
- 中の 6 件のうち、**RS-1・RS-2・RS-3 は、公開の前に直す。** どれも、確認カードと方針という「明示した制御」が、ある道では効かない件。
- RS-4・RS-5・RS-6 は、「変換用の子や yt-dlp・MCP の子が、パーサの脆弱性で乗っ取られた」を前提にした多層防御の穴 (記憶 `security-audit-2026-09.md` の基準で中にそろえた)。乗っ取りそのものを許す欠陥ではない。
- トークン (`air_`・SHA-256・定数時間の比較・失効・`admin`)・短いトークン (署名・期限・親の失効・利用者の分離)・仮置きのファイルの持ち主・ジョブ・窓・ターン・カードの持ち主の確かめは、読んで、使い捨ての `ai_router` で確かめて、欠陥は見つからなかった。

## 範囲と方法

- 対象: `apps/backend-rs/router/`・`router/client/`・`harness/`・`core/src/egress_proxy.rs`・`core/src/converter_sandbox.rs`・`core/src/converter.rs`・`setup/container/92-ai-router.sh` ほかセットアップ・`apps/ai-router-sdk-ts/`・`apps/example-minimal-chat/`・`apps/chat-ui/`・`apps/ai-router-admin/`・`apps/ui-kit/` のうちマークダウン・HTML の描画・`apps/ai-types/`。
- 読んだコミット: HEAD は `104f76b7` (作業ツリーには他の列の書きかけがある。AI-Router の `router/src/engine_info*`・`router/client/src/engines.rs` に未コミットの変更があるが、この見直しの観点には触れない)。
- 方法: 調べ方を 4 つに分けた。
  1. トークン・短いトークン・方針・ファイル・窓・ジョブ・ターン・カード・管理 API・管理画面の配信・CORS・認証の層は、私が読み、使い捨ての `ai_router` (debug ビルド) を別のポート・別の `router.db` で動かして確かめた。
  2. `harness/` の外への通信・外部 MCP・`run_code`・承認・ログは、読み取り専用の調査役に読ませ、結果の主な項目 (HX-1・HX-3・HX-6 ほか) は私が該当行を読み直して確かめた。
  3. セットアップ (ユニット・nftables・Caddy・最初のトークン・ファイルの権限・子の隔離) は別の調査役が読んだ。私は IR-1・IR-2・IR-4・IR-5 の該当行を読み直した。
  4. SDK・例・チャットの部品・管理画面・依存は別の調査役が読んだ。私は AR-FE-1・AR-FE-2 の該当行を読み直した。
- 各件に、**確認 (自分)** (私が該当行を読んだ)・**確認 (読み)** (調査役がコードを読んだ。実行はしていない)・**推測** (条件が配置や外のコードに依る) を付けた。
- 実行して確かめたもの (使い捨てのプロセス、`127.0.0.1`、スクラッチの `router.db`。共有 dev の `rag-ai-router` には触れていない):
  - 管理者の道 (`/admin/tokens`) はアプリのトークンで 403。
  - 短いトークンの署名の改ざん (利用者名の差し替え) は 401。親のトークンを失効させると、その短いトークンも 401。
  - 仮置きのファイルは、預けた利用者だけが 200。同じアプリの別の利用者とアプリ自身のトークンは 404。
  - `OPTIONS` (CORS の事前確認) は 401 で、`Origin` を付けた通常の要求にも `Access-Control-*` は付かない。
  - `/ui/` の配信は、隠しファイル・リンク・`..`・`%2e%2e`・`..%2f` を 404 にする。CSP・`nosniff`・`X-Frame-Options: DENY`・`no-referrer` が付く。

## 影響の大きさの基準

記憶 `security-audit-2026-09.md` のとおり。高は「明示した制御を完全に抜けて、実害のある操作ができる」、中は「境界の違反だが、範囲・前提が限られる」、低は「弱める・多層防御・可用性・文書の食い違い」。パーサや子のプログラムの任意コード実行が前提のものは中にそろえた。

## 見つかったもの

### 中

#### RS-1 yt-dlp のツール (`yt_dlp_info`・`yt_dlp_search`・`yt_dlp_download`) が、確認カードの規則の外にある

- 場所: `router/src/turns/media.rs:212-214` (行の定義。`read(YT_INFO)`・`read(YT_SEARCH)`・`make(YT_DOWNLOAD)`)・同 `:546` 付近 (ホストの `HostToolSpec` に承認の指定が無い)・`harness/src/agent_step.rs:633-659` (カードにする道は読みの確認・`web_search`・`http_request` の 3 つだけ)・`harness/src/tool_spec.rs:58-61` (`ToolClass::Outbound` の説明は「yt-dlp は確認カードを通る」)。
- 事実: この 3 つは、会話が何かを読んだ後でも、`approval_mode: full` でなくても、カードなしで動く。`http_request` と `web_search` は「何かを読んだ後はカード」(SC-51) だが、yt-dlp にはその規則が無い。`yt_dlp_info` の `url` と `yt_dlp_search` の `query` は、そのまま外のサイトに出る。`yt_dlp_download` は公開の URL から `max_file_bytes` まで、最長 60 分取り込む。
- 根拠: RAG-System 本体では、外へ出るツールはカードの道を通った (`ToolClass::Outbound`、`ToolJob::YtDlp`)。AI-Router の docs (`docs/ai-router.md` の「メディアのツールは、確認のカードを出しません」) は、これを意図として書いているが、yt-dlp は「外のサイトへ、モデルの選んだ文字列を出す」点で、メディアの変換とは性質が違う。`router/src/turns/tests.rs:896-925` は、カードなしで動くことを正として見ている。読んだ後の挙動を見る試験は無い。
- 影響の大きさ: **中**。宛先は `EgressProxy` と URL の検査が公開のウェブに絞るので、問題は宛先ではなく、読んだ内容を URL や検索語に入れて出せること (信頼できない内容を読んだ後のモデルが、カードなしで外へ送れる)。前提は、運用者が `[turns] yt_dlp = true` にし (既定は false。セットアップの `AI_ROUTER_YT_DLP`)、トークンが `builtin:web` を許していること。
- 確認 (自分: `media.rs` の行の定義と `offered_by`。調査役: `agent_step.rs`・`tool_spec.rs`・試験)。

#### RS-2 確認の省略 (`approval_mode: full`・`always_allow`) は呼び手の言い分で、トークンの方針にも運用者の設定にも、禁じる手段が無い

- 場所: `router/src/turns/request.rs:89-93` (要求の欄)・`router/src/turns/run.rs:244` (`ApprovalPolicy::asked_for`)・`router/src/turns/settings.rs:145` (`..Settings::default()`)・`core/src/settings.rs:636` (`ai_chat_full_access_enabled` の既定は `true`)・`harness/src/approval.rs:27-52`。
- 事実:
  - RAG-System 本体では、管理者が `ai_chat_full_access_enabled` で全権の確認の省略を止められた。AI-Router のターンは設定を `Settings::default()` で作るので、この値は常に `true` で、`[turns]` にも方針にも、変える欄が無い。
  - 要求の `approval_mode: "full"` を渡すと、`http_request` の POST・外部 MCP の呼び出し・`run_code` など、カードを求めるツールがカードなしで動く。「SC-51 の読んだ後のカード」も同じ道で省かれる。`always_allow` の鍵 (`http_request:<行>:POST:<host>`・`mcp_call:<server>/<tool>`) も呼び手が作れる。
  - 呼び手がブラウザに渡した短いトークン (`docs/ai-router.md`「組み込み」§2 の、アプリ独自のツールを持たない画面) の持ち主は、この欄を自分で選べる。アプリが短いトークンの方針に `tools` を入れたのは「カード付きで使わせる」つもりでも、方針はそれを守らせられない。
  - 例のサーバーは、画面から来る `auto_approve_kinds` をそのまま `always_allow` にしている (`apps/example-minimal-chat/src/server.ts:112`・`chat.ts:322`)。
- 根拠: 上の行。呼び手を信頼するなら (アプリのトークン) 設計どおりだが、方針の目的は「トークンの持ち主が越えられない上限」を運用者が置くこと。
- 影響の大きさ: **中**。「呼び手は信頼される」を前提にすれば低だが、短いトークンをブラウザに渡す使い方 (docs が勧める形の 1 つ) では、方針の `tools` が確認なしの権限になる。
- 確認 (自分: 上の行すべて。調査役 HX-2・AR-FE-6 と同じ結論)。

#### RS-3 SDK の短いトークンは既定では絞られず、例のサーバーはそれを認証なしで配る。文書は「絞ってある」と言っている

- 場所: `apps/ai-router-sdk-ts/src/sessionTokens.ts:217` (`narrow` を書かなければ「アプリと同じ広さ」)・`apps/example-minimal-chat/src/server.ts:137-155, 188-193` (`ChatBackend` を `sessionTokens` なしで作る。`GET /api/short-token` が cookie の持ち主に `airs_…` を返す)・`apps/ai-router-sdk-ts/README.md:139` と `server.ts` のコメント (「short-lived and narrowed」「narrower than the app's」)・`router/src/session_tokens.rs:75-96` (`narrow` は `Narrowing` が空なら `cors_origins` と `admin` を落とすだけ)。
- 事実: 例のターンは `builtin: []` と `app_prompt` でアシスタントの権限をアプリのツールだけに絞っている。しかし、そのサーバーが画面に渡す短いトークンは、アプリのトークンと同じ方針 (モデル・サービス・ツール・ファイルの容量) を持つ。持ち主は、アプリのサーバーを通さず AI-Router の `/v1/turns` などを直接呼び、その絞りを外せる。例の身元は cookie の文字列そのもの (署名なし) で、cookie は最初の `GET /` で誰にでも発行される (RS-25)。
- 根拠: 上の行。例の確かめ (`check.mjs:273-281`) は「短いトークンは別のトークンを作れない」までしか見ていない。
- 影響の大きさ: **中**。例のアプリのトークンの方針は小さい (`llm` と 1 MiB のファイル) ので、例そのものの実害は限られる。ただし、これは手本で、実アプリが写す形。写された先のトークンが広い方針を持てば、その広さが認証なしで配られる。
- 確認 (自分: `sessionTokens.ts`・`server.ts`・`session_tokens.rs`)。

#### RS-4 変換用の子と MCP の子から隠す範囲が、AI-Router 自身の `data_dir` だけ (パーサ RCE 前提)

- 場所: `core/src/converter_sandbox.rs:269-271` (`hide_data_dir_from_converters` は `hidden_for("", Some(data_dir), &[], &[])`)・`router/src/server.rs:68-71`・`setup/container/85-users-and-storage.sh:368-373` (`ai_hiding_units` に `rag-ai-router` が無い)・`harness/src/mcp.rs` の `STDIO_PRIVATE_DEV` (`/dev` を絞るだけで、置き場は隠さない)。
- 事実: バックエンドの変換用の子は、FUSE のマウントの親・データのフォルダ・プール・Drive のキャッシュ・DB を覆われる。AI-Router の子 (ffmpeg・ネットワーク付きの yt-dlp・`ai_router_image`・高解像度化) と MCP の子は、`data_dir` しか覆われない。同じコンテナに RAG-System が同居する既定の形では、RAG-System の置き場は、AI-Router の子から見える。
- 根拠: `hidden.dirs` は `data_dir` の 1 つだけ。AI-Router は RAG-System の設定を知らない。
- 影響の大きさ: **中** (パーサ RCE 前提)。`data_dir` 直下は 0700、FUSE は変換用の uid 範囲を ACL の対象外にするので守られ、実際に露出するのは「モードがホスト任せ (0755 など) のプールの置き場」に限られる。
- 確認 (読み)。実害の大きさは配置に依る (推測)。

#### RS-5 yt-dlp と stdio MCP の子は、ネットワーク名前空間も (MCP は) uid も共有している (パーサ RCE 前提)

- 場所: `core/src/converter.rs:636` (`let netns = if network || become_.is_none() { None } else { empty_network() };`)・`router/src/turns/ytdlp.rs:50-61` (`--proxy` を渡すだけ)・`harness/src/mcp.rs:544-585` (`unshare --mount --ipc` だけ。net も pid も分けない)。
- 事実: yt-dlp の通信が `EgressProxy` を通るのは、yt-dlp 自身が `--proxy` を守るため。`with_network` の子はホストのネットワークにそのまま居り、ループバックも見える。stdio MCP の子は全部 1 つの uid (`rag-mcp`) で、同じネットワークと PID の空間に居る。別のサーバーの `/proc/<pid>/environ` は、同じ uid の間では読める。
- 根拠: 上の行。ループバックの AI サービスの口は、nftables の uid の規則 (`setup/container/90-loopback-guard.sh`) が、変換用の uid から繋がせない (確認 (読み))。ほかのループバックのサービスに同じ規則があるかは、この見直しでは確かめていない。
- 影響の大きさ: **中** (パーサ RCE 前提)。MCP の `env` に別々の秘密を置くと、1 つの乗っ取りが全部に及ぶ。
- 確認 (読み)。

#### RS-6 `rag-ai-router.service` に、封じ込めの指示が 1 つも無い (root・インターネット向け)

- 場所: `setup/container/92-ai-router.sh:194-215` (ユニット本体は `UMask=0077`・`Delegate=yes`・`LimitCORE=0` だけ)。比較: AI サービスのユニットは `ai_unit_sandbox_lines` (`85-users-and-storage.sh:278-295`) の一式を持つ。
- 事実: `NoNewPrivileges`・`ProtectSystem`・`PrivateTmp`・`ProtectKernel*`・`CapabilityBoundingSet`・`RestrictAddressFamilies`・`LockPersonality`・`SystemCallFilter`・`TasksMax`・`MemoryMax`・`LimitNOFILE` が無い。root で動く理由 (子を各自の利用者にする・`Delegate=yes`・AI サービスの cgroup を読む) は `92-ai-router.sh` のコメントにある。同じ形のバックエンドも封じ込めが無いが、AI-Router は外のネットワークに直接向く点が違う。
- 根拠: 上の行。`ai-router-setup-2026-11-01.md` の判断欄が「公開の前の見直し (D3) の対象」と書いている。
- 影響の大きさ: **中** (パーサ RCE 前提。外向きの HTTP・JSON・multipart を読む root のプロセスに、封じ込めの層が無い)。コンテナが非特権の LXD ならホストの root までは届かない (推測。未確認)。
- 確認 (読み)。

### 低

#### RS-7 仮置きの容量: トークンごとの上限が全体の上限と同じ値で、1 つのトークンが他の持ち主のファイルを追い出せる

- 場所: `router/src/files.rs:527-541` (全体の上限を超えると、持ち主を問わず最古から消す)・`setup/lib/ai-services.sh:94` (`rag-system` のトークンの `files_bytes` は 20 GiB)・`router/src/config.rs:21` (`total_mb` の既定は 20480)。
- 事実: 1 つのトークンが自分の割り当ての中で全体を埋めると、ほかのトークンのファイルとジョブの出力が期限の前に消える。試験 `past_the_stores_limit_the_oldest_go` も「持ち主を問わず」を正としている。
- 影響の大きさ: **低** (可用性だけ。内容は漏れない)。複数のアプリが 1 つの AI-Router を使う形で現実になる。
- 確認 (自分: `files.rs`。調査役: セットアップの値)。

#### RS-8 仮置きの受け取り: 同時のアップロードの量に上限が無い。ツールの作ったファイルの `Content-Type` は拡張子から決まる

- 場所: `router/src/files.rs:395-415` (`spool`・`receive`。容量は、取り込みの時に数える)・`router/src/api.rs:132` (`POST /v1/files` の経路に、同時数の制限・要求の回数の制限が無い。`limits.admit` を呼ぶのは `calls.rs`・`completion.rs`・`embeddings.rs`・`turns/run.rs` だけ)・`harness/src/code_sandbox.rs:302-322` (`mime_for` が `.svg` を `image/svg+xml` にする)・`router/src/file_api.rs:103` (`GET /v1/files/{id}/content` は記録の `mime` を `Content-Type` にする)。
- 事実:
  - 受け取り中の一時ファイルは、1 ファイルあたり `min(max_file_mb, files_bytes)` まで、要求ごとに別々に書かれる。同時の要求の数に上限が無く、全体の `total_mb` は取り込みの時にしか効かないので、一時の領域は、同時の数だけ膨らめる。
  - アップロードの種類は先頭のバイトで決める (docs どおり) が、ツール (`run_code` など) が作った出力は、ツールの言う `mime` のまま記録される。`docs/ai-router.md` の「種類は中身から決めたもの」は、出力のファイルには当たらない。`nosniff`・`attachment` と Bearer が要るので、AI-Router の応答だけで、ページとして開くことはできない。アプリが中身を自分のオリジンから再配信するときに、受け取った `Content-Type` をそのまま使うと、ページとして開かれる。
- 影響の大きさ: **低** (前者は有効なトークンが要る。後者は再配信するアプリの実装に依る)。
- 確認 (自分)。

#### RS-9 短いトークン: 1 つずつの失効が無い・署名の鍵の入れ替えが無い・回数と同時数をアプリの全利用者で分け合う

- 場所: `router/src/session_tokens.rs:180-197` (`verify`)・`router/src/db.rs:63-75` (`session_key`)・`router/src/limits.rs` (数えるのは `token.id`)。
- 事実:
  - 短いトークンは保存しないので、期限 (最長 24 時間) の前に 1 つだけを失効させる道が無い。止める道は親のトークンの失効 (アプリ全体が止まる) だけ。
  - 署名の鍵は `router.db` の `secrets` に 1 つ。入れ替える管理の道 (CLI・API) が無い。鍵が漏れたときは、行を手で消すしかない。
  - 同時実行の数 (`concurrency`) と 1 分の回数 (`rate_per_minute`) は親のトークンの数えで、同じアプリの利用者の 1 人が、全員の枠を使い切れる。
- 影響の大きさ: **低**。ブラウザに渡した短いトークンが漏れる・濫用される形で効く。
- 確認 (自分)。

#### RS-10 RAG-System → AI-Router の URL が、ループバックでない `http://` を受ける

- 場所: `core/src/settings.rs:380-388` (`http_url_or_empty`)・`setup/host/70-summary.sh:34` (平文の警告は AI ノードの完了表示にしか出ない)。
- 事実: `ai_router_url` は `http://` なら、どの host でも通る。管理者が別の機械の AI-Router を平文で指すと、トークン (`air_`) と利用者のデータが平文で流れる。クライアントはリダイレクトを追わない (`core/src/http.rs`。これは安全側)。docs は「別の機械は HTTPS」と書くが、検査は無い。
- 影響の大きさ: **低** (運用者の設定の誤り。既定は `http://127.0.0.1`)。
- 確認 (自分・読み)。

#### RS-11 Ollama の口 (11434) だけ、「持ち主のユニットだけが待ち受けられる」表が無い

- 場所: `setup/container/90-loopback-guard.sh:97` (`write_owner_guards` は `runtime` が `ai-worker`・`whisper` のサービスだけに表を作る。`deploy/ai-services.json` の ollama の `runtime` は `ollama`)。
- 事実: ai-worker・whisper・埋め込みサーバー・AI-Router には「ユニットが止まっている間に別の uid が口を取らない」表があるが、Ollama にはあるのは接続できる uid の制限 (`rag_guard_ollama`) だけ。root の AI-Router は、11434 を先に待ち受けた別の uid の偽サーバーにも繋がる。
- 影響の大きさ: **低** (前提は、コンテナの中の別の uid の乗っ取りと、Ollama の停止の時間)。
- 確認 (読み)。

#### RS-12 `rag-system` のトークンの方針が広く、同じトークンが index worker (`rag-index`) にも渡る

- 場所: `setup/lib/ai-services.sh:92-95` (`ai_router_app_policy`)・`apps/backend-rs/src/api/config.rs:11-20`・`apps/backend-rs/src/workers/rag_index_worker/config.rs:112`。
- 事実: 方針は全モデル・全 11 サービス・`builtin:agent`・`media`・`web`・`generate`・`code`・`rate_per_minute` 6000・`files_bytes` 20 GiB (`admin` と `external_providers` は付かない)。index worker は内部のトークンでバックエンドの設定 (秘密込み) を読み、同じ `ai_router_token` で AI-Router を呼ぶ。バックエンドはターンごとに自分で `builtin` を絞るので、トークンが広いのは意図どおりだが、index worker (root でない常駐のプロセス) はその絞りの外から、同じ広さを持つ。
- 影響の大きさ: **低** (前提は index worker の乗っ取り。そのとき web 検索・エージェント・コード実行 (docker のあるノード)・20 GiB の領域まで使える)。
- 確認 (読み)。

#### RS-13 認証の前に絞りが無い (無効なトークンでも毎回、全トークン行の読み出し)。失敗のログも無い

- 場所: `router/src/api.rs:181-205` (`authenticate`)・`router/src/tokens.rs:119-123, 176-196` (`all`・`live_by_id`・`authenticate` が全行を読み、方針の JSON を読み、全部を比べる)・`router/src/db.rs` (接続は 1 本の Mutex)・`setup/container/80-caddy.sh:18-44` (`request_body`・`timeouts`・レート制限・`log` が無い)。
- 事実: 要求の認証は、毎回 `spawn_blocking`・全トークン行の読み出し (失効したものを含む)・接続のロックを取る。回数の制限は認証の後 (トークン単位)。クライアントの IP を使う制限はルーターにも Caddy にも無い。拒否・失敗のログが無いので、運用者から総当たりや大量の無効な要求が見えない。
- 影響の大きさ: **低** (256 ビットの乱数なので総当たりは成り立たない。無効なトークンを大量に送られたときの CPU とロックの競合による可用性。トークンの数が増えるほど 1 要求の費用も増える)。前に置く TLS プロキシで絞る前提なら緩和される (推測)。
- 確認 (自分・読み)。

#### RS-14 `AI_ROUTER_EXTRA_TOML` が、セットアップの検査を通らずに `listen`・`data_dir`・`public_url` を書き換えられる

- 場所: `setup/container/92-ai-router.sh:62-110, 131-151` (同じキーは EXTRA が勝つ)・検査は `setup/host/20-config.sh:236-241` (`AI_ROUTER_DATA_DIR` だけ)。
- 事実: `listen` を `0.0.0.0` にすると、`owner-router.nft` の持ち主表と Caddy の `/ui/`・`/admin/` の遮断の外から届く。`Config` はループバックを強制しない。`data_dir` も、20-config.sh の検査を通らずに隠せない場所にできる。
- 影響の大きさ: **低** (運用者が自分で書く値。うっかりの安全網が無い)。
- 確認 (読み)。

#### RS-15 `AI_ROUTER_DATA_DIR` の検査が、必要な場所の「親」を見ていない

- 場所: `setup/host/20-config.sh:238-241`・`setup/container/92-ai-router.sh:27` (`install -d -m 0700`)・`core/src/converter_sandbox.rs` の `may_cover`。
- 事実: 検査は `/opt/rag-system/*`・`/usr/*` などの配下だけを弾く。`/`・`/var`・`/var/lib`・`/opt` のような親は弾かず、`/var/lib` を指すと `install -d -m 0700` がその権限を変え、`may_cover` が「必要な場所を含む」ので子からも隠さない。
- 影響の大きさ: **低** (運用者の誤設定。既定は安全)。
- 確認 (読み)。

#### RS-16 `http_request` の見出しの拒否の表が、前後に空白のある名前を通す

- 場所: `harness/src/http_request.rs:96-106` (`header_refused(name)` は生の名前を見る)・`:145` (呼び出し)・`:154` (`HeaderName::from_bytes(name.trim())` は空白を除いてから作る)。
- 事実: `" Host"`・`"Cookie "`・`" Transfer-Encoding"`・`" X-Forwarded-For"` などは、拒否の表をすり抜けて、空白を除いた名前で送られる。試験 (`:530`) は完全一致の名前しか見ていない。
- 影響の大きさ: **低**。宛先は `EgressProxy` が検査した公開の IP に固定されるので、私設網には届かない。影響は、同じ宛先の中の Host の差し替えと、枠組みの見出し。
- 確認 (自分・読み)。

#### RS-17 `http_allow_hosts`: 広すぎる指定の検査が無い。許した host からの転送が許可の外へ出る

- 場所: `harness/src/http_request.rs:197-218` (`host_is_allowed`・`needs_card` は最初の URL の host だけを見る)・`:363-374` (リダイレクトの各ホップは URL の検査だけで、許可の再判定が無い)・`router/src/config.rs:411`。
- 事実: (a) `*.com` や、複数の利用者が使う接尾辞 (`*.github.io` など) も通り、すべてのサイトが「許した host」になる。(b) 許した host への GET は、何かを読んだ後でもカードにならない (意図どおり)。その host に別のサイトへ転送する道があると、転送先は許可の再判定を受けない。
- 影響の大きさ: **低** (運用者の設定に依る。(b) は許した host が転送の道を持つときだけ)。
- 確認 (読み)。

#### RS-18 stdio MCP の子は、ルーターの環境変数を継ぐ。コメントは「空にする」と言っている

- 場所: `router/src/config.rs:381-384` (`environment_names: Vec::new()`、コメントは「the launcher empties the server's environment」)・`harness/src/mcp.rs:544-557` (`env -u <名前>` を、渡された名前の分だけ付ける)。
- 事実: 名前の一覧が空なので `env -u` が 1 つも付かず、子はルーターの環境をそのまま継ぐ。コメントはコードの事実と合っていない。ルーターが環境変数を読まないことと、ルーターの環境に今あるのは `RAG_DATA_DIR` と `MALLOC_ARENA_MAX` だけ (`92-ai-router.sh:166-169`) なので、いま漏れる秘密は無い。本体 (`src/ai_chat/loop_tests/mcp.rs:303, 528`) の試験は、名前を渡した場合しか見ない。
- 影響の大きさ: **低** (運用者が `EnvironmentFile` などに鍵を足すと、すぐ漏れる)。
- 確認 (自分: 両方の行。調査役: 試験)。

#### RS-19 公開のアドレスの判定 (`is_public_address`) の IPv6 に、変換方式の接頭辞が抜けている

- 場所: `core/src/egress_proxy.rs:60-76`。
- 事実: `2002::/16` (6to4)・`2001::/32` (Teredo)・`64:ff9b:1::/48` を公開として扱う。`::ffff:a.b.c.d`・`::a.b.c.d`・`64:ff9b::/96`・ULA・リンクローカルは弾かれている。試験 (`:372`) にも無い。
- 影響の大きさ: **低** (ホストに 6to4・NAT64 への経路があるときだけ、私設の IPv4 に届く)。
- 確認 (読み)。

#### RS-20 サブエージェントの確認待ちが、秘密の見出しを伏せずにイベントへ出る

- 場所: `harness/src/subagent.rs:362` 付近 (`StepEnd::Pending` で `result.into_event()` をそのまま送る)・伏せる処理は `harness/src/turn_loop.rs:296` (`pending_for_screen`。親の確認待ちにだけ掛かる)。
- 事実: 子のエージェントが `http_request` を確認待ちにすると、`Authorization` などの見出しの値が `tool_result` とその後のカードに載る。親の確認待ちでは伏せられる (`http_request.rs:244` の試験)。
- 影響の大きさ: **低** (見るのは同じトークンの呼び手の画面とイベントの記録 (10 分保持) だけ。設計の意図とのずれ)。
- 確認 (読み)。

#### RS-21 `run_code` の同時数の上限と、ファイルの分け方が、トークンごとでない

- 場所: `harness/src/code_sandbox.rs:98-142` (`sandbox_gate` はプロセス全体、`per_user_limit` は uid ごと)・`router/src/turns/users.rs` (uid は「トークン/end_user」の名前ごとに採番)・`router/src/turns/ports.rs:238-248` (`find` は uid を見ず、トークンの全ファイルを返す)。
- 事実: 呼び手が `end_user` を変え続けると「1 人あたり」の上限を実質で外せる。プロセス全体の枠は、1 つのトークンで使い切れる。同じトークンの `end_user` の間では、ファイルの id (乱数) を知っていれば読める。
- 影響の大きさ: **低** (可用性と、同じアプリの利用者の間の分離の話。トークンをまたぐ分離は保たれている)。なお `[turns] code_sandbox` の既定は false。
- 確認 (読み)。

#### RS-22 ターンの記録 (`trace`) の既定の場所が共有の `/tmp`

- 場所: `router/src/config.rs:377` (`std::env::temp_dir().join("ai_router_chat_trace.log")`)・`harness/src/trace.rs:104-122` (`O_NOFOLLOW` が無い)・`:196-216` (`include_text = false` でも、文字列を `preview_chars` (既定 240) まで残す)。
- 事実: 記録は既定で無効。有効にして `path` を書かないと、`/tmp` の固定の名前に書く。ルーターは root で、ユニットに `PrivateTmp` が無い (RS-6)。本文とツールの結果の先頭 240 字が残る。
- 影響の大きさ: **低** (前提は、記録の有効化と `path` の省略)。
- 確認 (読み)。

#### RS-23 「何かを読んだ後はカード」の判定 (`has_read`) の入力が、呼び手の送る `messages` と宣言に依る

- 場所: `router/src/turns/run.rs:261`・`harness/src/agent_step.rs:586`。
- 事実: 呼び手が過去のターンから `tool` のメッセージを落として送る・読んだ内容を返すツールの `reads` を `false` のままにする、と、読んだ後のカード (SC-51) が掛からない。
- 影響の大きさ: **低** (呼び手の実装に依る。SDK と docs が「`tool` のメッセージはそのまま返す」「読むツールは `reads: true`」を書いていない)。
- 確認 (読み)。

#### RS-24 チャットの部品: `unsupportedTransport` の `attachmentUrl` が描画の途中で投げる

- 場所: `apps/chat-ui/src/unsupportedTransport.ts:5, 40` (`attachmentUrl: unsupported`。投げる関数)・`apps/chat-ui/src/chatImagePolicy.ts:35` (`isChatImageSrc` は同じオリジンでクエリの無い URL に対して `attachmentUrl('_')` を呼ぶ)・`apps/ui-kit/src/markdown/GrowiMarkdownPreview.tsx:693`・`apps/example-minimal-chat/public/chatTransport.js` (上書きしていない)。`chat-ui`・`ui-kit` に `ErrorBoundary` は無い。
- 事実: `attachmentUrl` を持たない transport (例) で、モデルの答えに `![](/x.png)` のような同じオリジンの画像があると、描画中に例外が出て、チャット全体が消える。メッセージは保存されるので、その会話を開くたびに再発する。外部のオリジンの画像・クエリのある URL は手前で `false` になり、落ちない。
- 影響の大きさ: **低** (自分のタブだけ。会話の一覧から別の会話は選べる。ただし、モデルの普通の出力、または外から注入された出力で起きる。調査役は中としたが、他の利用者に及ばず、内容も漏れないので低にした)。
- 確認 (自分: `chatImagePolicy.ts`・`unsupportedTransport.ts`。調査役: 描画の道)。実行はしていない。

#### RS-25 例のサーバー: 認証が無く (身元は署名の無い cookie)・`SameSite=Strict` で身元が作り直され・データの置き場が追跡から外れていない

- 場所: `apps/example-minimal-chat/src/server.ts:167-171, 182-187, 203-206, 266, 327`・`apps/example-minimal-chat/.gitignore`。
- 事実:
  - 身元は cookie の文字列 (`[A-Za-z0-9-]{8,64}`) で、署名も検証も無く、誰でも任意の身元で会話とノートを作れる。会話数・本文・短いトークンの数に上限が無い (`SessionTokens` は 1,000 件を超えると毎回全件を走査する)。
  - `SameSite=Strict` の cookie は別サイトからの最上位ナビゲーションで送られず、`GET /` が新しい身元で上書きするので、以前の会話に届かなくなる。
  - 既定のデータの置き場 (`apps/example-minimal-chat/data`) は `.gitignore` に無い。
- 影響の大きさ: **低** (例のサーバー。既定の host は `127.0.0.1`。そのまま公開するとディスクとトークンの使用量を誰でも増やせる)。
- 確認 (読み)。

#### RS-26 SDK の小さな欠陥: 会話の保存先の名前が単射でない・トークンを列挙できるプロパティで持つ

- 場所: `apps/ai-router-sdk-ts/src/store.ts:157-161, 195-205`・`client.ts:409`・`sessionTokens.ts:230`。
- 事実:
  - `JsonFileConversationStore`: 安全でない持ち主は `u-<hex>` に写され、安全な持ち主 `u-<別の hex>` と同じディレクトリに入る。`load` は持ち主を確かめるので読みは隔離される。`remove` は持ち主を確かめない (消すには相手の会話の id が要る)。63 バイトを超える安全でない持ち主は例外になり、その利用者は保存が使えない。
  - `AiRouterClient` と `SessionTokens` は、トークンを TS の `private` で持つだけで、実行時は普通のプロパティ。`console.log`・`util.inspect`・`JSON.stringify`・エラー報告ツールの直列化でトークンが出る。SDK 自身は出力しない。
- 影響の大きさ: **低**。
- 確認 (読み)。

#### RS-27 文書と表示の食い違い

- 内容:
  - `docs/ai-router.md` の「ファイルの仮置き」の「種類は中身から決めたもの」は、ツールの作った出力に当たらない (RS-8)。
  - 同じ文書の `cors_origins` は「まだ何も制御しません」。実際、AI-Router は `Access-Control-*` を一切出さず、事前確認の `OPTIONS` も認証の層で 401 になる。ブラウザからの別オリジンの直接の呼び出しは、いまは成り立たない (安全側)。方針の欄は検査されて保存されるのに効かない。
  - SDK の README と例の `server.ts` のコメントは、短いトークンが「絞ってある」と書く (RS-3)。
  - `docs/setup.md:205` の表は、AI サービスと Ollama の口に `rag-index` も繋げると書くが、スクリプト (`90-loopback-guard.sh:322-325, 70-80, 115-125`) では AI サービスの口は root だけ、Ollama は root と ollama だけ (docs より実際が厳しい)。
  - AI ノードの完了表示 (`setup/host/70-summary.sh:113-122`) は、`AI_ROUTER_ADMIN_PUBLIC=false` でも `Admin screen: $router_url/ui/` と出す。full ノードで `AI_ROUTER_PUBLIC=true` かつ `http://` の公開 URL のとき、平文の警告 (`print_ai_router_plain_http_warning`) が出ない。
- 影響の大きさ: **低**。
- 確認 (自分・読み)。

### 確かめきれていなかったもの (2026-11-02 に実ブラウザと実測で確かめた。結果は下)

- **U-1 シミュレーションの枠と WebRTC → 欠陥 (RS-28、中)**。`apps/chat-ui/assets/simulation-frame.html` と同じ方針 (`sandbox allow-scripts; default-src 'none'; …`) をヘッダで付けた頁を headless Chrome 139 で開き、頁の中で `new RTCPeerConnection({iceServers: [{urls: 'stun:127.0.0.1:3478'}]})` を作って `createOffer`・`setLocalDescription` を呼ぶと、手元の UDP の待ち受けに STUN の要求 (20 バイト、マジッククッキー `2112a442`) が 5 回届いた。`default-src 'none'` も `sandbox` も WebRTC の ICE を止めない。`webrtc 'block'` を足しても Chrome 139 は無視する (実装していない)。TURN の `username` に任意の文字列を入れられるので、枠の中のページが知っていること (モデルがページに書き込んだ内容) を、利用者が「実行」を押したときに外へ送れる。README・方針・注釈の「何にもつながらない」は、WebRTC について事実と違う。
- **U-2 数式の変換の正規表現と KaTeX の寸法 → 欠陥 (RS-29、低)**。`convertMathDelimiters` の遅延量指定の正規表現は、閉じの無い `\[` の列で二乗の時間になる。実測 (Node): `\[` を 20,000 個 (40,000 字) で 90 ms、40,000 個 (80,000 字) で 361 ms、2 倍ごとに約 4 倍。800,000 字なら約 40 秒で、ストリームのチャンクごとに掛かる (自分のタブが固まる。内容は漏れない)。KaTeX は `maxSize`・`maxExpand` を渡しておらず、`\rule{1000em}{1000em}` の箱の大きさに上限が無かった。
- **U-3 ツールのトレースの外部リンクのスキーム → 防御の穴 (RS-30、低)**。`ToolTraceView` の検索画像の `href` は、検索が返した `page_url`・`image_url` をそのまま入れる。React 19 が `javascript:` を止めるのは React の備えで、チャットの検査ではなく、試験も無かった。`data:` などは React も止めない (ブラウザの最上位の移動の制限に頼る)。クリックが要る。
- **RS-24 の実ブラウザでの確認**: 例 (`apps/example-minimal-chat`) の `check.mjs` に「同じオリジンの画像を含む返答」の確かめを足し、直す前の `chat-ui` では `ChatTransportError` が描画中に投げられて 2 件が落ち (新しい確かめと、コンソールの例外の確かめ)、直した後は全 14 件が通った。

## 確かめた範囲 (欠陥なし)

観点ごとに、見つけられなかったものを残す。

- **トークン**: `air_` + 32 バイトの乱数 (`OsRng`)・保存は SHA-256 の 16 進だけ・全行を定数時間で比べてから失効を見る・`Secret` の `Debug` は伏せる・名前は生きている間 1 つ・秘密が出るのは作る答えと CLI の標準出力だけ (標準エラーには id だけ)。管理 API は、自分自身の失効と `admin` を外すことを断る (`own_token`)。長すぎるトークンは読まない。拒否は常に同じ 401。
- **短いトークン**: 署名は HMAC-SHA256 (32 バイトの鍵)・定数時間で比べる・期限・毎回、親が生きているかを見て、**その時の**親の方針で狭め直す (改ざん・期限切れ・親の失効は実際に 401)。短いトークンは短いトークンを作れず、`admin`・`cors_origins` を持たない。狭める道 (`narrow`) は、広げる要求を `narrowing_widens` で断る。`end_user` の `/` と制御文字を断る。利用者の持ち主は `<トークン id>/<end_user>` で、実際に別の利用者・アプリ自身から見えない。
- **方針の抜け**: `tools`・`mcp_servers`・`services`・クラス・同時数・容量は、`builtin` や窓・ジョブ・ファイルの道で広がらない。要求の `builtin` は方針の内側を狭めるだけ (`TurnPolicy::tool_policy`。名前の無い提供元は off、`true` でも方針が off のものは on にならない)。カードを実行する時にも、スイッチと方針を再確認する。狭める道は狭めるだけ (`policy.cors_origins` を空に、`admin` を false に)。未解決は RS-2 (確認の省略) だけ。
- **仮置きのファイル**: 持ち主の確かめは `owner_of` の 1 か所で、取得・一覧・削除・ジョブの入力・ターンの入力・覚え書きのどれもそれを通る (使い捨てのプロセスで実際に確かめた)。他のトークンの id は「無い」と同じ 404。id は 96 ビットの乱数。種類は先頭のバイトで決める (アップロード)。名前は表示用に整え、保存の名前にしない (実体は SHA-256 の名前)。一時ファイルは乱数の名前・0600。パス・並行の取り込みは、DB の 1 本の接続の中で直列化される (`remove_row` と `commit_in`)。ダウンロードは `attachment`・`nosniff`・見出しの名前を ASCII に整える。
- **ジョブ**: id は 96 ビットの乱数。取得・一覧・削除は持ち主の絞り込み付き。
- **窓**: id は 64 ビットの乱数だが、更新・返却・使用はすべて持ち主のトークン id を照合する (他のトークンの窓は `window_required`)。
- **ターンとカード**: ターンの持ち主はトークン (と短いトークンの利用者)。`stream?after=`・`stop`・`host-results`・`decisions` はすべて持ち主を見る。カードの id は UUIDv4 で、保存は持ち主・期限付き。取り出しは原子的に消す。ほかの持ち主は `Forbidden`・別のターンのカードは断る。呼び手のツールのカードは、`HOST_TOOL_KIND` の型で組み直され、呼び手が `kind`・`operation_id` を指せない (`own_card` は同じプロセスのホストだけ)。「常に許可」の鍵に `host:app:` を前置し、組み込みの鍵とぶつからない。`operation_ref` はカードの中で保たれ、実行の時に呼び手へ戻る (突き合わせは呼び手の仕事で、SDK が確かめている)。ターンの途中でトークンが失効すると止まる。
- **外への通信**: `http_request` は URL の検査 (スキーム・認証情報・先頭が `-`・標準ポートだけ・リテラルの IP の公開判定)・`EgressProxy` (名前を 1 回だけ引き、全アドレスを検査し、検査したアドレスにだけ繋ぐので DNS の再束縛は成り立たない。CONNECT と絶対形式の HTTP の両方)・リダイレクトは GET と HEAD だけ最大 5 回、各ホップを検査・応答は 1 MB まで・gzip の展開は無効・GET と HEAD 以外は常にカード。yt-dlp は同じ `public_web()` の中継・引数は `--` で区切り・形式と拡張子を絞る・環境は空・専用の uid。`ai_router_image` と高解像度化はネットワークなし。
- **外部 MCP**: 定義 (`command`・`args`) は設定ファイルだけが出どころで、ターンの要求には書けない。root の時は `rag-mcp` に落とす。`readOnlyHint` は承認の省略に使われない (並列の実行と再送だけ)。承認は既定で必須で、承認後に公開名が指す先の一致を確かめる。方針の `mcp_servers` を呼び出しと承認後の実行の両方で見る。MCP の結果は承認の省略に使えない。
- **`run_code`**: `--network none`・`--read-only`・`--user 65534`・`--cap-drop ALL`・`no-new-privileges`・pids・メモリ・CPU・`--tmpfs`・環境は 2 つだけ・マウントは実行ごとの tmpfs だけ。出力の取り込みは終了後・直下の通常ファイルだけ・`O_NOFOLLOW`・上限付き。ルーターでは保存の道が無い (`NoStorage`)。
- **ログ**: 本文・プロンプト・ファイル・トークンを `tracing` に書く所は見つからなかった。トレースは既定で無効で、認証情報らしい見出しは伏せる。
- **管理 API と管理画面**: `/admin/*` は `admin_only` の層に入る。トークン・ハッシュを返さない。表の鍵は `""` で返す。管理画面の配信は、パスの検査 (`..`・隠しファイル・リンク)・CSP・`nosniff`・`X-Frame-Options: DENY`。トークンはそのタブの `sessionStorage` だけ。認証は `Authorization: Bearer` だけで cookie を使わないので CSRF の余地が無い (`credentials: 'omit'`)。`dangerouslySetInnerHTML`・`innerHTML`・データ由来の `href` が無い。
- **CORS**: AI-Router は `Access-Control-*` を出さず、事前確認も 401 (使い捨てのプロセスで確かめた)。別オリジンのページから直接の呼び出しは成り立たない。実装するときの注意は方針に書いた。
- **セットアップ**: 既定は `AI_ROUTER_PUBLIC=false`・`AI_ROUTER_ADMIN_PUBLIC=false`・`PUBLIC_BIND_ADDRESS` は必須。Caddy は `/ui/`・`/admin/` を外へ出さず、パスの正規化 (`//`・`..`・`%61dmin`・大文字) でも 404 (Caddy の仕様に依る。インストール済みの Caddy は見ていない)。AI-Router は `X-Forwarded-*` もクライアントの IP も読まない。最初の管理トークンは `{"admin": true}` だけで、標準出力を変数に入れ、完了表示に 1 回だけ出す。ファイル・ログ・`ps` には出ない。`rag-system` のトークンは `umask 077`・0700 のフォルダの 0600。`ai-router.toml`・`ai-router.env` は 0600 の root。`router.db`・`data_dir` は 0600・0700 (`-wal`・`-shm` も)。ユニットは `UMask=0077`・`LimitCORE=0`。AI-Router の口は持ち主の表 (`rag_own_router`) と出力側の `skuid` の二段で、AI サービスの口は root だけ。AI ノードの公開は AI-Router の 1 サイトだけ。外向きの HTTP クライアントはリダイレクトを追わない。
- **チャットの部品・SDK・例**: 画像の方針・サニタイズの表 (`className` の許可リスト・`picture`・`source` の除外・`href` の変換)・DOMPurify を通した SVG・KaTeX は `trust: false`・`eval`/`new Function` が無い・Mermaid の枠は sandbox・不透明な origin・`event.source` と `origin` の検査・シミュレーションの枠は `allow-scripts` だけ (`allow-same-origin` が無い)・`<ai-chat>` の属性は許可リスト・SDK は `Authorization` を `baseUrl` にだけ送る・`mcpHostTools` は `shell: false` と許可した環境変数だけ・例の静的ファイルは固定の表・例は非 GET の `Origin` を検査・`save_note` はカードに出した内容と違うものを保存しない (`operationRef`)。
- **サプライチェーン**: D1 と F6d は外の依存を増やしていない (`pnpm-lock.yaml` に足されたのは importer の 2 つで、版は既存と同じ)。公式の MCP SDK は意図して採らなかった。ロックには integrity ハッシュがある。依存のビルドスクリプトを許す印は無い。Rust 側は、新しい依存 (`hmac`・`subtle`・`base64`・`rand` など) の版を `Cargo.lock` で固定している。

## 確かめられなかった範囲

- インストール済みの Caddy の実際の振る舞い (パスの正規化・`X-Forwarded-*` の上書き)。仕様からの推測。
- 実機の AI ノード (`RAG_NODE_ROLE=ai`) の実インストールと、公開の口 (LXD の proxy → Caddy → AI-Router)。コンテナが非特権の LXD かどうか。
- `cargo audit`・`pnpm audit` の実行 (このホストに `cargo-audit` が無く、CI は課金の事情で動かない)。依存の既知の脆弱性は、この見直しで見ていない。
- (実ブラウザでの確かめは、11-02 に済ませた。上の U-1〜3 と RS-24)
- `run_code` の docker の実行 (引数を読んだだけ)・yt-dlp と stdio MCP の実行・ループバックのほかのサービス (バックエンドなど) に対する nftables の規則が、変換用の uid から繋げないこと。
- 共有 dev の `rag-ai-router` への操作 (管理トークンの作成を含む) はしていない。
- 同時のアップロードによる一時の領域の膨らみ (RS-8) は、読みだけで、実負荷では確かめていない。
- RAG-System 側の `RouterClient` の失効の確認の道 (401 で前の答えを消す) は、docs の記述と `router/client` の読みまで。
- 範囲外で見えたこと: `pnpm-lock.yaml:5420-5421` の `webworkify-webpack` は GitHub の codeload の tarball で integrity ハッシュが無い (frontend-web の既存の依存)。`<ai-chat>` が埋め込み先のページのブラウザの拡大 (`Ctrl` と `+`・`-`・`0`) を止める (`ui-kit/src/shortcuts/ShortcutProvider.tsx:81-92`。アクセシビリティで、セキュリティではない)。

## 件数

| 影響の大きさ | 件数 | 項目 |
| --- | --- | --- |
| 高 | 0 | |
| 中 | 6 | RS-1〜6 |
| 低 | 21 | RS-7〜27 |
| 未確定 | 0 | U-1〜3 は 11-02 に確かめ、RS-28 (中)・RS-29 (低)・RS-30 (低) になった |

## 直した状況 (2026-11-02)

直した内容と確かめ方は [prs/ai-router-security-fixes-2026-11-01.md](../../prs/ai-router-security-fixes-2026-11-01.md)、進捗は方針 [ai-router-security-fixes-2026-11-01.md](../../plan/done/ai-router-security-fixes-2026-11-01.md) の表にある。

- 直した (2026-11-02): RS-1〜30 の全部。RS-5 のうち MCP の子の uid とネットワークの分離だけは、サーバーごとの uid が要る別の段なので残した (PID の空間は分けた)。RS-28 (枠の WebRTC) は、ブラウザが止められないので、初めて見るシミュレーションをコードを開いて出す UI で受けた。
- 残り: 実機が要る関門 (`cargo audit`・`pnpm audit`・インストール済みの Caddy・実機の AI ノード)・MCP の uid・Caddy の `read_header`・RAG-System 本体の許可ホストの検査。[ai-router-security-review-remaining-2026-11-02.md](../open/ai-router-security-review-remaining-2026-11-02.md) と [ai-router-security-fixes-remaining-2026-11-02.md](../../plan/open/ai-router-security-fixes-remaining-2026-11-02.md)。

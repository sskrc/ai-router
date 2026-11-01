# AI-Router のセキュリティの見直しの直し (2026-11-01)

元の調査: [ai-router-security-review-2026-11-01.md](../../research/done/ai-router-security-review-2026-11-01.md) (RS-1〜27・U-1〜3)。全体の方針: [ai-router-2026-11-01.md](../open/ai-router-2026-11-01.md) の段 D3。

結論: **RS-1・RS-2・RS-3 は、AI-Router をインターネットに開く前に直す。** ほかは段の順に直す。高は見つからなかったので、公開を止める項目は無いが、この 3 つは「方針とカード」という明示した制御が効かない道なので、先に直す。

この文書は、見直し (D3) の方針と、直した記録の進捗表である。1 件直して検証が通るごとに、下の表の「状態」に ✅ と確かめ方を書いた (まだ直していない行には書かない)。

**2026-11-02 に、実機が要る関門と、MCP の子の uid の分離を除いて、全部直した。** 済んだ分はこの文書 (`done/`) に残し、残りは [ai-router-security-fixes-remaining-2026-11-02.md](../open/ai-router-security-fixes-remaining-2026-11-02.md) に分けた。

## 決めること (推奨つき)

実装の手間でなく、出来上がりの質で選ぶ。

1. **RS-2 の置き場。** 確認の省略 (`approval_mode: full` と `always_allow`) を、トークンの方針の新しい欄 `skip_confirmation` (真偽値、**既定は false**) で許すかどうかにする。推奨: これ。理由は、呼び手を信頼するかどうかは、トークンごとに運用者が決めることだから。`rag-system` のトークン (セットアップ) には、本体のチャットが今までどおり使えるよう、`true` を書く。短いトークンの狭め (`Narrowing`) は、この欄を `false` にだけできる (広げられない)。機械ごとの `[turns]` の switch は足さない (方針と二重になる)。
2. **RS-1 の形。** yt-dlp を、RAG-System 本体と同じ「外へ出るツールはカードの道」に戻す。`yt_dlp_info`・`yt_dlp_search` は、何かを読んだ後はカード (`web_search` と同じ規則)。`yt_dlp_download` は、常にカード。推奨: これ。理由は、ダウンロードは外のサイトへの要求であり、ファイルの容量・時間 (最長 60 分) も使うから。
3. **RS-3 の形。** SDK の `SessionTokens` は、`narrow` を**必須**にする (アプリのトークンと同じ広さで配りたいときだけ、`narrow: 'inherit'` と明示する)。例のサーバーは `narrow` を明示し、画面が使わないなら `/api/short-token` を消す。推奨: これ。
4. **RS-4 の置き場。** 子から隠す場所の一覧を、`ai-router.toml` の `hide_paths` (絶対パスの配列) で受ける。セットアップは、同居する RAG-System のマウントの親とプールの親を書く。推奨: これ。理由は、AI-Router が RAG-System の設定を知らない構造は変えず、運用者かセットアップが渡す形にそろえるため。
5. **RS-5 の置き場。** yt-dlp は、ネットワーク名前空間の中から、中継の口だけが見える形にする (カーネルで強いる)。MCP は、サーバーごとに uid を分けるのでなく、まず PID の空間とネットワークを分ける。推奨: yt-dlp を先にする。MCP の uid の分離は、`rag-core` の変換用の利用者の仕組みを足す段で、この方針では「PID の空間を分ける」までにする。
6. **RS-6 の `CapabilityBoundingSet`。** 能力の一覧は、実機で子の起動を試して決める (推測で絞らない)。先に付けられるもの (`NoNewPrivileges`・`ProtectKernel*`・`LockPersonality` など) と、実機の確かめが要るものを、段の中で分ける。

## 進捗表

状態の欄は、直して検証が通ってから書く。

### 段 1: 公開の前に直す (RS-1・2・3)

| 番号 | 内容 | 直し方 | 状態 |
| --- | --- | --- | --- |
| RS-1 | yt-dlp のツールが確認カードの外にある | `media.rs` の 3 つの行を、カードの道 (`needs_card`・`approval_key` に host を含める) に載せる。`ToolClass::Outbound` を使い、`agent_step.rs` の route が見るカードに足す。並列の読み取り (`ReadRun::dispatch`) が `needs_card` を見ないので、同時に直す。`tests.rs:896-925` の「カードなしで動く」を、「読んだ後はカード・ダウンロードは常にカード・`full` と「常に許可」では動く」に書き直し、読んだ後の挙動の試験を足す | ✅ 11-01。カードの規則は `HostToolSpec.approval` (調べる・検索は `AfterRead`、ダウンロードは `Always`、`preview: true`) と `RouterMedia::call` の `Preview` (`outbound_card`)。並列の読み取りは yt-dlp の行が `heavy` で入らないので `needs_card` の見直しは要らなかった。**途中で見つけた別の欠陥**: `AgentLoop::route` が `has_read` を呼び出しの前に自分の読みで立てるので、読むツールの `after_read` は常にカードになった (`run_host_call` に `had_read` を渡して直した)。試験 `the_model_uses_yt_dlp_when_the_operator_allows_it`・`a_yt_dlp_download_is_a_card_unless_the_user_allowed_it`。`cargo test -p ai-router -p ai-harness` 全通過 |
| RS-2 | 確認の省略を、方針で禁じられない | 方針に `skip_confirmation` を足す (`policy.rs`・`validate`・管理 API・管理画面・`docs/ai-router.md` の表)。`ApprovalPolicy::asked_for` へ、方針の値を渡す (`turns/run.rs:244`)。値が `false` なら `approval_mode: full` と `always_allow` を黙って捨てず、**コードで断る** (`approval_mode_not_allowed`)。`Narrowing` に足し、`false` にだけ狭められる。セットアップの `rag-system` の方針に `true` を書く。例の `server.ts:112` は `always_allow` を画面から受けない | ✅ 11-02 (試験は 11-01、RAG-System の実機は dev で確認: `rag-system` のトークンに方針を当て直した後、`permission_mode: full` と `auto_approve_kinds` を付けたチャットが答え、当てる前は 403 `approval_mode_not_allowed` だった)。値は `Policy::skip_confirmation` (既定 false)。`turns/run.rs` の `start` が、`full` か `always_allow` を書いた要求を 403 `approval_mode_not_allowed` で断る (ストリームを開く前。決定のターンも同じ道)。`turn_settings` が `ai_chat_full_access_enabled` にも値を渡す。短いトークンは短いトークンは方針の文書のとおり、元のトークンのままで `false` にだけ狭められる (最初は「書かなければ false」にしたが、RAG-System のバックエンドが利用者ごとに作る短いトークン (`narrow` なし) の `full` が断られ、dev で見つかったので戻した)。SDK の `CHAT_NARROWING` は `skip_confirmation: false` を書く。管理 API・管理画面 (チェック欄とチップ)・`docs/ai-router.md` の表・生成した型 (`turn.generated.ts`) を直した。セットアップ: `rag-system` の方針に `true`。既存のトークンには方針を当て直す必要があるので、CLI `token set-policy` を足し、`make_first_ai_router_tokens` が毎回当てる。例の `server.ts` は `always_allow` を画面から受けない。試験 `skipping_confirmation_is_for_the_token_that_may`・`a_live_token_is_given_another_policy_and_keeps_its_secret`、`cargo test -p ai-router -p ai-harness -p ai-router-client`、`clippy -D warnings`、ai-router-admin の tsc・vitest・eslint |
| RS-3 | SDK の短いトークンが既定で絞られない | `SessionTokensOptions.narrow` を必須にする (広げるなら `'inherit'` と明示)。例は `narrow` を書く。README と `server.ts` のコメントを実装に合わせる。`check.mjs` に「配った短いトークンは、アプリのトークンより狭い」を足す | ✅ 11-01。`SessionTokensOptions.narrow` は必須 (型と実行時の検査。`'inherit'` で同じ広さ)。`ChatBackend` の既定は `CHAT_NARROWING` (`llm` だけ・組み込みのツールと MCP なし)。**足したもの**: 狭いトークンを作れなかったときに、アプリの広いトークンで黙って動かす逃げ道を、狭めを書いたときは塞いだ (`lineFor`)。例: `src/narrowing.ts` に `EXAMPLE_NARROWING`、画面が使わない `GET /api/short-token` を消した。README・`docs/ai-router.md` の「絞ってある」の文を実装に合わせた。`check.mjs` は SDK で作った短いトークンが、アプリのトークンより狭い (ファイルの容量・回数)・別のトークンを作れない・`full` を断られる・`/admin` を読めない、を本物の `ai_router` で確かめる。`vitest` (SDK 69 件)・`tsc`・`eslint`・`pnpm check:example` (13 件) 通過 |

### 段 2: 子の隔離と封じ込め (RS-4・5・6・14・15・18・22)

| 番号 | 内容 | 直し方 | 状態 |
| --- | --- | --- | --- |
| RS-4 | 子から隠す範囲が `data_dir` だけ | `ai-router.toml` に `hide_paths` を足し、`hide_data_dir_from_converters` の代わりに、複数の場所を渡す関数を `rag-core` に足す。セットアップが、同居する RAG-System の置き場を書く。MCP の子にも同じ一覧を渡す。`docs/setup.md` の「変換用の子には見せない」を、範囲どおりに書く | ✅ 11-02。`ai-router.toml` の `hide_paths` (絶対パスだけ。検査あり)。`rag-core` に足したのは `hide_data_dir_from_converters` が `also` を受け、**実際に隠した場所を返す** 1 関数の変更だけ (C5 の範囲の外。方針は「rag-core に足す」)。返った一覧を `Turns::new` → `Deployment::hidden_places` → MCP の起動 (`stdio_launch`、空の tmpfs を被せる) に渡す。セットアップ `ai_router_hide_paths` が RAG-System のデータ・マウントの親・保管場所の親 (`ai_unit_hide_lines` と同じ一覧) を書く。dev の使い捨てのルーターで、変換用の子 (yt-dlp の代役) と MCP の子の両方から `hide_paths` の場所が空に見えることを確認。試験 `the_places_to_hide_are_plain_absolute_paths`・`a_data_directory_given_by_the_caller_is_the_only_one_covered`・`the_configuration_the_setup_renders_is_one_the_router_takes`・`a_server_does_not_see_the_hidden_places_or_the_other_processes` (root の dev で通る) |
| RS-5 | yt-dlp と MCP の子がネットワーク・uid を共有する | yt-dlp: ネットワーク名前空間の中に、中継の口だけを見せる (veth か unix ソケットの中継)。または nftables で、変換用の uid はループバックの中継の口にしか行けないとする。MCP: `unshare` に `--pid --fork` を足す。サーバーごとの uid の分離は、別の段として残す | 一部 (11-02。yt-dlp と MCP の PID の空間は済み、**MCP の uid とネットワークの分離は [remaining](../open/ai-router-security-fixes-remaining-2026-11-02.md) へ**)。yt-dlp: ネットワーク名前空間は分けず、`rag_loopback_guard` に `meta skuid 3000000-3004095 oifname != "lo" drop` (変換用の uid の全部。範囲は `CONVERTER_UID_BASE`/`COUNT` と試験が突き合わせ) を足し、カーネルで loopback の外へ出られなくした。dev で、直前は変換用の uid から `1.1.1.1:80` に繋がり、規則の後は繋がらないことを確認 (中継へは繋がる)。MCP: `unshare --pid --fork --kill-child --mount-proc` で、サーバーごとに PID の空間と `/proc` を分けた (別のサーバーのプロセスと `/proc/<pid>/environ` は見えない。dev で `pids_visible: 1`)。**残したもの**: MCP の uid とネットワークの共有 (サーバーは外へ繋がる必要があり、uid を分けるには `rag-core` の変換用の利用者の仕組みが要る)。運用者への注意として docs に書いた。試験 `a_converters_uid_may_use_the_loopback_only`・`the_launch_names_the_hidden_places_and_a_pid_namespace_of_its_own` |
| RS-6 | `rag-ai-router.service` に封じ込めが無い | 先に付けられるもの: `NoNewPrivileges=yes`・`ProtectKernelTunables`・`ProtectKernelModules`・`ProtectKernelLogs`・`ProtectClock`・`ProtectHostname`・`LockPersonality`・`RestrictRealtime`・`RestrictSUIDSGID`・`LimitNOFILE`・`TasksMax`。実機 (dev) で子の起動 (変換用の子・MCP・高解像度化) を試して、`CapabilityBoundingSet`・`RestrictAddressFamilies`・`PrivateTmp` を決める | ✅ 11-02 (使い捨てのユニットと、dev の実ユニット `rag-ai-router` の両方。dev は `apply-config --dev` で当て、起動して `GET /ai/status` とチャットの 1 往復 (`session_id` なし) が通り、`systemd-analyze security` は 4.4)。`ai_router_unit_sandbox_lines` (`NoNewPrivileges`・`ProtectSystem=strict`・`ProtectHome`・`PrivateTmp`・`ProtectKernel*`・`ProtectClock`・`ProtectHostname`・`LockPersonality`・`RestrictRealtime`・`RestrictSUIDSGID`・`RestrictAddressFamilies`・`SystemCallFilter=@system-service @mount @sandbox`・`CapabilityBoundingSet` 7 つ・`ReadWritePaths`・`LimitNOFILE`・`TasksMax`)。`CapabilityBoundingSet` は dev で 15 個から 1 つずつ外して、変換用の子 (yt-dlp) と stdio MCP を動かし、落ちたものを残した (`CAP_SETUID`・`CAP_SETGID`・`CAP_SYS_ADMIN`・`CAP_CHOWN`・`CAP_DAC_OVERRIDE`。コードが使う `CAP_KILL`・`CAP_FOWNER` も残した)。`systemd-analyze security` の露出は 9.6 から 4.4。付けないもの: `PrivateDevices` (GPU)・`ProtectControlGroups` (delegate)・`RestrictNamespaces` (MCP が user namespace を使うことがある)。試験 `the_router_unit_keeps_only_what_its_children_need` |
| RS-14 | `AI_ROUTER_EXTRA_TOML` が `listen`・`data_dir` を検査なしで書き換える | `ai_router_merged_toml` が、`listen` (ループバックか) と `data_dir` (`20-config.sh` と同じ検査) を拒否する | ✅ 11-02。`ai_router_merged_toml` が、`AI_ROUTER_EXTRA_TOML` が `listen`・`data_dir` を (setup の値と違う値に) 書き換えるのを断る (loopback かの検査より固く、「書き換えられない」にした。同じ値は通る)。試験 `an_extra_text_cannot_move_the_listener_or_the_data` |
| RS-15 | `AI_ROUTER_DATA_DIR` の検査が親を見ない | 検査に、必要な場所を含む親 (`/`・`/var`・`/var/lib`・`/opt`) の拒否を足す | ✅ 11-02。`ai_router_data_dir_problem` (`setup/lib/ai-services.sh`) が、必要な場所の親 (`/`・`/var`・`/var/lib`・`/opt` ほか) とその配下を断る。ホストの設定の検査 (`20-config.sh`) が呼ぶ (前の `case` を置き換えた)。試験 `the_data_directory_may_not_be_a_parent_of_what_the_converters_need` |
| RS-18 | MCP の子がルーターの環境変数を継ぐ | `environment_names` に `rag_core::env::environment_names()` を渡すか、`env -i` と許可リストにする。ルーターで環境を継がないことの試験を足し、コメントを実装に合わせる | ✅ 11-02。`HarnessConfig::deployment` が `rag_core::env::environment_names()` を渡す (`env -u` が付く)。コメントを実装に合わせた。試験 `the_trace_is_kept_in_the_data_directory_and_the_environment_is_named`。MCP の子が実際に環境を継がないことの root での試験は、`src/ai_chat/loop_tests/mcp.rs` (RAG-System 側) にある |
| RS-22 | ターンの記録の既定の場所が `/tmp` | `path` が無いときの既定を `data_dir` の下にする。`O_NOFOLLOW` で開く | ✅ 11-02。`Config::parse` が `harness.trace.path` の既定を `data_dir/chat-trace.log` にする。`open_trace_sink` が `O_NOFOLLOW` で開く。試験 `a_link_where_the_trace_goes_is_not_opened`・上の試験 |

### 段 3: 外への通信とターンの残り (RS-16・17・19・20・23)

| 番号 | 内容 | 直し方 | 状態 |
| --- | --- | --- | --- |
| RS-16 | 見出しの拒否の表が空白つきの名前を通す | `header_refused` を `name.trim()` の後で呼ぶ。空白を含む名前を拒否する。前後に空白のある名前の試験を足す | ✅ 11-02。`header_refused` が `trim` の後で表を見る。前後に空白のある名前は、`HeaderName::from_bytes` を `trim` なしで作るので、どちらにしても断られる。試験 `methods_headers_and_body_are_held` に空白つきの名前を足した |
| RS-17 | `http_allow_hosts` の広すぎる指定・転送 | 起動時の検査で、1 ラベルだけの指定と公開の接尾辞 (`*.com`・`*.github.io` など) を拒否する。リダイレクトの各ホップで `needs_card` を再評価し、許した host の外への転送はカードにする | ✅ 11-02 (選んだ形)。**公開サフィックスの一覧は依存に足さない**: 許可は「完全一致 + 明示した `*.name` (ラベルの境目)」。起動の検査 (`allow_hosts_problem`) が `*`・`*.com`・`com` を断る (`*.github.io` のような共有の接尾辞は、書く人の責任で、docs に「書かないでください」と書いた)。リダイレクトは、読み取りの各ホップで URL の検査に加え、`redirect_allowed` (最初のサイト・`www.` の兄弟・許可したホストだけ) を通し、ほかはたどらずに理由を返す (途中でカードは作れないので。モデルがその URL を直接指定すれば、読んだ後のカードの規則に入る)。RAG-System 本体の `ai_chat_http_allow_hosts` の検査 (core) は、harness に依存できないので、していない (そちらはこの段の外)。試験 `the_allowed_hosts_are_exact_or_a_wildcard_with_a_site_and_a_redirect_stays_in_them`・`a_redirect_to_another_site_is_not_followed`・`the_allowed_hosts_are_not_every_site` |
| RS-19 | IPv6 の変換方式の接頭辞 | `is_public_address` に `2002::/16`・`2001::/32`・`64:ff9b:1::/48` を足す (埋め込まれた IPv4 を取り出して再帰でもよい)。試験の表に足す | ✅ 11-02。`is_public_address` に `2002::/16`・`2001::/32`・`64:ff9b:1::/48` を足した (**`rag-core` の `egress_proxy.rs` の 1 か所。C5 の範囲の外**)。試験 `only_public_addresses_are_public` |
| RS-20 | サブエージェントの確認待ちが秘密の見出しを出す | `subagent.rs` の送出の前に `pending_for_screen` を通す。試験を足す | ✅ 11-02。`card_for_screen` が子の確認待ちの `pending_operation` に `pending_for_screen` を掛ける。試験 `a_childs_card_does_not_carry_a_secret_header_to_the_screen` |
| RS-23 | `has_read` が呼び手の送る `messages` に依る | `docs/ai-router.md` と SDK の README に、「`tool` のメッセージはそのまま返す」「読むツールは `reads: true`」を書く。SDK が `reads` の既定を、カードを持たないツールで `true` にする案を検討する | ✅ 11-02。文書 (`docs/ai-router.md`・SDK の README) に加え、SDK の `reads` の既定を `true` (安全側) にした: 言わないツールは「読む」と数え、その後の外への送信 (検索・要求・yt-dlp) はカードになる。`false` は何も取り込まないツールだけが言う (例の `save_note`)。試験 `hostTools.test.ts` |

### 段 4: 容量・トークン・認証の前の絞り (RS-7・8・9・13・21)

| 番号 | 内容 | 直し方 | 状態 |
| --- | --- | --- | --- |
| RS-7 | トークンごとの容量が全体と同じ・持ち主を問わず追い出す | 追い出しを、先に同じ持ち主の最古から始め、自分の割り当ての中で解く。セットアップの `rag-system` の `files_bytes` を、全体の `total_mb` より小さくする (全体の半分以下) | ✅ 11-02。`commit_in` が、全体の上限を超えるとき、入れる持ち主自身の最古から消し、ほかの持ち主のものは消さない (自分の分を消しても足りなければ `Full`)。セットアップの `rag-system` の `files_bytes` を 20 GiB から 10 GiB (全体の既定の半分) にした (`ai_router_app_policy`。既存のトークンは `apply-config` が当て直す)。試験 `past_the_stores_limit_the_holders_own_oldest_go` (前の `past_the_stores_limit_the_oldest_go` を置き換えた)・`the_policy_of_the_rag_system_token_is_one_the_router_takes` |
| RS-8 | 同時のアップロードの量・ツールの出力の `Content-Type` | `POST /v1/files` に、トークンごとの同時数と、受け取り中の一時の領域の合計の上限を足す。ツールの作った出力の `mime` を、中身 (`sniff`) で確かめる。確かめられない型は `application/octet-stream` にする。`docs/ai-router.md` の文を実装に合わせる | ✅ 11-02 (方針の文書の案を、決まった形で)。`[files]` に `uploads_per_token` (既定 4) と `spool_mb` (既定 `max_file_mb` の 4 倍) を足し、`spool_for` が、トークンごとの同時数と、受け取り中のファイルの合計 (書いたバイト数) を数える。超えると 429 `uploads_busy` (`Retry-After`)。`/v1/files`・音声・画像の複数部分の受け取りの全部が通る。ツールの出力の SVG 等は `mime` を変えず、ダウンロード応答に `nosniff`・`attachment`・`Content-Security-Policy: sandbox` を付けた (画像を `inline` で出す道は無い)。試験 `files_being_received_are_limited_by_token_and_in_all`・`file_api` の応答の見出し |
| RS-9 | 短いトークンの個別の失効・鍵の入れ替え・利用者ごとの枠 | 鍵の入れ替えを管理の道 (CLI `session-key rotate`・API) として足す。個別の失効は、署名の中に失効の印 (世代) を持つ形を検討する (保存しない設計との兼ね合いを、着手前に決める)。同時数と回数を、`end_user` ごとの枠にも分ける | ✅ 11-02 (決まった形で)。署名の鍵に世代を持たせ (`secrets` の 2 行。スキーマは変えない)、主張に世代 (`g`) を入れ、`verify` が今の世代と合わないものを断る。入れ替えは CLI `ai_router token rotate-session-key` と `POST /admin/session-key/rotate` (admin のトークンだけ)。個別の失効は、元のトークンの取り消し (そのトークンの短いトークンが全部止まる)・全部を止めるのは鍵の入れ替え、の 2 段で、短いトークンを保存しない設計は保った。利用者ごとの枠は、方針の `session_tokens_per_user` (既定 32、メモリで数える。0 は拒否) で、超えると 429 `too_many_session_tokens`。管理画面の方針の欄・管理 API の経路表・docs を直した。試験 `a_new_key_ends_every_short_token_made_before`・`one_user_cannot_hold_more_short_tokens_than_the_policy_says`・CLI の解釈 |
| RS-13 | 認証の前の絞りが無い・失敗のログが無い | 認証の結果 (ハッシュ → 行) を短いメモリの表で引く。失敗が続く接続元を Caddy か前のプロキシで絞る。Caddy に `read_header` の時間と `request_body` の大きさを足す。失敗の件数を、秘密抜きでログに出す | ✅ 11-02 (一部は理由つきで入れない)。**入れない**: 認証結果のキャッシュ (取り消し・方針の変更がすぐ効くことを優先)。**入れた**: 認証の前の絞り (`authenticate` が、アドレスごとの断られた数を見て、1 分に 30 回を超えたら表を読まずに 429 `auth_throttled`。アドレスは繋いだ相手か、それが同じ機械のときは `X-Forwarded-For` の最後)・失敗のログ (アドレス・理由の種類・回数だけ)・Caddy の `request_body max_size 2GB`。`read_header` の時間は、Caddy の global の `servers` でしか書けず、いまの Caddyfile の global の書き方を変えるので、していない。試験 `an_address_that_is_refused_over_and_over_is_throttled`・`the_site_that_opens_the_router_limits_the_body` |
| RS-21 | `run_code` の上限・ファイルがトークンごとでない | 上限に「トークンごと」の段を足す。`end_user` の間で分けたいなら、ファイルの持ち主に `end_user` を含める | ✅ 11-02。(1) `[harness.sandbox] concurrent_per_token` (既定 1): `SandboxGate::acquire_in` がトークンの番号 (`Users` のトークンの持ち主。`OwnHosts::sandbox_group`) で上限を持ち、`end_user` を変え続けても 1 つのトークンは超えられない。(2) ターンのファイルの持ち主を、`token/end_user` にした (`turn_owner`): 利用者のターンは、その利用者のファイルと、アプリがトークンで預けたファイルだけを渡せ、モデルが名指しできる。**注意**: アプリ自身のトークンは、利用者の持ち主のファイルを読めない (今までどおりの不変条件。`the_files_of_a_short_token_are_its_users`)。`end_user` を名前で渡して作らせたファイルは、その利用者の短いトークンで読む (SDK の既定の道)。試験 `the_users_of_a_group_share_its_cap`・`a_turn_for_an_end_user_finds_that_end_users_files_and_the_apps` |

### 段 5: セットアップ (RS-10・11・12)

| 番号 | 内容 | 直し方 | 状態 |
| --- | --- | --- | --- |
| RS-10 | `ai_router_url` が非ループバックの `http://` を受ける | `http_url_or_empty` の隣に、ループバックでない host の `http://` を断る (または警告する) 検査を足す (SSSD の `ldap://` と同じ前例)。`print_ai_router_plain_http_warning` を full ノードの完了表示からも呼ぶ | ✅ 11-02。`Settings::validate()` が、`ai_router_url` が別の機械の平文の `http://` (ループバックと `localhost` は除く) のとき、`Invalid::PlaintextOffMachine` で断る。許すのは新しい設定 `ai_router_allow_plaintext` (環境変数 `AI_ROUTER_ALLOW_PLAINTEXT`、既定 false) だけ。`rag-core` の `settings.rs` を、この 1 件の範囲で変えた。設定の画面 (チェック欄と誤りの言葉 ja/en)・セットアップの表・生成した型・docs を直した。試験 `the_router_rows_are_a_url_and_a_secret`・設定の表の検査 |
| RS-11 | Ollama の口に持ち主の表が無い | `write_owner_guards` に `owner-ollama.nft` を足す (`guard_owner_table rag_own_ollama system.slice/ollama.service <port>`)。Ollama のユニットが `ExecStartPre` で読み直す | 試験は ✅ 11-02、dev の確認は下の記録。`write_owner_guards` が `owner-ollama.nft` (`rag_own_ollama`、`system.slice/ollama.service`、`OLLAMA_HOST` のポート) を書き、Ollama の drop-in (`guard.conf`) の `ExecStartPre` が起動ごとに読む (前の `ollama.nft` の隣)。ファイルの持ち主のユニットは `ollama` (`guard_owner_unit`)。Ollama が無い構成では書かない。試験 `ollamas_port_has_an_owner_table_loaded_at_its_start` (描かれたファイルとユニットの drop-in) |
| RS-12 | `rag-system` のトークンが広く、index worker にも渡る | index worker 用に別のトークンを作る (`embedding`・`whisper`・`ocr`・`faces`・`clip` だけ。`tools` は空)。`rag-system` のトークンも、実際に呼ぶサービスだけにする | 試験は ✅ 11-02、dev の確認は下の記録。新しい設定 `ai_router_worker_token` (秘密。環境変数 `AI_ROUTER_WORKER_TOKEN`、セットアップの表に行。`rag-core` の `settings.rs`・ワーカー 3 か所 (`rag_index_worker/config.rs`・`embedding.rs`・`photo_index_worker.rs`) と、ワーカーが見る capabilities (`capabilities_of`) がこのトークンで呼ぶ)。セットアップは `rag-index` のトークンを作り (`ai_router_index_policy`: `llm`・`embedding`・`whisper`・`ocr`・`faces`・`clip` だけ、ツールなし、ファイルなし)、`/etc/rag-system/ai-router-tokens/rag-index` に置き、`backend.env` に書く。`apply-config` も足りないトークンを作り、方針を当て直す (`ensure_ai_router_app_tokens`)。トークンが無ければ `ai_router_token` を使う。`rag-system` のトークンの `services` を実際に呼ぶものだけに絞ることは、バックエンドが `tts`・`separation`・`upscale`・`image-gen`・`music` (ユーザーのジョブ) も呼ぶので、しない。試験 `the_policy_of_the_index_token_is_only_what_the_indexing_calls`・`the_router_rows_are_a_url_and_a_secret` |

### 段 6: 画面・SDK・例 (RS-24・25・26・U-1〜3)

| 番号 | 内容 | 直し方 | 状態 |
| --- | --- | --- | --- |
| RS-24 | `unsupportedTransport.attachmentUrl` が描画中に投げる | `attachmentUrl` を、投げずに「何にも一致しない値」を返すようにする。`isChatImageSrc` が例外を捕まえて `false` を返す。メッセージ行ごとに `ErrorBoundary` を置く。「`unsupportedTransport` と同じオリジンの画像」の試験を足す | ✅ 11-02。`unsupportedTransport.attachmentUrl` は投げず、`data:,` (どの URL とも一致しない値) を返す。`isChatImageSrc` が例外を捕まえて `false`。`MessageBoundary` をメッセージ行ごとに置いた (行が描けないときは「表示できませんでした」の 1 行)。試験 `chatImagePolicy.test.tsx`・`messageBoundary.test.tsx`、chat-ui の vitest 304 件・tsc・eslint。実ブラウザでの描画の確認は 未 |
| RS-25 | 例のサーバーの認証・`SameSite`・置き場 | 身元をサーバー発行・署名つきにする (または README に「ログインと上限を足してから公開する」と明記する)。`SameSite=Lax` にする。会話数・本文・短いトークンの数に上限を付ける。`.gitignore` に `data/` を足す | ✅ 11-02。身元は、サーバーが作って署名した `<id>.<HMAC-SHA256>` の cookie (`identity.ts`。鍵は `data/cookie.key` の 0600 か `EXAMPLE_COOKIE_SECRET`)。署名の無い・違う・他人の署名の id は、誰のものでもない (401)。上限: 利用者ごとに 1 分 240 要求・利用者あたり会話 100 まで (429)・メッセージ 20,000 字まで (413)・本文 100 KB (`readJson`)・アドレスごとに新しい利用者を 1 分 20 まで。`SameSite=Lax`・`data/` を `.gitignore` に (前の回)。`check.mjs` の確かめを足した (全 15 件通過) |
| RS-26 | SDK の保存先の名前・トークンの露出 | `JsonFileConversationStore` のディレクトリ名をハッシュにし、`remove` でも持ち主を確かめる。トークンを `#token` で持ち、`toJSON`・`util.inspect.custom` で伏せる | ✅ 11-02。`JsonFileConversationStore` のディレクトリ名を持ち主の SHA-256 (40 桁) にし、`remove` も `load` が返すものだけを消す。`AiRouterClient` と `SessionTokens` はトークンを `#` の項目で持ち、`toJSON`・`util.inspect` の独自の表示で出さない。試験 `store.test.ts`・`client.test.ts` (`JSON.stringify`・`inspect`・`Object.getOwnPropertyNames` にトークンが出ない)。SDK の vitest 71 件・tsc・eslint |
| U-1 | シミュレーションの枠と WebRTC | (確かめた結果は欠陥 RS-28) | ✅ 11-02。`webrtc 'block'` と文の訂正 (11-02 の前の回) に加え、`SimulationCard` が**初めて見るシミュレーションはコードを開いた状態で「動かす」を出す** (`firstRun` の言葉つき)。押すまで動かず、押したあとはそのタブの間、同じシミュレーションのコードは閉じて出る (`simulationReviewed.ts`、`sessionStorage`。「常に許可」とは別の鍵)。試験 `SimulationCard.test.tsx`・e2e `simulation-runs-on-request`・chat-ui の README。e2e `simulation` の古い期待 (`local-storage`・`cookie` が `blocked`) は、枠が頁に自前の空の保存先を渡すという実態に合わせ、アプリの `localStorage`・cookie が見えないことを見る形にした (全部通る) |
| U-2 | 数式の変換の正規表現・KaTeX の寸法 | 変換に長さの上限を置くか 1 回の走査にする。KaTeX に `maxSize`・`maxExpand` を渡す。先に実測する | ✅ 11-02。実測で二乗 (80,000 字で 0.36 秒、800,000 字で約 40 秒の見積り) を確かめ (RS-29)、`mathDelimiters.ts` の 1 回の走査にした (閉じの無い開きで以降の探索を止め、見つけた閉じと改行を使い回す)。全 8 文字の 6 文字までの全部の文字列と乱数の列で、元の正規表現と出力が同じことを試験 (`mathDelimiters.test.ts`)。400,000 字が 0.5 秒以内の試験。KaTeX に `maxSize: 50`・`maxExpand: 500`・`trust: false` を渡した (ブロックとインライン) |
| U-3 | ツールのトレースの外部リンクのスキーム | `href` を `https?:` だけ通す | ✅ 11-02 (RS-30)。`safeLink` が `http:`・`https:` 以外を通さない。検索画像の `href` に使った。試験 `chatImagePolicy.test.tsx` (`javascript:`・大文字・先頭の空白・`data:` を含む) |

### 段 7: 文書と公開の関門 (RS-27・全体)

| 番号 | 内容 | 直し方 | 状態 |
| --- | --- | --- | --- |
| RS-27 | 文書と表示の食い違い | `docs/ai-router.md`: 出力のファイルの種類 (RS-8 の後)・`cors_origins` の扱い (下)・短いトークンの狭め (RS-3 の後)。`docs/setup.md:205` の表を実際に合わせる。AI ノードの完了表示の `Admin screen` の行を `AI_ROUTER_ADMIN_PUBLIC` で分ける | ✅ 11-02。済み: 出力のファイルの種類 (`docs/ai-router.md`、RS-8 の残りとは別に実際を書いた)・短いトークンの狭め (RS-3 の後に書き直した)・`docs/setup.md` の口の表・AI ノードの完了表示の `Admin screen`・full ノードの平文の警告。`cors_origins` の記述 (CORS の実装のあと、docs を直した) |
| CORS | `cors_origins` を実装するか、欄を消す | 実装するなら、事前確認 (`OPTIONS`) を認証の層より前で答える。返す `Access-Control-Allow-Origin` は、トークンの方針に挙げた出どころだけ (`*` を返さない)・`Vary: Origin`・認証情報つきの許可はしない・短いトークンは出どころを持たない (いまの `narrow` のとおり空)。実装しないなら、方針の欄を消す (後方互換は書かない)。推奨: ブラウザから直接つなぐ使い方を `docs/ai-router.md` が勧めているので、実装する。実装までは、docs の記述のとおり「何も制御しない」を保つ | ✅ 11-02 (実装した)。`router/src/cors.rs`: 事前確認はトークンの前に、どれかの生きたトークンが挙げた出どころにだけ、その出どころそのもの (`*` なし) と `Vary: Origin` で答える (資格情報の許可は付けない。要求の見出しはルーターが読むものだけ)。本物の要求は、トークンを読んだあとで `Origin` をそのトークンの `cors_origins` と照らし、挙げていなければ 403 `origin_not_allowed`。短いトークンは元の `cors_origins` を引き継ぎ (前は空にしていた。それでは別のオリジンから使えない)、`narrow.cors_origins` で一部に絞れる。既定 (空) は、`Origin` 付きの要求を断る。docs に「CORS」の節。試験 `only_the_origins_a_token_lists_are_answered`・`a_short_token_has_its_tokens_origins_or_fewer` |
| 関門 | 公開の前の確かめ | 段 1 が済む。`cargo audit` と `pnpm audit --prod` を手で流す (`scripts/audit-deps.sh`。CI は動かない)。インストール済みの Caddy で `/ui/`・`/admin/` の遮断 (`//`・`..`・`%61dmin`・大文字) を確かめる。実機の AI ノードを入れ、公開の口を通して確かめる。この見直しを、段 1〜3 の後にもう一度、変えた範囲だけ回す | **[remaining](../open/ai-router-security-fixes-remaining-2026-11-02.md) へ** (実機の AI ノード・`cargo audit`・`pnpm audit`・インストール済みの Caddy が要る。段 1 は済んだ) |

## 判断のまとめ (2026-11-02。出来上がりの質で決めた)

判断が要ると書いていた項目は、次のように決めて直した。理由は表の各行にも書いた。

- **RS-28 (U-1)**: ブラウザが WebRTC を止める CSP を実装していないので、枠では止められない。初めて見るシミュレーションは、コードを開いて「動かす」を出し、読んだコードだけを動かしてもらう。この確認は「常に許可」の仕組みと混ぜない。
- **RS-8**: 上限を設定にした (トークンごと・全体)。SVG などの `mime` は変えず、ダウンロードの応答に `nosniff`・`attachment`・`Content-Security-Policy: sandbox` を付ける。中身で `mime` を決める案は、図の表示を壊すので採らなかった。
- **RS-9**: 保存しない設計を保ち、鍵の世代で全部を無効にする道と、利用者ごとの枠を足した。
- **RS-10**: 平文の別の機械の `http://` は断り、許す設定を 1 つだけ足した。
- **RS-13**: 認証結果のキャッシュは、失効がすぐ効くことを優先して入れず、認証の前の絞りと、秘密を出さない失敗のログを入れた。
- **RS-21**: トークンごとの同時数を足し、ターンのファイルを利用者ごとにした。アプリのトークンが利用者のファイルを読めない不変条件は保った。
- **RS-23**: SDK の `reads` の既定を安全側 (`true`) にした。
- **RS-25**: 例の身元を署名つきにし、上限を付けた。
- **CORS**: 実装した (欄を消す案は採らなかった)。短いトークンも元の一覧を引き継ぐ。
- **RS-11・12・17**: 方針の案のとおり直した。RS-17 は、公開サフィックスの一覧を依存にせず、「完全一致 + 明示したワイルドカード」にして、リダイレクトも同じ検査を通した。

## 範囲の外 (この方針では扱わない)

- RAG-System 本体 (`apps/backend-rs/src/`) のセキュリティ。2026-10 の精査 (SE-1〜80) が見ている。
- `<ai-chat>` が埋め込み先のページのブラウザの拡大を止める件 (`ShortcutProvider.tsx`)。アクセシビリティの話で、チャットの部品の列に渡す。
- `pnpm-lock.yaml` の `webworkify-webpack` (GitHub の tarball で integrity ハッシュが無い)。frontend-web の既存の依存。

## 進め方の注意

- 1 件ずつ直す。直したら、試験と、使い捨ての `ai_router` (別のポート・別の `router.db`) での確かめを書いて、✅ を付ける。共有 dev の `rag-ai-router` への管理トークンの作成は、自動の権限の確認で断られたので、迂回しない。
- 調査と方針は別のファイルにある。直したら、`prs/` に文書を書き、全部の行が ✅ になったら、この方針と元の調査を `done/` に移す。一部だけ済んだら CLAUDE.md の分け方 (`-remaining`) に従う。
- コード・コメント・コミットのメッセージには、欠陥と根拠 (ファイル・関数) と直し方を書き、攻撃の手順は書かない。コードのコメントから指すときは、ファイル名 (`ai-router-security-review-2026-11-01.md`) だけを書く。

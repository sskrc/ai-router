# AI-Router のセキュリティの見直しの直し (2026-11-01)

方針: [ai-router-security-fixes-2026-11-01.md](../plan/done/ai-router-security-fixes-2026-11-01.md)。調査: [ai-router-security-review-2026-11-01.md](../research/done/ai-router-security-review-2026-11-01.md)。

この文書は、直した順に積む。各項目に、欠陥・直した場所・確かめ方を書く。

## RS-1 yt-dlp のツールを確認カードの規則に載せた

- 欠陥: `yt_dlp_info`・`yt_dlp_search`・`yt_dlp_download` は、会話が何かを読んだ後でもカードなしで外のサイトへ URL や検索語を送り、ダウンロードできた (`router/src/turns/media.rs` の行に承認の指定が無かった)。
- 直し: 行の `HostToolSpec` に承認を足した。調べる・検索するは `AfterRead` (読んだ後はカード)、ダウンロードは `Always` (常にカード)。カードは `RouterMedia::call` の `Preview` が作る (`outbound_card`)。「常に許可」の鍵は `yt_dlp_info:<host>`・`yt_dlp_search:<検索元>`・`yt_dlp_download:<host>` で、1 つのサイトの許可が別のサイトに及ばない。ダウンロードの行は `ToolClass::Outbound` にした (プロンプトの「先に確認するツール」に入る)。
- 同じ道で見つけた別の欠陥: `harness/src/agent_step.rs` の `route` は、ツールを呼ぶ前に、そのツール自身の読みで `has_read` を立てていた。そのため、呼び手のツールでも「読むツールの `after_read`」は、その会話で初めての読みでも常にカードになった。`run_host_call` に呼ぶ前の値 (`had_read`) を渡すようにした。
- 確かめ: `the_model_uses_yt_dlp_when_the_operator_allows_it` (読む前の調べるは動く・検索はカード・クリックで動く・ダウンロードもカード)、`a_yt_dlp_download_is_a_card_unless_the_user_allowed_it` (読む前でもダウンロードはカード・`full` と「常に許可」の鍵では動く・私設アドレスは断られる)。`cargo test -p ai-router -p ai-harness` 全通過。

## RS-2 確認の省略を、トークンの方針で許す形にした

- 欠陥: `approval_mode: full` と `always_allow` は呼び手の言い分で、トークンの方針にも運用者の設定にも、禁じる手段が無かった (`turns/settings.rs` が `Settings::default()` で `ai_chat_full_access_enabled` を常に true にしていた)。
- 直し: 方針に `skip_confirmation` (既定 false) を足した。`false` のトークンが `full` か `always_allow` を書くと、ターンを始めず 403 `approval_mode_not_allowed` (黙って `ask` にしない。`decisions` のターンも同じ)。`ask` は誰でも使える。
- 短いトークン: 元のトークンの値を引き継ぎ、`narrow.skip_confirmation: false` にだけ狭められる (`true` は元が持つときだけ)。**最初は「書かなければ false」にしたが、dev の RAG-System のチャットが、利用者ごとに `narrow` なしで作る短いトークンで `permission_mode: full` を送り、403 になった**。RAG-System のバックエンドは信頼する呼び手 (サーバーの中だけで使い、画面に渡さない) なので、方針の文書のとおり引き継ぐ形に戻した。画面に短いトークンを渡すアプリは `false` を書く (SDK の `CHAT_NARROWING` は書いてある)。
- 管理 API は方針をそのまま保存するので変更なし。管理画面にチェック欄とチップを足した。`docs/ai-router.md` の表・エラーの表・短いトークンの表を直した。
- セットアップ: `rag-system` のトークンに `true`。既存のトークンの方針を当て直すため、CLI `ai_router token set-policy <id|名前> --policy <file>` を足し (秘密は変わらない)、`make_first_ai_router_tokens` が毎回、セットアップの書いた方針を当てる。
- 例 (`apps/example-minimal-chat`): 画面から来る `auto_approve_kinds` を `always_allow` にしない。
- 確かめ: `skipping_confirmation_is_for_the_token_that_may` (full・大文字小文字・`always_allow`・決定のターンを断る・`ask` は通る・短いトークンの 4 通り)、`a_live_token_is_given_another_policy_and_keeps_its_secret`、`cargo test -p ai-router -p ai-harness -p ai-router-client`、clippy。RAG-System のチャットの実機 (dev) は、dev に反映してから確かめる (下の「dev」)。

## RS-3 SDK の短いトークンの広さを、書かせるようにした

- 欠陥: `SessionTokens` は `narrow` を書かないと、アプリのトークンと同じ広さの短いトークンを作った。例のサーバーはそれを `GET /api/short-token` で、署名の無い cookie の持ち主に配り、README と例のコメントは「絞ってある」と書いていた。
- 直し: `narrow` を必須にした (型と実行時の検査。同じ広さは `'inherit'` と書く)。`ChatBackend` で `sessionTokens` を書かなかったときは、`CHAT_NARROWING` (`services: ['llm']`・組み込みのツールなし・MCP なし)。狭いトークンを作れなかったときに、アプリの広いトークンで動かす逃げ道は、狭めを書いたときは塞いだ。
- 例: `src/narrowing.ts` に狭め (`CHAT_NARROWING` にファイルの容量と回数) を書き、`ChatBackend` に渡した。画面が使わない `GET /api/short-token` は消した (認証なしの cookie の持ち主に配る道が無くなる)。`check.mjs` の短いトークンの確かめは、SDK で作ったトークンがアプリのトークンより狭いこと・別のトークンを作れないこと・`approval_mode: full` を断られること・`/admin` を読めないことに替えた。
- 文書: SDK の README と `docs/ai-router.md` の「絞ってある」の文を、実装のとおりに書いた (広さは書いたもの・渡すのはログインを確かめた利用者にだけ・確認の省略は別に許す)。
- 確かめ: SDK の `vitest` 69 件 (`narrow` なしの拒否・既定の狭め・書いた広さ・逃げ道が無いこと)・`tsc`・`eslint`、`pnpm check:example` (本物の `ai_router` と headless Chrome。13 件通過)。

## RS-4 子から隠す範囲を、同居する RAG-System の置き場まで広げた

- 欠陥: 変換用の子と MCP の子から隠すのは AI-Router の `data_dir` だけで、同じコンテナの RAG-System のデータ・FUSE のマウント・保管場所は見えた (`rag_core::converter_sandbox::hide_data_dir_from_converters` が 1 つの場所だけを受け、MCP の起動は何も隠さなかった)。
- 直し: `ai-router.toml` に `hide_paths` (絶対パスの配列。`.`・`..`・制御文字は起動で断る) を足した。`hide_data_dir_from_converters(data_dir, also)` が `also` も隠し、**隠した場所を返す** (子が要る場所は隠さず、ログに出す)。この一覧を MCP の起動にも渡す (`Deployment::hidden_places`、`stdio_launch`。mount の名前空間の中で、一覧の場所に空の読み取り専用 tmpfs を被せ、一覧の変数は子に渡さない)。`rag-core` を変えたのはこの 1 関数と、その試験だけ。
- セットアップ: `ai_router_hide_paths` が、RAG-System のデータ (`RAG_CONTAINER_DATA_DIR`) と、AI のサービスから隠す一覧 (`ai_unit_hide_lines`: FUSE のマウントの親・保管場所の親・外の保管場所) を `hide_paths` に書く。バックエンドの無い AI ノードは空。あとから足した保管場所は、置き場の表にある親の下なら今の一覧が隠し、そうでなければ次の `apply-config` で隠れる。
- 確かめ: dev (`rag-system-dev`) の使い捨てのルーター (別のポート・別のデータ) で、本物の変換用の子 (yt-dlp の代役を uid 3000000 で動かした) と stdio MCP サーバー (uid 991) が `hide_paths` の場所を空に見ること。`the_places_to_hide_are_plain_absolute_paths`・`a_data_directory_given_by_the_caller_is_the_only_one_covered`・`the_configuration_the_setup_renders_is_one_the_router_takes`・root で流す `a_server_does_not_see_the_hidden_places_or_the_other_processes` (dev で通過)。

## RS-5 yt-dlp と MCP の子の名前空間

- 欠陥: yt-dlp は `--proxy` を守らせる以外にネットワークを縛られず (`Converter::with_network` はホストのネットワークのまま)、stdio MCP の子は PID とネットワークを共有していた。
- 直し (yt-dlp): ネットワーク名前空間を分ける代わりに、`rag_loopback_guard` の output に `meta skuid 3000000-3004095 oifname != "lo" drop` を足した。変換用の uid (`rag_core::converter` の `CONVERTER_UID_BASE` から `CONVERTER_UID_COUNT` 個) は loopback の外へ何も送れず、中継 (loopback) だけが道になる。ほかの loopback の口は、これまでどおり口ごとの規則が守る。名前空間を分けるには veth か中継の仕組みを `rag-core` に足すことになり、この規則が同じ目的 (中継を通らない外への通信をカーネルが断つ) を 1 行で果たすので、こちらにした。範囲は `rag_core::converter` の定数と試験 `a_converters_uid_may_use_the_loopback_only` が突き合わせる。
- 直し (MCP): `unshare` に `--pid --fork --kill-child --mount-proc` を足した。サーバーごとに PID の空間と自分の `/proc` を持ち、別のサーバーのプロセスも `/proc/<pid>/environ` も見えない。`--kill-child` で、起こした `unshare` が終われば名前空間ごと止まる。
- 残したこと: MCP のサーバーごとの uid の分離とネットワークの分離。MCP のサーバーは外へ繋がる必要があるものが多く (npx・API)、uid を分けるには変換用の利用者の仕組みの拡張が要る。運用者への注意として、`docs/ai-router.md` に「MCP の `env` に別々の秘密を置いても、サーバー同士は同じ uid で、同じホームを共有する」と書いた。
- 確かめ: dev で、直前は変換用の uid から `1.1.1.1:80` に繋がり (`connected`)、規則の後は繋がらないこと (中継の道は動き、`yt_dlp_info` が成功)。MCP の子が `pids_visible: 1` を答えること。

## RS-6 ユニットの封じ込め

- 欠陥: `rag-ai-router.service` に封じ込めが無かった (`UMask`・`Delegate`・`LimitCORE` だけ。`systemd-analyze security` は 9.6)。
- 直し: `ai_router_unit_sandbox_lines` を足した。付けたもの: `NoNewPrivileges`・`ProtectSystem=strict`・`ProtectHome`・`PrivateTmp`・`ProtectKernelTunables`/`Modules`/`Logs`・`ProtectClock`・`ProtectHostname`・`LockPersonality`・`RestrictRealtime`・`RestrictSUIDSGID`・`RestrictAddressFamilies` (UNIX・INET・INET6・NETLINK)・`SystemCallFilter=@system-service @mount @sandbox`・`CapabilityBoundingSet` (CAP_CHOWN・CAP_DAC_OVERRIDE・CAP_FOWNER・CAP_KILL・CAP_SETGID・CAP_SETUID・CAP_SYS_ADMIN)・`ReadWritePaths` (データ・変換用の作業場所・MCP のホーム・/run)・`LimitNOFILE`・`TasksMax`。付けないもの: `PrivateDevices` (高解像度化が GPU のノードを使う)・`ProtectControlGroups` (子の cgroup を delegate している)・`RestrictNamespaces` (MCP のサーバーが user namespace を使うことがある)。
- 能力の決め方: dev の使い捨てのユニット (本物と同じ性質) で、15 個の候補から 1 つずつ外し、変換用の子 (yt-dlp の代役) と stdio MCP を動かして、落ちたものを残した。`CAP_KILL`・`CAP_FOWNER` は、この 2 つの流れでは落ちなかったが、止めるとき・作ったファイルを直すときにコードが使うので残した。
- 確かめ: 露出 9.6 → 4.4 (`systemd-analyze security`、使い捨てのユニット)。試験 `the_router_unit_keeps_only_what_its_children_need`。実ユニットの dev 反映は、このあとの「dev」に書く。

## dev での確かめ (RS-2・RS-6)

- `rag-system-dev` で、HEAD から `ai_router` (release) を作り直し (`clean-src-rs`)、`./async-setup.sh apply-config --dev` を当てた。ユニット `rag-ai-router` は新しい封じ込めで起動し (`systemd-analyze security` 9.6 → 4.4)、`ai-router.toml` に `hide_paths = ["/srv/rag-data", "/mnt"]`、`rag_loopback_guard` に変換用の uid の規則が入った。
- `GET /api/fs/ai/status` が online、チャットの 1 往復 (`POST /api/fs/ai/chat`、`session_id` なし) が答えた。
- RS-2 の実機: `permission_mode: full` と `auto_approve_kinds` を付けたチャットが、最初は 403 `approval_mode_not_allowed` になった。原因は 2 つで、`rag-system` のトークンに方針を当て直していなかったことと、RAG-System のバックエンドが利用者ごとに `narrow` なしで作る短いトークンが、最初の私の実装では `skip_confirmation` を引き継がなかったこと。後者は実装を方針の文書のとおりに戻して直し (上の RS-2 の項)、前者は `apply-config` が方針を当て直すように直した (`apply_ai_router_app_policy`)。当てた後は、`full` と `always_allow` 付きのチャットが答えた。
- 使い捨てのルーター (別のポート・別のデータ・`systemd-run` の使い捨てユニット。共有の `rag-ai-router` の DB には触れていない) で、封じ込めの能力を 1 つずつ外して確かめた。終わったら片付けた。

## 低の項目 (RS-14・15・16・18・19・20・22・24)

- RS-14: `AI_ROUTER_EXTRA_TOML` が `listen`・`data_dir` を書き換えるのを、セットアップの TOML の合成が断る。
- RS-15: `AI_ROUTER_DATA_DIR` の検査 (`ai_router_data_dir_problem`) が、必要な場所の親も断る。
- RS-16: `http_request` の見出しの拒否の表が、前後に空白のある名前も見る。
- RS-18: MCP の子には、ルーターの環境の変数名を `env -u` で渡し、環境を継がせない (コメントが事実と違っていた)。
- RS-19: `is_public_address` に 6to4・Teredo・`64:ff9b:1::/48` を足した (`rag-core` の 1 か所)。
- RS-20: サブエージェントの確認待ちのイベントでも、秘密の見出しを伏せる。
- RS-22: ターンの記録の既定の場所を `data_dir` の下にし、リンクは辿らない。
- RS-24: `unsupportedTransport` の `attachmentUrl` は投げず、描画の例外はメッセージ行ごとに受ける (`MessageBoundary`)。
- RS-27 の一部: `docs/setup.md` の口の表を実際の規則 (AI サービスは root だけ・Ollama は root と ollama) に合わせ、AI ノードの完了表示の `Admin screen` を `AI_ROUTER_ADMIN_PUBLIC` で分け、full ノードでも平文の警告を出す。

## 確かめきれていなかった 3 件 (U-1〜3) を確かめた

調査の文書 (`ai-router-security-review-2026-11-01.md`) に結果を書いた。3 件とも欠陥だった。

- **U-1 → RS-28 (中)**: headless Chrome 139 で、枠と同じ方針の頁から `RTCPeerConnection` が UDP (STUN) を外へ出した。枠の方針の `default-src 'none'` も `sandbox` も止めない。直したのは、`webrtc 'block'` を足したこと (今の Chrome は無視する。実装したブラウザで効く) と、「何にもつながらない」の文の訂正。`about:blank` の iframe で realm を作り直せるので、頁の側で API を消す手は使わなかった。UI で初回にソースを開いて「実行」を出すかは、決めてほしいこととして方針の表に残した。
- **U-2 → RS-29 (低)**: 数式の変換の正規表現が二乗の時間 (実測 80,000 字 0.36 秒)。1 回の走査に替え (`mathDelimiters.ts`)、元の正規表現と同じ出力であることを全部の短い文字列と乱数で試験した。KaTeX に `maxSize`・`maxExpand` を渡した。
- **U-3 → RS-30 (低)**: 検索画像のリンクの `href` を `http(s)` だけ通す (`safeLink`)。React の備えに頼らない。
- **RS-24 の実ブラウザ**: 例の `check.mjs` に確かめを足した。直す前のコードでは `ChatTransportError` が描画中に投げられて 2 件が落ち、直した後は全 14 件が通る。

## RS-7・23・25・26 と、RS-8・27 の文書

- RS-7: 仮置きの全体の上限を超えるとき、入れる持ち主自身の最古から消し、ほかの持ち主のものは消さない (`files.rs` の `commit_in`)。自分の分で足りなければ `507 files_full`。セットアップの `rag-system` のトークンの `files_bytes` を、全体 (既定 20 GiB) の半分の 10 GiB にした。
- RS-26: `JsonFileConversationStore` のディレクトリ名は持ち主の SHA-256 (名前が持ち主の文字列から作られ、別の持ち主と同じになることも、長すぎて作れないことも無くなる)。`remove` は `load` が返すものだけを消す。`AiRouterClient`・`SessionTokens` のトークンは `#` の項目で、`toJSON`・`util.inspect` に出ない。
- RS-25: 例のサーバーの cookie を `SameSite=Lax` にし (別のサイトからのリンクで開くと、新しい身元になって以前の会話に届かなくなる)、`.gitignore` に `data/`、コメントに「ログインと上限を足してから公開する」。署名つきの身元と上限は、決めてほしいこととして残した。
- RS-23: `docs/ai-router.md` に、`tool` のメッセージをそのまま返すこと・読むツールは `reads: true` を書くことを足した (SDK の README は RS-3 の時に書いた)。
- RS-8・27: `docs/ai-router.md` に、ツールが作った出力の種類はツールの言うままで、再配信するアプリが `Content-Type` を決めることを書いた。

## RS-28 の UI (初回はコードを開いて「動かす」)

- `SimulationCard`: 初めて見るシミュレーションは、コードを開き、「読んでから押してください・WebRTC では外へ通信できるブラウザがある」の言葉を出す。動かすのは押したときだけ。押したあとは、そのタブの間 (`sessionStorage` の `aiChat.simulationsRun`)、同じシミュレーションのコードは閉じて出る。ツールの「常に許可」の鍵とは別の鍵で、混ぜない。
- e2e: `simulation-runs-on-request` を「コードがすぐ読まれて出る・枠は押すまで出ない」に直した。`simulation` は、枠が頁に自前の保存先を渡す実態に合わせ、アプリの `localStorage`・cookie が見えないことを見る形にして、落ちていた 1 件を直した。全部通る。

## RS-8 受け取りの同時数と、出力の応答の見出し (決めた形)

- `[files]` に `uploads_per_token` (既定 4) と `spool_mb` (既定 `max_file_mb` の 4 倍) を足した。要求ごとに 1 つの「場所」を取り (`FileStore::begin`。1 回の要求の複数のファイルは 1 つ)、書いたバイト数を合計に数える。超えると 429 `uploads_busy`。場所とバイトは、ファイルが預かられるか捨てられたときに戻る。
- ツールが作った出力 (SVG など) の `mime` は変えない。ダウンロード応答に `X-Content-Type-Options: nosniff`・`Content-Disposition: attachment`・`Content-Security-Policy: sandbox` を付けた。画像を `inline` で返す道は無い。

## RS-9 短いトークンの鍵の世代・利用者ごとの数

- 署名の鍵に世代を持たせた (`secrets` の `session_key_generation`)。短いトークンの主張に世代 `g` が入り、今の世代と違えば断る。`ai_router token rotate-session-key` と `POST /admin/session-key/rotate` が鍵を新しくして世代を進める (前の短いトークンは全部、次の要求から断られる)。1 つだけ止めるのは元のトークンの取り消し。
- 方針の `session_tokens_per_user` (既定 32) で、同じ利用者が持てる期限前の短いトークンの数を縛る。数えるのは `Limits` のメモリで、スキーマは変えていない (dev の `router.db` が形違いで止まらない)。

## RS-10 平文の別の機械の AI-Router

- `Settings::validate()` が、`ai_router_url` が別の機械の平文の `http://` のとき断る (`PlaintextOffMachine`)。許す設定は `ai_router_allow_plaintext` (既定 false。環境変数 `AI_ROUTER_ALLOW_PLAINTEXT`、セットアップの表に行)。設定の画面にチェック欄と、誤りの言葉を足した。ループバックと `localhost` は、何も書かなくてよい。

## RS-13 認証の前の絞りと失敗のログ

- 認証結果の表は入れない (失効がすぐ効く)。`authenticate` の前に、アドレスごとの断られた数 (`Limits`) を見て、1 分に 30 回を超えたら 429 `auth_throttled`。アドレスは `ConnectInfo` の相手 (同じ機械なら `X-Forwarded-For` の最後)。ログは `tracing::warn` にアドレス・理由の種類・回数だけ。Caddy のルーターの口に `request_body max_size 2GB`。`read_header` は Caddy の global の書き方を変えるので、していない。

## RS-21 `run_code` のトークンごとの上限と、ファイルの持ち主

- `SandboxGate` に、グループ (トークンの番号) ごとの枠を足した。`[harness.sandbox] concurrent_per_token` (既定 1)。`OwnHosts::sandbox_group` が答える (RAG-System 本体の `src/` は、グループなしで今までと同じ)。
- ターンのファイルの持ち主を `token/end_user` にした。`end_user` を名前で渡すターンは、その利用者のファイルとアプリが預けたファイルだけを見られる。アプリのトークンが利用者のファイルを読めないことは、変えていない (最初に読めるようにしたが、短いトークンの利用者のファイルが「アプリ自身のトークンからは見えない」という既存の取り決めと試験に反するので戻した)。

## RS-23 SDK の `reads` の既定

- `defineHostTool` の `reads` を言わないツールは `true` (読む) として届ける。書くだけのツールが `reads: false` を言う。README と例 (`save_note`) を合わせた。

## RS-25 例のサーバーの署名つきの身元と上限

- cookie を HMAC で署名した (`apps/example-minimal-chat/src/identity.ts`)。鍵は初回に作って 0600 で残す。偽の・他人の署名の id は 401。上限は、利用者ごとの要求の回数・会話の数・メッセージの長さ・本文の大きさ・アドレスごとの新しい利用者の数。写される手本なので、ログインの代わりではないことをコメントに書いた。確かめは `pnpm check:example` の新しい 1 件。

## CORS を実装した

- `cors_origins` を効かせた (`router/src/cors.rs`、`authenticate`)。事前確認はトークンの前に、列挙した出どころにだけ答え、本物の要求は出どころがトークンの一覧に無ければ 403。`*`・資格情報の許可は無い。短いトークンは元の一覧を引き継ぎ、一部に絞れる (前は空にしていて、別のオリジンから使えなかった)。

## RS-17 許可ホストとリダイレクト

- 公開サフィックスの一覧は足さず、許可を「完全一致 + 明示した `*.name`」にし、起動で `*`・`*.com` を断る (`allow_hosts_problem`)。読み取りのリダイレクトは、最初のサイト・`www.` の兄弟・許可したホストだけをたどり、ほかはたどらずに理由を返す (`redirect_allowed`)。

## RS-12 index worker 用のトークン

- 設定 `ai_router_worker_token` (秘密) を足し、index worker と、その capabilities の読みが、これで AI-Router を呼ぶ (無ければ `ai_router_token`)。セットアップが `rag-index` のトークンを、インデックスが呼ぶモデルだけで作り、`apply-config` も足りないトークンを作る。

## RS-11 Ollama の口の持ち主の表

- `owner-ollama.nft` を足し、Ollama の drop-in が起動ごとに読む。ユニットが止まっている間、別の uid が 11434 を待ち受けられない。runner のポートは、起動ごとに変わるので、この表の外 (接続できる uid の制限 `ollama.nft` は、これまでどおり)。

## dev での確かめ (2回目) と文書の分け

- dev (`rag-system-dev`) に、HEAD から `fs`・`rag_index_worker`・`rag_parse`・`ai_router`・`ai_router_image` を作り直して当てた (`apply-config --dev`)。`rag-index` のトークンが作られ (`llm,embedding,whisper,ocr,faces,clip` だけ)、`owner-ollama.nft` が入って Ollama が起動し、チャットの 1 往復 (`full`・`always_allow` つき) が通り、index worker は起動の直後は「埋め込みが答えない」と言ったあと、約 40 秒で「埋め込みと Qdrant が答えます」に戻った (自分のトークンでの capabilities)。apply-config と再起動のあいだの数秒、古いルーターが新しい方針の欄を読めずに出したエラーは、再起動で消えた。
- 方針と調査は、済んだ分を元の名前のまま `done/` に移し、残り (実機の関門・MCP の uid・`read_header`・RAG-System 本体の許可ホストの検査) を `-remaining-2026-11-02` として `open/` に分けた。

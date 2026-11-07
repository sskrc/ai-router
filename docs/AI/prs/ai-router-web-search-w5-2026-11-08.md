# 実機の確認 (段 W5・W6、2026-11-08): `ai-router-dev` の作り直しと、Web 検索・Claude Code の確かめ

方針は [ai-router-web-search-2026-11-07.md](../plan/open/ai-router-web-search-2026-11-07.md) の W5・W6。元の調査は [web-search-for-callers-2026-11-07.md](../research/open/web-search-for-callers-2026-11-07.md) の §1 (エージェントの CLI を向ける話)。先の段は [W1](ai-router-web-search-w1-2026-11-07.md)・[W2](ai-router-web-search-w2-2026-11-07.md)・[W3](ai-router-web-search-w3-2026-11-08.md)。dev の作り直しの手順は [ai-router-rag-remnants-rn11-2026-11-07.md](ai-router-rag-remnants-rn11-2026-11-07.md)。利用者向けは [docs/ai-router.md](../../ai-router.md) の「エージェントの CLI を向ける」。

**結論**: インストーラと、サーバー側の `web_search` (標準の SDK) は、実機で通った。**Claude Code (2.1.319) は、AI-Router に最初の要求の時点で `400 invalid_message` で落ちる** (AI-Router の側の未対応。直していない)。落ちる要求を中継で直して通すと、WebSearch は動いた。W5 は一部 (4 が通っていない) なので ✅ は付けない。

## 何をしたか

1. 古い `ai-router-dev` を `lxc delete --force` で消した (`rag-system-dev` は残した)。
2. ビルドの元は、HEAD (461348f) の新しい clean な clone `~/ai-router-w5-clean` (`git clone`。worktree は使っていない)。RN11 の clean clone (`~/ai-router-rn11-clean`) は、RN11 のローカルのコミットが main の同じ内容のコミットと別になって fast-forward できなかった (`git pull --ff-only` が断る) ので、`reset` を避けて新しい clone にした。RN11 の clone は残した (dev のマウントは、コンテナを消したので外れている)。git の外の `ai-router-dev.toml`・`ai-router-dev.secrets.env`・`vendor/`・`.assets-cache/` を写した (設定は何も足していない)。
3. `DEV_PUBLIC_BIND_ADDRESS=10.172.186.1 ./ai-router-setup.sh --dev` を、前提の flock の包み (`MemoryMax=9G`・`MemorySwapMax=0`) で流した。コンテナができてすぐ、`limits.memory 12GiB`・`limits.memory.swap false`・`limits.cpu 6` を 1 つずつ付けた。`security.nesting` は `true` (インストーラが付ける)。全部の段がエラー無しで通り、**19 分 3.9 秒** (`.assets-cache` を写してあったので、ダウンロードは主にモデルだけ)。`systemctl --failed` は空。
4. トークンは `./ai-router-setup.sh tokens <名前> --dev` で 0600 のファイルに取り (値はどこにも書いていない)、`rag-system-dev` の `backend.env` の `AI_ROUTER_TOKEN` (`rag-system`・型 `app`)・`AI_ROUTER_WORKER_TOKEN` (`rag-index`・型 `index`) に入れ直し、`rag-backend`・`rag-index-worker` を再起動した。`rag-dev.toml` は読んでも書いてもいない。
5. 確かめのために、dev に小さな LLM の行を足した (後で消してよい): `ollama pull qwen3:1.7b` (1.4 GB) をコンテナの中で。一時の管理トークンを CLI で作って `GET /admin/endpoints` の表に `{"service": "ollama", "model": "qwen3:1.7b", "group": "gpu1", "id": "w5-qwen3"}` を足して `PUT` し、終わってから**そのトークンは取り消して**ファイルを消した。

## 実機で通ったこと

### 1. 入れた直後 (何も足さずに)

- コンテナ内: `ai-searxng` は active (Main PID は `docker compose … wait searxng`)、`docker ps` に `ai-searxng-searxng-1 searxng/searxng:2026.11.6-ac11e14c5` が `127.0.0.1:8790->8080/tcp`。docker-ce 29.9.3 が LXD の入れ子で動いた。
- `GET /healthz` 200。`rag-system` のトークンで `GET /v1/capabilities`: `services` の `search` は `{state: up, rows: 1, up: 1}` (ほかは `image-gen`・`music` 以外 up)。
- `POST /v1/search` (`{"query": <無害な語>, "count": 5}`): 200・結果 5 件・`engine` は `brave` と `google cse, brave`・欄は `engine`・`published`・`snippet`・`title`・`url` で、`url` は全部 http(s)・`snippet` は 5 件とも空でない。トークン無しは 401、`rag-index` のトークンは `403 service_not_allowed`。

### 2. 封じ込め

- `ai-router.service` の `InaccessiblePaths=-/run/docker.sock -/run/containerd`。ユニットの名前空間 (`nsenter -t <MainPID> -m`) では `/run/docker.sock` が `s---------`、`/run/containerd` が空の `d---------`。
- `nobody`・`ai-service`・`ai-mcp`・`ai-convert` から `127.0.0.1:8790` へは curl が rc 7 (接続を断られる)。`nobody`・`ai-service` からコンテナのアドレス (`172.18.0.2:8080`) も 000。root は 200。
- SearXNG のコンテナは `user=993:978` (`ai-searxng`)・`cap_drop=[ALL]`・`ReadonlyRootfs`・`no-new-privileges`・`restart=no`・ログ `none`。`getent group docker` は `docker:x:982:` で、メンバーは空。AI-Router の利用者 (`ai-service`・`ai-convert`・`ai-mcp`・`ai-dev-build`・`ai-searxng`) は誰も入っていない。持ち主の表 `ai_own_searxng` が `system.slice/docker.service` の cgroup を名指している。
- AI-Router の journal に、検索の語・結果の語は出ていない (`grep` で 0 件)。

### 3. サーバー側の `web_search` (W2)、本物の Anthropic の SDK (`anthropic` 2.6.0、scratchpad の venv。W4 で使ったのは 0.125.0)

- `GET /v1/models`: 2 つの行とも `capabilities.server_tools.web_search.supported` が true。`qwen3:1.7b` の行は `tools: true`・`context_length: 32768`。既定の行 `gemma4:e4b` (モデルは取り込んでいない) は `tools` が無く、`supported` は true のまま (分からない行は真)。SDK の `models.list()` が読めた。
- `web_search_20250305` を宣言した要求が、非ストリーム (`messages.create`) とストリーム (`messages.stream` の `get_final_message()`) の両方で通り、`['server_tool_use', 'web_search_tool_result', 'text']`・`stop_reason: end_turn`・`usage.server_tool_use.web_search_requests: 1`・`server_tool_use.id` は `srvtoolu_…`・`input` は `query` だけ・結果は 10 件で欄は `encrypted_content`・`page_age`・`title`・`type`・`url`。`web_search_20260209`・`web_search_20260318` も同じに通った。
- 返ったブロックをそのまま送り返して続けると通る (検索は 0 回)。結果の `encrypted_content` を書き換えると `400 invalid_encrypted_content`。`rag-index` のトークン (方針に `search` が無い) は `400 web_search_not_allowed`。
- 引用は付かない (方針どおり)。このモデルは、頼まなくても答えの文に出典の URL を書いた。道具の説明で URL を促すかは、W2 から預かった問いだが、この限りでは不要に見えた (1 つのモデルだけ。直していない)。
- **小さなモデルの扱い**: `qwen3:1.7b` は、「`web_search` を使って」くらいの頼み方では呼ばず (検索 0 回で答えた)、「必ず `web_search` を先に呼べ。記憶で答えるな」と書くと呼んだ。強いた `tool_choice` (`{"type": "tool", "name": "web_search"}`) は、Ollama の行なので `400 tool_choice_not_supported` (文書の取り決めどおり)。答えの内容 (版の数字・日付) は、小さなモデルらしく正確でなかった。AI-Router の検索の結果がモデルへ渡ることとは別の話。

### 5. RAG-System の dev から (`rag-system-dev` の中から、`backend.env` のトークンで)

- `GET /v1/capabilities`: 両方のトークンで 200 (名前は `rag-system`、`search` が `up`)。`POST /v1/embeddings` (bge-m3): 両方で 200・1024 次元。`POST /v1/windows` (`rag-index` のトークン、`work.model` は `w5-qwen3`): 200 (`class: batch`・`max_in_flight` 1)・`/renew` 200 (`state: ok`)・`DELETE` 204。
- 再起動の前に、古いトークンで `refused_token` が出ていた (AI-Router の journal)。再起動の後の最後の 1 件は再起動の 1 秒前で、後は無い。RAG-System の `GET /api/fs/ai/status` と `/system/services` は、認証の形を確かめず見ていない (RN11 では見ていた)。

## 通らなかったこと: Claude Code (4)

`claude` はホストの `~/.local/bin/claude` (2.1.319) にある。このセッションの設定・認証・履歴を混ぜないため、`env -i` で `HOME` と `CLAUDE_CONFIG_DIR` を scratchpad の新しいディレクトリにし、`ANTHROPIC_BASE_URL`・`ANTHROPIC_AUTH_TOKEN`・`ANTHROPIC_MODEL`・`ANTHROPIC_SMALL_FAST_MODEL` (と `ANTHROPIC_DEFAULT_{HAIKU,SONNET,OPUS}_MODEL`)・`CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` だけを渡して、`claude -p "…" --allowedTools WebSearch` を流した。AI-Router のログは要求の中身も状態も出さないので、`127.0.0.1` に自前の通り抜けの中継 (scratchpad の `tap.py`。メソッド・パス・状態・エラーコード・`model`・`tools` の `type:name`・ストリームか・`messages` の role と、ブロックの型だけを書き、見出しの値・本文・トークンは書かない) を置いて、dev に転送した。

### AI-Router の側の問題 (直していない)

- Claude Code の最初の要求 (`POST /v1/messages?beta=true`、ストリーム) は、`messages` が `[user, system]` の 2 つで、2 つ目は `role: "system"` (内容は文字列か、`cache_control` つきの `text` ブロック。`-p "hello"` だけでも出る)。AI-Router は `400 invalid_message` で断る (`router/src/anthropic_wire.rs` の `parse` の `match role` が `user`・`assistant` 以外を断る。試験 `anthropic_wire::tests` の 731 行目が、この形の 400 を決めている)。Claude Code は同じ要求を何度か送り直して `API Error: 400 invalid_message` で止まる。
- 要求の形: 本文の最上位 `context_management`・`max_tokens` 32000・`metadata`・`model`・`output_config`・`stream`・`system`・`thinking`・`tools` (12 または 21 個)。`anthropic-beta`: `claude-code-20250219`・`interleaved-thinking-2025-05-14`・`context-management-2025-06-27`・`mid-conversation-tool-changes-2026-07-01`・`thinking-token-count-2026-05-13`・`advanced-tool-use-2025-11-20`・`effort-2025-11-24`。
- `CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS=1` で、`anthropic-beta` は `claude-code-20250219`・`interleaved-thinking-2025-05-14`・`effort-2025-11-24` に減り、`context_management` も消えるが、`role: "system"` のメッセージは残り、同じ 400。
- **再現**: dev か本物の `ai_router serve` に対して、`POST /v1/messages` に `{"model": "<行>", "max_tokens": 10, "messages": [{"role": "user", "content": "hi"}, {"role": "system", "content": "x"}]}` を送ると `400 invalid_message`。`claude -p hello` を `ANTHROPIC_BASE_URL` で向けても同じ。
- 直し方は決めていない (system のメッセージを最上位の `system` に寄せるのか、そのまま行に渡せる行にだけ通すのか。Anthropic の API が `role: "system"` をどう扱うかは、文書で確かめていない。Claude Code は Anthropic の API には送っている)。Anthropic の行 (`wire_blocks`・`bind_blocks`) の思考の署名は、`system` を含む前の部分に結び付く ([anthropic-thinking-signature-tool-search-2026-10-28.md](anthropic-thinking-signature-tool-search-2026-10-28.md)) ので、途中の `system` の扱いは署名にも関わる。

### 中継で `role: "system"` を最上位の `system` に移したときの確かめ (診断のため。AI-Router の直しではない)

自前の中継に、`role: "system"` のメッセージを最上位の `system` に足して除く変換だけを入れると、Claude Code の要求は全部 200 で通った。

- **WebSearch が動いた** (`CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS=1` で 3 回): 本体の要求 (`tools` 21 個) → WebSearch の別の要求 (**`tools` は `web_search_20250305:web_search` 1 つ、`tool_choice: auto`、`thinking` なし、`system` 386 文字、`messages` 1 つ**。200 で、応答に `server_tool_use` がある) → 結果を入れた本体の続き。3 回とも答えが返り、出典の URL を挙げた。`400 unsupported_tool_version` は出なかった。
- 既定のまま (betas 有効) 2 回: 本体の要求は 200 で、`tools` は 12 個で WebSearch の要求は出ず、モデルは検索せずに答えた (1 回は空の答え、1 回は誤った版の数字)。betas が有効だと道具が遅れて出る形 (`advanced-tool-use`) になるせいか、モデル (1.7B) の力のせいかは、切り分けていない。
- Claude Code は、知らないモデルの名前に `[claude-code:unrecognized_model]` の 1 行と「窓を 200k と見なす」を出す (動作は変わらない)。

### 切り分け

| 見たもの | AI-Router の側か |
| --- | --- |
| 最初の要求が `400 invalid_message` | AI-Router の側 (`role: "system"` を受けない)。直るまで Claude Code は通らない |
| WebSearch の別の要求 (`web_search_20250305` 1 つ) | AI-Router は受けて動かした (中継を通したときの 200 と `server_tool_use`)。W2 は Claude Code の形でも通る |
| 既定の betas で検索が出ない | 未切り分け (モデルの力か、道具の出し方か) |
| 小さなモデルが「使って」で検索を呼ばない | モデルの力 (呼ぶよう強く書けば呼ぶ)。`tool_choice` で強いるのは Ollama の行では不可 (取り決めどおり) |

## 文書を変えた (W6)

- `docs/ai-router.md`: 冒頭の段の一覧に W6。「いま動くもの」の W2 の行と「サーバー側の `web_search`」の導入の文を、Claude Code が今は通らないことに合わせて直した。新しい節「エージェントの CLI を向ける」: 今の状態 (400)・向け方 (`ANTHROPIC_BASE_URL`・`ANTHROPIC_AUTH_TOKEN`・モデルの名前・`ANTHROPIC_SMALL_FAST_MODEL`)・WebSearch の形と動く条件・betas の観察・Anthropic と違うところへのリンク・Open Design の位置づけ (調査の §1 の事実だけ。Open Design で環境変数をどう渡すかは確かめていない)。
- `docs/connect-apps.md`: 「エージェントの CLI をつなぐ」の短い節と、今の制約。
- `docs/setup.md`: 「Web 検索 (SearXNG)」に、入れた直後の確かめの手順と、既定の行 (`gemma4:e4b`) のモデルをインストーラが取り込まないこと。
- 確かめていないことは、文書にそう書いた (`ANTHROPIC_API_KEY` の CLI での動き・Open Design の設定・betas の切り分け)。

## 見つけた不具合

- **インストーラ・手順に、直すものは見つからなかった。** 流した全部の段が通った (`systemctl --failed` は空)。
- 直していない (`apps/` の範囲): 上の `role: "system"` の 400。
- 気づいたこと: 既定の行の表は Ollama の行 `gemma4:e4b` を持つが、インストーラはそのモデルを取り込まないので、行は `up` (サーバーが答える) でも、呼ぶと失敗する。W5 の確かめでは `qwen3:1.7b` を取り込んで行を足した。`docs/setup.md` に書いた。取り込みを自動にするかは、親が決める。
- 気づいたこと (RN11 からの繰り返し): 管理画面のビルドの警告 `<script src="/ui/theme-init.js"> … can't be bundled without type="module"`。

## コンテナの状態 (作業の終わり)

- `ai-router-dev` (10.172.186.239、`lxdbr0` の 10.172.186.1:28190 に proxy): `limits.memory 12GiB`・`limits.memory.swap false`・`limits.cpu 6`・`security.nesting true`。動いているユニット: `ai-router`・`ai-searxng`・`ai-embedding`・`ai-whisper`・`ai-yomitoku`・`ai-face`・`ai-clip`・`ai-kokoro`・`ai-separator`・`ai-loopback-guard`・`ai-convert.socket`・`caddy`・`ollama`・`docker`。`systemctl --failed` は空。Ollama に `qwen3:1.7b`。表に行 `w5-qwen3` を足してある。
- `rag-system-dev` は動いたまま。`backend.env` のトークンだけ入れ直した。
- ホストの scratchpad に、通り抜けの中継 (`tap.py`)・SDK の確認 (`sdk_check.py`・`sdk3.py`)・Claude Code を隔離して流す `cc.sh` を残した (リポジトリには入れていない)。

## 残したこと

- **AI-Router が `role: "system"` のメッセージを受ける直し** (親が方針を決める。署名との関わりに注意)。直ったら、W5 の 4 をもう一度流す: 隔離した `claude -p` が、中継なしで通ること。
- 既定の betas のときに WebSearch が出ない理由の切り分け (もっと大きなモデルの行で見るのがよい)。
- `ANTHROPIC_API_KEY` での CLI の確認。Open Design の中での設定。
- RAG-System の側: `rag-dev.toml` (git の外) の古いトークンは、親が RN12 で直す。`apply-config` を流すと `backend.env` が古いトークンに戻る。
- ai-chat の `web_search` (方針の I2) は、W5 の行にあるが、`chat/` の側の段なので、ここでは見ていない。

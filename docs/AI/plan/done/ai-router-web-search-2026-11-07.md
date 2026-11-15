# Web 検索を AI-Router のサービスにする (2026-11-07)

> 2026-11-15: 進捗表の W1〜W9 が全部 ✅ になったので、`done/` に移した。

元の調査: [web-search-for-callers-2026-11-07.md](../../research/done/web-search-for-callers-2026-11-07.md)。
関係する方針: [chat-product-split-2026-11-07.md](chat-product-split-2026-11-07.md) (ai-chat の `web_search` はこのサービスを呼ぶ)・[ai-router-rag-remnants-2026-11-07.md](ai-router-rag-remnants-2026-11-07.md) (名前の段)。
実行するエージェントへのプロンプト (サブエージェントへの分け方を含む): [ai-chat-split-prompts-2026-11-07.md](../open/ai-chat-split-prompts-2026-11-07.md)。

## 決めたこと (2026-11-07、利用者)

- **Web 検索を AI-Router のサービス (`search`) にする。** SearXNG は 1 つだけ置き、AI-Router のインストーラが入れて設定まで済ませる。
- **AI-Router の Anthropic 互換 API は、標準のサーバー側の `web_search` を動かす。** Claude Code などのエージェントを AI-Router に向けたときに、Web 検索も使えるようにする。Open Design は、こうしたエージェントの CLI を動かして使う (調査 §1)。
- **ai-chat の `web_search` は、このサービスを呼ぶ。**
- **`yt-dlp` と `http_request` は ai-chat に残す。** 任意の URL を取りに行くものは、GPU の機械に置かない。

### 前の判断の見直し

11-01 の方針 ([ai-router-2026-11-01.md](ai-router-2026-11-01.md) の §6) は、「互換 API は素のモデル呼び出しで、組み込みツールは動かさない」とした。これを次のように直す。

> 互換 API は、呼び手が**標準の形で宣言したサーバー側のツール**だけを動かす (今は Anthropic の `web_search`)。ai-chat の組み込みツールは動かさない。

標準の SDK とエージェントは、宣言したサーバー側のツールをサーバーが動かすことを期待している。今のように断ると、その要求は 400 で落ちる (調査 §4)。動かすほうが、互換性は上がる。

## 1. サービス `search`

- `ServiceKind` に `search` を足す。トークンの方針の `services` に挙げたトークンだけが使える。回数の上限 (`rate_per_minute`)・同時数・`capabilities` の死活は、ほかのサービスと同じ仕組みに乗る。GPU は使わないので、順番待ち (`arbiter`) は通らない。
- `POST /v1/search` (独自の API):
  - 要求: `query`・`count` (上限あり)・`language`・`categories` (SearXNG の分類)・`time_range`・`allowed_domains` か `blocked_domains`
  - 応答: 結果の並び (`title`・`url`・`snippet`・`engine`・`published`・画像の分類なら `thumbnail_url`)
- AI-Router は、検索の語を localhost の SearXNG に渡すだけで、**結果の URL を取りに行かない**。サムネイルも URL を返すだけにする。今のハーネスの `attach_thumbnails`・`fetch_thumbnail` (外のサイトから画像を取る処理) は ai-chat に残り、ai-chat の外への通信の道 (プロキシ) で取る。
- 検索の語と結果を、ログに残さない (中身をログに残さない決まりのまま)。
- SearXNG への問い合わせの部品 (今の `harness/src/searxng.rs` の `searxng_search_payload` と、文を整える関数) は、AI-Router へ写す。ai-chat の側にも、AI-Router を使わない構成のための写しが残る (§3)。

### W9 で足したこと (2026-11-08)

実装の記録は [ai-router-web-search-w9-2026-11-08.md](../../prs/ai-router-web-search-w9-2026-11-08.md)。

- 応答に、SearXNG の答え (`answers`: `text`・`url`?)・情報の箱 (`infoboxes`: `title`・`content`・`url`?)・候補 (`suggestions`: 文字列) を足した。SearXNG が何も言わなければ欄を書かない (W1 の「あるときだけの欄」の流儀)。読むのは 1 ページ目だけ。
- 上の「応答」の欄に無い判断: ドメインの絞りは答えと情報の箱にも、その `url` で効く (`allowed_domains` なら `url` の無いものも返さない)。結果が 0 件でも答えか情報の箱があれば `unavailable` にしない。文の制御文字は空白にする (結果の文にも効く)。

## 2. Anthropic 互換 API のサーバー側の `web_search`

`tools` に `type: web_search_<版>`・`name: web_search` の宣言があれば、AI-Router がサーバーの側のループで検索を動かす。

- **受ける版:** `web_search_20250305`・`web_search_20260209`・`web_search_20260318`。AI-Router はコードの実行を持たないので、どの版でも**直に呼ぶ** (`allowed_callers` が何であっても `direct` として扱う)。`response_inclusion` は、コードの実行の結果にしか効かないので読んで捨てる。Anthropic と違うところとして文書に書く。
- **ループ:** モデル (行) には、`web_search` を `query` 1 つを取る普通のツールとして見せる。モデルがそれを呼んだら、AI-Router が検索して結果を返し、続きを生成させる。呼び手には、Anthropic の形のブロック (`server_tool_use`・`web_search_tool_result`) で返す。
- **呼び手のツールと同時に呼ばれたとき:** Anthropic と同じく、検索を動かさずに `stop_reason: "tool_use"` で返す。次の要求で検索を動かす。
- **`max_uses`:** 1 つのターンの中の検索の数を数える。超えたら `max_uses_exceeded` の失敗のブロックにする。ターンが複数の要求にまたがるとき (呼び手のツールの結果だけの要求で続くとき) も、前の要求の検索を数えに入れる。
- **ドメインの絞り:** `allowed_domains`・`blocked_domains` は、結果をドメインで絞る。両方あれば 400。足りない分は多めに取って埋める。
- **`user_location`:** SearXNG の言語と地域の指定に写す。
- **失敗:** 応答は 200 のまま、`web_search_tool_result_error` を返す。SearXNG に届かないときは `unavailable`、回数の上限は `too_many_requests`、長すぎる語は `query_too_long`。
- **`encrypted_content`:** 呼び手が送り返したブロックから、検索の結果を文脈に戻す必要がある。そこで、結果の本文 (タイトル・抜粋) を AI-Router の秘密の鍵で暗号化して署名し、`encrypted_content` に入れる。送り返されたら、検証して読み戻す。欠けていたり書き換えられていたりしたら 400 にする (Anthropic と同じ)。鍵は短いトークンの署名の鍵と同じく、`router.db` の秘密に置く。
- **引用 (`citations`):** 手元のモデルは、Anthropic の引用のブロックを作れない。そこで、AI-Router は引用を付けない。Anthropic と違うところとして文書に書く。
- **使用量:** `usage.server_tool_use.web_search_requests` を返す。
- **ストリーム:** `server_tool_use` のブロックと `input_json_delta` を流し、検索の間は止め、`web_search_tool_result` のブロックを流す。
- **モデルの一覧:** `/v1/models` の行に、`web_search` を使えるか (ツールの呼び出しができる行か) を出す。Anthropic の Models API の `capabilities.server_tools.web_search.supported` に合わせる。
- **OpenAI 互換:** Chat Completions には、標準のサーバー側の検索の道具が無い。そのため、今は作らない。Responses API (Codex などが使う) を作るときに、別の方針で `web_search` も考える。

### W2 で決めたこと・上の文と違うところ (2026-11-08)

実装の記録は [ai-router-web-search-w2-2026-11-07.md](../../prs/ai-router-web-search-w2-2026-11-07.md)。利用者向けの取り決めは [docs/ai-router.md](../../../ai-router.md) の「サーバー側の web_search」。

- **使えないトークンは `400 web_search_not_allowed`。** 方針の `services` に `search` が無いトークンの宣言を、無視も `unavailable` の失敗もせずに断る。無視すると、呼び手は検索されないことに気づかずに答えを受け取る。`unavailable` は「いま使えない」の意味で、方針で決まった不可と混ざる。Anthropic も、組織が Web 検索を切っていれば 400 で断る。`[search]` の無い機械は、上の「失敗」のとおり `unavailable` のブロックにする (運用の状態で、`/v1/models` は偽を言う)。
- **ツールを呼べない行は `400 web_search_not_supported`。** 巡回で `tools` が `false` と分かっている行 (`/v1/models` が偽を言う行)。Ollama は道具つきの要求をそもそも断る。
- **`max_uses` の既定は 10。** Anthropic は既定を持たない。行のモデルが検索を繰り返し、SearXNG と外の検索エンジンに負担をかけるのを止めるため。
- **1 つの要求でモデルを呼ぶのは 10 歩まで。** 10 歩目がまだ検索を頼んだら、検索を動かさずに `pause_turn` で返す (Anthropic の文書: 止めた返事は、まだ動いていない `server_tool_use` で終わりうる)。`max_uses` を超えた呼び出しと入力の悪い呼び出しは、1 分の回数を使わないので、この上限だけで縛る。
- **検索は 1 分の回数に数え、同時実行の席は取らない。** チャットの要求の中の検索なので、チャットの要求の席で足りる。席を取ると、同時に 1 件のトークンは検索できなくなる。1 分の回数が尽きて検索が `too_many_requests` になったら、次の歩をその要求の最後にする (その歩の検索は動かさずに `pause_turn`。続きの要求は 1 分の回数で `429` になる)。検索の道具をその歩だけ外すことはしない: Anthropic の行の思考の署名は送った `tools` に結び付き、外すと前の歩の思考を送れなくなるため。
- **引用は付けない。** 宣言の `citations` は読んで捨てる (上の「引用」のとおり)。
- **`user_location` は `country` だけを使う。** SearXNG の言語と地域 (ロケール、`ja-JP` など。SearXNG の `sxng_locales` にある地域つきのもの) に写す。SearXNG には場所から探す口が無いので、`city`・`region`・`timezone` は形だけを確かめる。
- **`encrypted_content` の形。** URL に使える base64 で、版の 1 バイト・12 バイトの nonce・ChaCha20-Poly1305 で封じた結果 (タグ 16 バイトつき)。鍵は `router.db` の新しい秘密 `content_key` から、この用途だけのために HKDF-SHA256 で作る (短いトークンの鍵は使わない。短いトークンの鍵を回すと、会話の検索の結果まで読めなくなるため)。タグが守る値 (AAD) は、版・トークンの id・`server_tool_use` の id。署名はこのタグで足りるので、別の HMAC は付けない。鍵を回す手段は置かない (`router.db` と同じだけ生きる)。
- **持ち込める範囲。** 別のトークンの結果と、別の呼び出しの下に移した結果は開かない (400)。同じトークンの別の会話には持ち込める (Anthropic も同じ)。短いトークンは元のトークンの id で封じるので、同じアプリのトークンの利用者の間でも同じ。持ち込めるのは自分が受け取った公開の検索結果だけなので、これ以上は結び付けない (利用者の名は呼び手が名乗るもので、変わると会話が壊れる)。
- **送り返されたブロックの順は、Anthropic の API が守る順に限る。** 結果の無い呼び出しが残ったままの新しいターン・同じ id の呼び出し・次の返事の最初に無い結果・呼び手のツールに答えないまま終わる要求は `400 invalid_web_search_block`。コードの実行から呼ばれたブロックは、AI-Router にコードの実行が無いので `400 unsupported_content`。

### W8 で決めたこと・下の表の W8 の文と違うところ (2026-11-08)

実装の記録は [ai-router-web-search-w8-2026-11-08.md](../../prs/ai-router-web-search-w8-2026-11-08.md)。利用者向けは [docs/ai-router.md](../../../ai-router.md) の「途中の `system`」。

- **「行が受けるかの印」は、行の設定ではなく行の URL とモデルで決まる。** 本家の API (`https://api.anthropic.com`) で、Anthropic の文書の `supportedModels` (10 のモデル) のときだけオン、ほかはオフ。Models API に途中の `system` の欄が無く、行に聞けないため。欄にすると、運用者が「受ける」と書いた互換のサーバーで 400 になる道ができる。
- **API が受けない位置のものは、次に受ける位置へ動かす** (先頭のものは最上位の `system` へ、`assistant` の直後・`user` の直前のものは後ろの `user` の後へ。そこで言わなくなる turn-scoped のものは落とす)。後ろのメッセージで前の並びが変わらない動かし方に限った。
- **turn-scoped のものは `clear_at` を付けたまま、言わなくなった後も送る** (beta の見出しつき)。落とすと、それより後の思考が前の部分の検査に落ちるため (Anthropic の文書)。
- **残したこと**: 位置のまま送る行では、ルーターの検索の結果が行には `user` の `tool_result` として届くので、検索の後の歩では turn-scoped のものが言われない (Anthropic の API のサーバー側のツールのループでは言われる)。直すには結果の後に写しを足し、読み戻しでも同じ位置に入れる要がある。

## 3. ai-chat の側 (chat-product-split の段 C3 で)

- `web_search` は、結び付けた AI-Router のトークンで `/v1/search` を呼ぶ。そのトークンが `search` を使えて、死活が上のときだけ出す (組み込みツールの 4 段の「機械」)。
- AI-Router を使わず、外部 API だけで動かす ai-chat は、SearXNG の URL を直に設定できる (`searxng_url`)。インストーラは SearXNG を入れない。
- 画像の結果のサムネイルは、今どおり ai-chat が取る。

## 4. インストーラ

AI-Router のインストーラが、SearXNG を入れて設定まで済ませる。RAG-System のインストーラが D2 の段 5 まで入れていた形 (調査 §4) を戻す。

- Docker の compose で、SearXNG と Valkey を動かす。イメージはダイジェストで固定する。`scripts/assets-dist.py` などの固定の版の一覧に載せる。
- `settings.yml` はインストーラが書く: `secret_key` は作って 0600・`limiter` は切る・`json` の形を許す・127.0.0.1 だけで待つ。
- `ai-router.toml` に `[search] searxng_url` を書く。
- SearXNG の口には、持ち主のユニットだけが届くようにする (今の `owner-<名前>.nft` の形)。
- AI-Router のサービスのユニットは、`docker` のグループに入らない。
- スイッチで止められる。止めると `search` は `capabilities` に出ない。運用者が自分の SearXNG を持っていれば、その URL を渡して入れないこともできる。
- Docker は、今の ai-router のインストーラには無い。この段で入れる。

### W3 で決めたこと・上の文と違うところ (2026-11-08)

実装の記録は [ai-router-web-search-w3-2026-11-08.md](../../prs/ai-router-web-search-w3-2026-11-08.md)。利用者向けは [docs/setup.md](../../../setup.md) の「Web 検索 (SearXNG)」。

- **Valkey は入れない。** limiter を切った SearXNG は、検索に Valkey を使わない。SearXNG (固定した版) で Valkey を使うのは、limiter と bot の判定 (`searx/limiter.py` の `initialize`。`limiter` と `public_instance` が偽なら、その道は動かない)・HTML の画面が読む `/client<token>.css` (Valkey が無いと 500 になる。JSON の API は読まない)・Valkey の中を検索するエンジンだけである。入れると、使われない常駐と、固定するイメージが 1 つ増える。
- **固定の一覧はインストーラの定数と `docs/setup.md` の表。** イメージは `SEARXNG_IMAGE` (タグとダイジェスト) で、`docs/setup.md` の「固定した版とハッシュの更新」に載せ、`scripts/tests/test_setup_pins.py` が形と表への記載を見る。`scripts/assets-dist.py` は GitHub の Release の束の道具で、イメージを扱わないので使わない。
- **Docker の版は apt で固定しない。** 固定するのは apt のリポジトリの鍵の指紋で、版はリポジトリの最新 (Caddy と同じ)。チャットのインストーラ (I1) も同じ機械に Docker を入れるので、両方が版を固定すると、流すたびに互いに上げ下げし合う。
- **「127.0.0.1 だけで待つ」は compose の公開のポート (`127.0.0.1:<SEARXNG_PORT>:8080`) で行う。** イメージのサーバー (granian) は `settings.yml` の `server.bind_address`・`port` を読まない (読むのは SearXNG の開発用のサーバーだけ) ので、書かない。
- **持ち主の表 (`owner-searxng.nft`) は Docker の cgroup を名指す。** 公開のポートで待ち受けるのは Docker の proxy (`docker.service` の cgroup) である。表は、SearXNG を起こすユニット `ai-searxng` が起動のたびに読み、`PartOf=docker.service` で Docker の再起動に合わせて読み直す。つなげるのは root (AI-Router) だけで、その規則は Docker の nat より先 (output の hook の priority raw) に置く。
- **W3 の残り: SearXNG の外向きを公開アドレスに限る** (forward の鎖で、DNS の上流を除くプライベートの範囲を断る)。今は、乗っ取られた SearXNG が LAN と隣のコンテナに届く (この機械には届かない)。呼び手から SSRF に使える道は見つかっていない。

## 5. 順番

- AI-Router の名前の段 ([ai-router-rag-remnants-2026-11-07.md](ai-router-rag-remnants-2026-11-07.md) の RN1〜RN7) の後に始める。同じファイルを同時に変えないためである。
- ai-chat の方針の C3 (`web_search` をこのサービスに向ける) は、W1 の後にする。

## 6. 段と進捗

✅ は、検証が通ってから付ける。

| 番号 | 内容 | 先に要る | 状態 |
| --- | --- | --- | --- |
| W1 | サービス `search`: `ServiceKind`・方針・`capabilities`・`POST /v1/search`。SearXNG の問い合わせの部品を写す。結果の URL を取りに行かない。語と結果をログに残さない | RN1〜RN7 | ✅ 模擬の SearXNG で `search::tests` 8 件 (ログに語と結果が出ないことも)・`cargo test --workspace --locked`・clippy・管理画面の ESLint・tsc・vitest・build ([ai-router-web-search-w1-2026-11-07.md](../../prs/ai-router-web-search-w1-2026-11-07.md)) |
| W2 | Anthropic 互換 API のサーバー側の `web_search` (§2): 3 つの版・ループ・呼び手のツールとの同時・`max_uses`・ドメイン・失敗のブロック・`encrypted_content`・使用量・ストリーム・`/v1/models` の印 | W1 | ✅ `web_search::tests` 20 件・`sealed` 2 件 (ストリームあり・なし、3 系統の行、送り返しの読み戻し・順の誤りと書き換えの 400・1 分の回数が尽きた後の最後の歩)・`cargo test --workspace --locked`・clippy・`check-pack-crates.sh`・chat の `cargo check`。読むだけの子のレビューの指摘を直した ([ai-router-web-search-w2-2026-11-07.md](../../prs/ai-router-web-search-w2-2026-11-07.md)) |
| W3 | インストーラ: Docker・SearXNG と Valkey (ダイジェストの固定)・`settings.yml`・`[search] searxng_url`・nftables の持ち主の表・スイッチと外の URL | W1 | ✅ 使い捨ての LXD 2 つでインストーラの関数を流し、`format=json` が 200・`nobody` は口にもコンテナにも届かない (`userland-proxy: false` の nat を手で作っても)・持ち主の表・利用者 `ai-searxng`・AI-Router のユニットから Docker が見えない・Docker の再起動と dockerd の落ちとコンテナの落ちから戻る・スイッチ・`apply-config`・AI-Router の `/v1/search` が 200。`setup_script` の新しい 3 件・`setup_files` の新しい 1 件・`scripts/tests` の `test_setup_pins.py`・`cargo test --workspace --locked`・clippy・`check-shell.sh`。Valkey は入れない (上の「W3 で決めたこと」)。読むだけの子のレビューの指摘を直した ([ai-router-web-search-w3-2026-11-08.md](../../prs/ai-router-web-search-w3-2026-11-08.md)) |
| W4 | 試験: 標準の SDK (Anthropic) で `web_search` を宣言した要求が、ストリームありとなしで通る。送り返したブロックで続きの会話が通り、書き換えたら 400。`max_uses`。宣言しない要求は今までどおり | W2 | ✅ 公式の Python の SDK (`anthropic` 0.125.0) で、本物の `ai_router serve` を模擬の SearXNG と模擬の行に向けて 29 件 (ストリームあり・なし・送り返し・書き換えと別のトークンの 400・呼び手のツールとの同時・`pause_turn`・`max_uses`・順の誤りの 400・1 分の回数・`models.list()`・宣言なし) ([ai-router-web-search-w2-2026-11-07.md](../../prs/ai-router-web-search-w2-2026-11-07.md)) |
| W5 | 実機: `ai-router-dev` を作り直し、入れた直後に `/v1/search` が動く。Claude Code を `ANTHROPIC_BASE_URL` で AI-Router に向け、WebSearch が動く。ai-chat の `web_search` (ai-chat の方針の I2) | W3・W4 | ✅ (2026-11-08。Claude Code の残り (4) を W7 で閉じた。ai-chat の `web_search` は ai-chat の方針の I2 で確かめる。この行では閉じていない)。`ai-router-dev` を作り直し (19 分)、入れた直後に何も足さずに `/v1/search` が 200・`capabilities` の `search` が `up`・封じ込め (`InaccessiblePaths`・`nobody`/`ai-service` が届かない・`docker` グループが空・専用の uid) を実機で確認。サーバー側の `web_search` は本物の SDK (`anthropic` 2.6.0) で、`qwen3:1.7b` の行に対して非ストリーム・ストリーム・3 つの版・送り返し・書き換えの 400 が通った (小さなモデルは「必ず呼べ」と書かないと呼ばない)。RAG-System の dev から `/v1/capabilities`・埋め込み・窓が通った。**通っていない: Claude Code (2.1.319) は、最初の要求の `messages` に `role: "system"` を入れ、AI-Router が `400 invalid_message` で断る** (`anthropic_wire.rs`。直していない)。その形だけを中継で直すと WebSearch (`web_search_20250305` 1 つの別の要求) は動いた。ai-chat の `web_search` (I2) は未 ([ai-router-web-search-w5-2026-11-08.md](../../prs/ai-router-web-search-w5-2026-11-08.md))。**W7 で**: AI-Router が `role: "system"` を受け、隔離した `claude -p` が中継なしで最初の要求から答えまで通り、WebSearch の要求 (`web_search_20250305` 1 つ) に `server_tool_use` が返った ([ai-router-web-search-w7-2026-11-08.md](../../prs/ai-router-web-search-w7-2026-11-08.md)) |
| W6 | 文書: `docs/ai-router.md` に検索のサービスとサーバー側の `web_search` (Anthropic と違うところ: 直に呼ぶ・引用なし) を書く。アプリをつなぐ文書に、エージェントの CLI を向ける手順 (Open Design の例) を書く | W5 | ✅ `docs/ai-router.md` に「エージェントの CLI を向ける」(向け方・WebSearch の条件・Claude Code が今は通らないこと・Open Design の位置づけ。確かめていないことはそう書いた)、`docs/connect-apps.md` に短い節、`docs/setup.md` に入れた直後の確かめ。`check-doc-links.py`・`check-code-doc-refs.py` 通過。AI-Router が `role: "system"` を受けるようになったら、「いまの状態」の段落を書き直す ([ai-router-web-search-w5-2026-11-08.md](../../prs/ai-router-web-search-w5-2026-11-08.md)) |
| W7 | Claude Code が送る `messages` の途中の `role: "system"` を、Anthropic 互換 API が受ける (Anthropic の Mid-conversation system messages の取り決め)。OpenAI 互換・Ollama の行へは同じ位置に、Anthropic の行へは最上位の `system` に写し、思考の署名を壊さない。W5 の残り (4: 隔離した `claude -p` を中継なしで) を実機で流す | W5 | ✅ 公式の文書 (Mid-conversation system messages・Effort・`SystemMessageParam`) に合わせた取り決め。`cargo test --workspace --locked` (router 395、+10)・clippy・`check-pack-crates.sh`・chat の `cargo check`。標準の SDK (`anthropic` 0.125.0・2.6.0) で W2 の 29 件と途中の `system` の 13 件。dev で隔離した `claude -p` を中継なしで流し、最初の要求・ファイルを読む会話・WebSearch の会話が `success` (観察だけの中継で、要求 10 件がすべて 200、WebSearch の要求 5 件がすべて `server_tool_use` を返した)。読むだけの子のレビューの指摘 7 つを直した (結果を待つ呼び出しの後の `system` を断る・`History` をブロックごとに一定の手間に・空の `system` の位置ほか) ([ai-router-web-search-w7-2026-11-08.md](../../prs/ai-router-web-search-w7-2026-11-08.md)) |
| W8 | Anthropic の行に `role: "system"` を位置のまま送る。W7 は最上位の `system` に寄せる形で、400 の道が無くどの行も受けるが、Anthropic が勧める「ツールの結果ごとに turn-scoped の念押しを足す」形では、要求のたびに最上位の `system` が変わり、ループの途中のものも含めて全部の思考が毎回外れ、キャッシュも `system` から先が毎回外れる (400 にはならない)。位置のまま送るには、`llm-wire` の変更・行が受けるかの印 (本家の API で対応モデルのとき。Sonnet 5 と Anthropic の形の互換のサーバーは不可)・その行では `anthropic_wire::Notes::keeps_thoughts` の外しを止めること、が要る ([ai-router-web-search-w7-2026-11-08.md](../../prs/ai-router-web-search-w7-2026-11-08.md) の「署名との関係」) | W7 | ✅ 印は行の URL とモデルで決める (本家の API で文書の 10 のモデルのときだけオン、ほかはオフ。上の「W8 で決めたこと」)。模擬の Anthropic のサーバーで、`messages` に `role: "system"` が位置のまま並ぶ・turn-scoped のものが `clear_at` と beta つきで言わなくなった後も同じ位置・最上位の `system` が要求ごとに変わらない・署名つきの思考が前のメッセージとして同じ形で戻る (3 回続く会話と検索のループ)・Sonnet 5 と他の系統は W7 のまま。新しい試験 7 つ・変異 8 つ・`cargo test --workspace --locked` (router 418・`llm-wire` 103)・clippy・`check-pack-crates.sh`・chat の `cargo check`。本家の API への実機の接続は無い ([ai-router-web-search-w8-2026-11-08.md](../../prs/ai-router-web-search-w8-2026-11-08.md)) |
| W9 | `/v1/search` の応答に、SearXNG の `answers`・`infoboxes`・`suggestions` を足す (足すだけ。今の呼び手は壊れない)。ai-chat の `web_search` は、機械の SearXNG を直に呼ぶときと AI-Router を通すときで要約が違う (AI-Router を通すと答え・情報の箱・候補が出ない) ままなので。`router` の `/v1/search` と `ai-router-client` の `SearchAnswer` の変更。ai-chat の C3 が先送りした ([chat-product-split-c3-2026-11-08.md](../../prs/chat-product-split-c3-2026-11-08.md)) | W1 | ✅ 空の欄は書かない (応答は前と同じ `{"results": [...]}`)・`ai-router-client` に `search_answer` (`search` は結果だけのまま)。SearXNG の固定の版の形で読み、ドメインは答えと情報の箱にも効く。`cargo test --workspace --locked` (router 415・client 12)・新しい試験 4 つ・ミューテーション 7 つ・clippy・`check-pack-crates.sh`・chat の `cargo check`。ai-chat が使う段とハーネスの読み方の不具合は残した ([ai-router-web-search-w9-2026-11-08.md](../../prs/ai-router-web-search-w9-2026-11-08.md))。どちらも ai-chat の C7 で直した (ハーネスが `search_answer` を使い、固定の版の形で読む。[chat-product-split-c7-2026-11-08.md](../../prs/chat-product-split-c7-2026-11-08.md)) |

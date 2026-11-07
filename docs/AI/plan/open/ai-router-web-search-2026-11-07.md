# Web 検索を AI-Router のサービスにする (2026-11-07)

元の調査: [web-search-for-callers-2026-11-07.md](../../research/open/web-search-for-callers-2026-11-07.md)。
関係する方針: [chat-product-split-2026-11-07.md](chat-product-split-2026-11-07.md) (ai-chat の `web_search` はこのサービスを呼ぶ)・[ai-router-rag-remnants-2026-11-07.md](ai-router-rag-remnants-2026-11-07.md) (名前の段)。
実行するエージェントへのプロンプト (サブエージェントへの分け方を含む): [ai-chat-split-prompts-2026-11-07.md](ai-chat-split-prompts-2026-11-07.md)。

## 決めたこと (2026-11-07、利用者)

- **Web 検索を AI-Router のサービス (`search`) にする。** SearXNG は 1 つだけ置き、AI-Router のインストーラが入れて設定まで済ませる。
- **AI-Router の Anthropic 互換 API は、標準のサーバー側の `web_search` を動かす。** Claude Code などのエージェントを AI-Router に向けたときに、Web 検索も使えるようにする。Open Design は、こうしたエージェントの CLI を動かして使う (調査 §1)。
- **ai-chat の `web_search` は、このサービスを呼ぶ。**
- **`yt-dlp` と `http_request` は ai-chat に残す。** 任意の URL を取りに行くものは、GPU の機械に置かない。

### 前の判断の見直し

11-01 の方針 ([ai-router-2026-11-01.md](../done/ai-router-2026-11-01.md) の §6) は、「互換 API は素のモデル呼び出しで、組み込みツールは動かさない」とした。これを次のように直す。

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

## 5. 順番

- AI-Router の名前の段 ([ai-router-rag-remnants-2026-11-07.md](ai-router-rag-remnants-2026-11-07.md) の RN1〜RN7) の後に始める。同じファイルを同時に変えないためである。
- ai-chat の方針の C3 (`web_search` をこのサービスに向ける) は、W1 の後にする。

## 6. 段と進捗

✅ は、検証が通ってから付ける。

| 番号 | 内容 | 先に要る | 状態 |
| --- | --- | --- | --- |
| W1 | サービス `search`: `ServiceKind`・方針・`capabilities`・`POST /v1/search`。SearXNG の問い合わせの部品を写す。結果の URL を取りに行かない。語と結果をログに残さない | RN1〜RN7 | ✅ 模擬の SearXNG で `search::tests` 8 件 (ログに語と結果が出ないことも)・`cargo test --workspace --locked`・clippy・管理画面の ESLint・tsc・vitest・build ([ai-router-web-search-w1-2026-11-07.md](../../prs/ai-router-web-search-w1-2026-11-07.md)) |
| W2 | Anthropic 互換 API のサーバー側の `web_search` (§2): 3 つの版・ループ・呼び手のツールとの同時・`max_uses`・ドメイン・失敗のブロック・`encrypted_content`・使用量・ストリーム・`/v1/models` の印 | W1 | |
| W3 | インストーラ: Docker・SearXNG と Valkey (ダイジェストの固定)・`settings.yml`・`[search] searxng_url`・nftables の持ち主の表・スイッチと外の URL | W1 | |
| W4 | 試験: 標準の SDK (Anthropic) で `web_search` を宣言した要求が、ストリームありとなしで通る。送り返したブロックで続きの会話が通り、書き換えたら 400。`max_uses`。宣言しない要求は今までどおり | W2 | |
| W5 | 実機: `ai-router-dev` を作り直し、入れた直後に `/v1/search` が動く。Claude Code を `ANTHROPIC_BASE_URL` で AI-Router に向け、WebSearch が動く。ai-chat の `web_search` (ai-chat の方針の I2) | W3・W4 | |
| W6 | 文書: `docs/ai-router.md` に検索のサービスとサーバー側の `web_search` (Anthropic と違うところ: 直に呼ぶ・引用なし) を書く。アプリをつなぐ文書に、エージェントの CLI を向ける手順 (Open Design の例) を書く | W5 | |

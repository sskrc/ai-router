# Web 検索のサービス `search` (段 W1、2026-11-07)

方針は [ai-router-web-search-2026-11-07.md](../plan/open/ai-router-web-search-2026-11-07.md) の §1 と W1。元の調査は [web-search-for-callers-2026-11-07.md](../research/open/web-search-for-callers-2026-11-07.md)。表の行でない、この機械のものを足す形は [ai-router-upscale-job-2026-11-01.md](ai-router-upscale-job-2026-11-01.md) (高解像度化) に、AI サービスの API の形は [ai-router-services-api-2026-11-01.md](ai-router-services-api-2026-11-01.md) に倣った。利用者向けの取り決めは [docs/ai-router.md](../../ai-router.md) の「Web 検索 (POST /v1/search)」。

AI-Router に Web 検索のサービスを足した。トークンの方針の `services` に `search` があれば、`POST /v1/search` で、この機械の SearXNG に語を渡して結果を受け取れる。サーバー側の `web_search` (W2) と、ai-chat の `web_search` (C3) は、これを使う。

## 何を変えたか

| 何 | どこ |
| --- | --- |
| `ServiceKind::Search` (`"search"`)。表の行は無い (`of_service` はこれを返さない。高解像度化と同じ) | `contract/src/ai_services.rs` |
| 要求と応答の型 `SearchRequest`・`SearchResult`・`SearchAnswer` と、型つきの呼び出し `RouterClient::search`。ルーターも同じ型で読み書きする (型は 1 か所) | `router/client/src/search.rs` |
| `POST /v1/search`。ハンドラの中身は `search_for` (W2 も呼ぶ)。要求を確かめた `Query`、SearXNG を問い合わせる `Search` (ページを読み、URL で 1 つにし、ドメインで絞り、数を埋める) | `router/src/search.rs` |
| SearXNG の部品の写し: 1 ページの問い合わせ (`search_payload`、ハーネスの `searxng_search_payload` から)・文の整え (`clean_text` と下の関数・`engine_text`・`field_clean_any`)・結果 1 件の読み (`result_of`) | `router/src/search/searxng.rs` |
| 行の無い呼び出しの入口 `admit_rowless` (方針・窓を断る・クラス・1 分の回数・同時数)。高解像度化の `begin_builtin` と最初の確かめ (`rowless_class`) を共有した | `router/src/calls.rs` |
| 設定 `[search]` (`searxng_url`・`timeout_seconds`) | `router/src/config.rs`・`router/src/cli.rs` (試験の `Config`) |
| 死活: 巡回が SearXNG の `/healthz` も調べる (登録の名前は `searxng`。表の行の系統の名前と重ならない) | `router/src/liveness.rs` |
| `GET /v1/capabilities` の `services` の `search` | `router/src/capabilities.rs`・`router/src/api.rs` |
| `Serving.search` と起動 (`Clients::support` で問い合わせる) | `router/src/completion.rs`・`router/src/server.rs` |
| 試験の道具 `testing::Logs` (ログに出たものを集める)。dev-dependency に `tracing-subscriber` (workspace は core のために前から組んでいる。`Cargo.lock` は 1 行) | `router/src/testing.rs`・`router/Cargo.toml`・`Cargo.lock` |
| 管理画面: トークンの方針の `services` の選択肢に `search` (ja「Web 検索」・en「Web search」) | `apps/ai-router-admin/src/api/types.ts`・`locales/{ja,en}.json`・`locales/locales.test.ts` |
| 利用者向けの文書 | `docs/ai-router.md` (いま動くもの・設定・方針の表・死活・API の表・エラーの表・「Web 検索」の節・`capabilities`) |
| 写しの一覧に行を足した | [repo-split-2026-11-02.md](repo-split-2026-11-02.md) の「ずれの恐れがある写し」 |

生成した型 (`apps/ai-types` の `*.generated.ts`) は変わらない (`ServiceKind` は TypeScript に書き出していない。`AI_ROUTER_WRITE_GENERATED=1` で流して差分が無いことを見た)。`docs/ai-service-protocols.md` はエンジンの取り決めで、SearXNG はそこに入らないので変えていない。

## 取り決め (`POST /v1/search`)

要求 (JSON。知らない欄は `400 invalid_json`):

| 欄 | 値 | 断るコード |
| --- | --- | --- |
| `query` | 必須。空白を 1 つにまとめたあと 1〜512 字 (`QUERY_MAX_CHARS`)。制御文字 (空白でないもの) は不可 | `invalid_query`・`query_too_long` |
| `count` | 1〜20 (`COUNT_MAX`)、既定 10 (`COUNT_DEFAULT`) | `invalid_count` (整数でなければ `invalid_json`) |
| `language` | `all`・`auto`・英字 2〜3 と 2 字の地域 (`ja`・`en-US`)。大文字小文字は SearXNG の書き方に直す | `invalid_language` |
| `categories` | `general`・`images`・`videos`・`news`・`map`・`music`・`it`・`science`・`files`・`social media` (SearXNG の既定の分類)。重なりは 1 つに。空なら SearXNG の既定 | `invalid_categories` |
| `time_range` | `day`・`month`・`year` | `invalid_time_range` |
| `allowed_domains`・`blocked_domains` | 各 64 個 (`DOMAINS_MAX`)・1 つ 255 字まで。`host` か `host/path`。スキーム・ポート・利用者・クエリ・`*` は不可。空の配列は書かないのと同じ | `invalid_domains`。両方あれば `conflicting_domains` |
| `priority` | クラス (無ければ `X-AI-Priority`、トークンの既定) | `invalid_priority` |

応答: `200 {"results": [{"title", "url", "snippet", "engine", "published"?, "thumbnail_url"?, "image_url"?}]}` と `X-AI-Class`。

断りと失敗 (どれも `{"type": "error", "error": {"code", …}}` の既存の形):

| 状態 | コード | いつ |
| --- | --- | --- |
| 403 | `service_not_allowed` | 方針の `services` に `search` が無い (本文より先に見る) |
| 503 | `not_configured` | `[search] searxng_url` が無い。`Retry-After` なし (待っても変わらない)。本文より先に見る |
| 400 | 上の表・`window_not_supported` | 要求が使えない・`X-AI-Window` を付けた |
| 429 | `rate_limited`・`too_many_running` | トークンの 1 分の回数・クラスの同時数 (既存の `Limits` のまま) |
| 503 | `unavailable` (`Retry-After: 5`) | 巡回が SearXNG を `down` と見た (問い合わせない)・届かない・時間切れ・誤りの状態・JSON のオブジェクトでない・結果が 0 件でエンジンの一部が答えていない |

## 判断

- **型は client に 1 つ。** `capabilities` と同じく、答えの型は `ai-router-client` が持ち、ルーターはそれで読み書きする。C3 の ai-chat は `ai-router-client` を読んでよい (C0 の番人) ので、`RouterClient::search` をそのまま使える。
- **結果の URL には取りに行かない。** つなぐのは `Clients::support` で SearXNG にだけ。サムネイルも URL を返すだけ (ハーネスの `attach_thumbnails`・`fetch_thumbnail` は写していない)。試験は、結果の URL を模擬の SearXNG 自身に向けて、`/search`・`/healthz` 以外の道に要求が来ないことを見る。
- **語と結果はどこにも書かない。** reqwest の誤りは URL (語を含む) を名乗るので、表示に使わず `Failure` (届かない・時間切れ・状態の番号・読めない) に置き換えてからログに書く。SearXNG の誤りの本文も読まない。巡回の誤りは `without_url()` (SearXNG の URL には運用者のパスワードが入りうる)。`Search` の `Debug` も URL を出さない。
- **ログの試験。** `testing::Logs` は、試験のプロセスに 1 つの subscriber を置き、イベントを、それが起きたスレッドが集めていればその入れ物に書く。スレッドだけの subscriber (`set_default`) では、同じ場所のログを別の試験のスレッドが先に通ると、tracing がその場所を「いらない」と覚えて取りこぼした (実際に落ちた)。わざと語をログに書くと、この試験が落ちることを確かめてから戻した。
- **足りない分は次のページで。** ドメインで絞ったあとも含めて、3 ページ (`PAGES_MAX`) まで読む。`timeout_seconds` (既定 20 秒、1〜120) は 1 回の検索の全部のページの合計。2 ページ目以降の失敗は、それまでの分を返す。
- **0 件で、エンジンの一部が答えていないときは `unavailable`。** 「無い」と「探せていない」を分けるため (CAPTCHA などで全部のエンジンが止まった SearXNG は、200 で空の結果を返す)。結果が 1 件でもあれば、そのまま返す。
- **`not_configured` は 503 で `Retry-After` なし。** 高解像度化のプログラムが無いときの `503 model_down` に合わせた。`capabilities` の `search` は、`[search]` が無ければ `unavailable` (高解像度化と同じ。`ai-router-client` の `offers` は偽)。方針の「`capabilities` に出ない」は、この形で読んだ。
- **巡回が `down` と見ていれば問い合わせない。** 表の行の `model_down` と同じ扱い。巡回は 15 秒ごとなので、戻ってから最長 15 秒は断る。
- **`batch` は窓なしで受ける。** 窓は GPU の順番待ちのためで、検索は待たない。同時数は `batch` の枠で数える。`X-AI-Window` は、高解像度化と同じく `window_not_supported`。
- **ドメインの読み方。** Anthropic の `web_search` の決まりに合わせた: サブドメインを含む・パスはその下 (区切りの `/` で見る。`/blog` は `/blogger` を含まない)・スキームは書かない。`*` (Anthropic はパスの中に 1 つ許す) は受けず `invalid_domains`。
- **言語・時間・分類は SearXNG が受けるものだけ。** 受けない値は SearXNG に送る前に 400 にする (SearXNG は 400 を返し、それが `unavailable` に見えてしまうため)。`time_range` は SearXNG の文書の 3 つ (`week` は入れていない)。`safesearch`・`pageno` は欄にしない (SearXNG の既定)。
- **写しの違い。** 語は書かれたまま送る (ハーネスは結果の文と同じく語からも `<…>` を除いていた。`Vec<T>` が `Vec` になる)。URL は `clean_text` を通さずに、`http`・`https` の絶対 URL だけを返し、長すぎるものは切らずに落とす。`//host/…` は `https:` を足す。サムネイルは `thumbnail_src` (SearXNG の画像の結果の欄) も読む (ハーネスは読んでいない)。
- **`[harness] searxng_url` は残した。** ターン API のハーネスの `web_search` は、今もこちらを読む。ターン API ごと A1 で消える。
- **アプリの名前は書いていない** (RN7 の番人はそのまま通る)。

## W2 (サーバー側の `web_search`) が使う形

```rust
// router/src/search.rs
pub async fn search_for(state: &AppState, token: &TokenRecord, headers: &HeaderMap, request: &SearchRequest)
    -> Result<(LeaseClass, Vec<SearchResult>), ApiError>;
pub struct Query;   // Query::of(&SearchRequest) -> Result<Query, &'static str>  (400 のコード)
pub struct Search;  // Search::run(&self, &Query) -> Result<Vec<SearchResult>, Unavailable>
// router/src/calls.rs
pub fn admit_rowless(state, token, headers, ServiceKind, priority: Option<&str>) -> Result<(LeaseClass, Permit), ApiError>;
```

`search_for` の `ApiError::code()` を、Anthropic の `web_search_tool_result_error` の `error_code` に写す案: `query_too_long` → `query_too_long`、ほかの 400 → `invalid_tool_input`、`rate_limited`・`too_many_running` → `too_many_requests`、`unavailable`・`not_configured` → `unavailable`。`service_not_allowed` をどうするか (宣言を 400 で断るか、失敗のブロックにするか) は W2 で決める。`headers` には `/v1/messages` の見出しが来る: その要求が `X-AI-Window` の下 (`batch`) だと、検索は `window_not_supported` になるので、W2 は検索に渡す見出しを選ぶ。`user_location` は `SearchRequest::language` (`en-US` の形) に写せる。

## どう確かめたか

- `cargo test --workspace --locked` (`apps/backend-rs`): 全部通る。router 355 (前 341、足したのは `search::tests` 8・`search::searxng::tests` 2・`config` 1・`capabilities` 1・`liveness` 1・`client_tests` 1)・core 304・contract 14・client 9・llm-wire 83・image 7 + 7。
  - `search::tests` (模擬の SearXNG: `/search` が JSON を返し、`/healthz` が `OK`、ほかの道は記録する): 結果の形と整え・語と `format=json`・`pageno`・結果の URL に要求が来ない・0 件は空の配列 / `count` (3 は 1 ページ、10 は 3 ページで URL の重なりを 1 つに、20 は 3 ページで止まる、0・21・負・小数・文字列は 400) / ドメイン (サブドメイン・パス・大文字の host・次のページで埋める・`blocked`・空の配列・両方・不正な 9 通り) / 時間・言語・分類が SearXNG の書き方で届く・断る 14 通りで SearXNG に届かない・512 字は通る・窓は断る / 届かない・500・403・429・JSON でない・配列・0 件でエンジンが答えていない・2 ページ目の失敗で 1 ページ目が残る・巡回の `down` で問い合わせない / 設定なしの `not_configured` (本文より先)・方針なしの 403 (設定なしより先)・`capabilities` の `unknown`→`up`→`down` と URL が出ない / 1 分の回数・同時数 (模擬の SearXNG で 1 件目を止めて 2 件目が 429)・`batch` と本文の `priority` / ログに語・結果の題・抜粋・URL が出ない (成功・500・403・JSON でない・エンジンが答えない・届かない・断り) のに、失敗はログに出る。
  - `liveness`: 巡回が SearXNG の `/healthz` (パスの前置きの下) を調べて `up`・届かない URL の誤りにパスワードとアドレスが出ない・404 は `down`。
  - `client_tests`: `RouterClient::search` が本物のルーターを呼んで型で読む・`conflicting_domains`・`window_not_supported`・`not_configured`・`offers(Search)` が偽。
- `cargo test -p ai-router --lib -- search liveness client_tests` を 3 回続けて通る。
- `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0。
- `scripts/check-pack-crates.sh`: OK。`python3 -P scripts/check-doc-links.py`・`check-code-doc-refs.py`・`check-settings-example.py`: OK。`python3 -m unittest discover -s scripts/tests`: 21 件 OK。`scripts/check-shell.sh` (scratchpad の venv の shellcheck-py): OK。
- 管理画面 (`corepack pnpm`、`NODE_OPTIONS=--max-old-space-size=7000`): ESLint・`tsc -p tsconfig.app.json`・vitest (10 ファイル 47 件)・`vite build`: 全部 0。`contract.test.ts` が `ServiceKind` と `SERVICE_KINDS` の並びを突き合わせる。

## 残したこと・親が決めること

- **インストーラ (W3)**: SearXNG を入れること、`ai-router.toml` に `[search] searxng_url` を書くこと。今のインストーラは `AI_ROUTER_SEARXNG_URL` を `[harness] searxng_url` に書く (`setup/container/92-ai-router.sh`)。W3 で `[search]` も書くか、`[harness]` をやめるかを決める。`ai-router-deploy.toml.example`・`ai-router-dev.toml` も W3。`[search]` を足しても `check-settings-example.py` は落ちない (インストーラの設定の表を見る道具で、ルーターの TOML の欄は見ない)。
- **アプリのトークンの方針**: インストーラが作る方針の型 (`app`・`index`) に `search` を入れるかは W3・W5 で決める (今はどちらにも無い)。
- **ハーネスの側の同じ試験**: `a_searxng_answer_is_read_and_tidied` をハーネスの `searxng.rs` にも置くのは、`chat/` を触る段 (C3)。ハーネスは `thumbnail_src` を読んでいない (画像の結果のサムネイルを取りこぼす。範囲外なので直していない)。
- **`allowed_domains` の `site:`**: 今は結果を絞るだけなので、狭いドメイン (`docs.rs` など) では 3 ページ読んでも数が埋まらないことがある。語に `site:a OR site:b` を足すと SearXNG の多くのエンジンが絞ってくれる。足すかどうかは親が決める (足すなら `search_payload` の 1 か所)。
- **応答に無いもの**: SearXNG の `answers`・`infoboxes`・`suggestions`・`corrections`・`unresponsive_engines` は返していない (方針の欄は結果の並び)。ハーネスの要約はこれらを使うので、C3 で ai-chat が同じ要約を作るなら、欄を足す (足すだけなので今の呼び手は壊れない)。
- 範囲外で気づいたこと: `docs/ai-router.md` の「クラスと上限」は `rate_per_minute` を「チャットの要求だけ」と書くが、AI サービスの API (`Call::begin`) も同じ数えに入っている (今回の検索も)。直していない。

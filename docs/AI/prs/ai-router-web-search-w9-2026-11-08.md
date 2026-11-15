# `/v1/search` の応答に SearXNG の答え・情報の箱・候補を足した (段 W9、2026-11-08)

方針は [ai-router-web-search-2026-11-07.md](../plan/done/ai-router-web-search-2026-11-07.md) の W9。`/v1/search` を作った段は [ai-router-web-search-w1-2026-11-07.md](ai-router-web-search-w1-2026-11-07.md) で、ai-chat の `web_search` がこれを先送りした理由は [chat-product-split-c3-2026-11-08.md](chat-product-split-c3-2026-11-08.md) の「Web 検索」(AI-Router を通す検索の要約には、答え・情報の箱・候補が出ない)。利用者向けは [docs/ai-router.md](../../ai-router.md) の「Web 検索 (POST /v1/search)」。

**結論**: `POST /v1/search` の応答に、SearXNG が語そのものに答えたもの (`answers`)・百科事典の情報の箱 (`infoboxes`)・ほかの検索の語の候補 (`suggestions`) を足した。SearXNG が何も言わなければ欄を書かないので、応答は前と同じ `{"results": [...]}` のまま。`ai-router-client` には全部を返す `search_answer` を足し、結果だけを返す `search` はそのまま残した (チャットサーバーが使っている)。

## 何を変えたか

| 何 | どこ |
| --- | --- |
| 応答の型 `SearchAnswer` に `answers`・`infoboxes`・`suggestions` (空なら書かない・無ければ空として読む)。新しい型 `SearchInstantAnswer` (`text`・`url`?) と `SearchInfobox` (`title`・`content`・`url`?)。全部を返す `RouterClient::search_answer`。`search` はその結果だけを返す (HTTP を呼ぶのは `search_answer` の 1 か所) | `router/client/src/search.rs` |
| SearXNG の答え・情報の箱・候補の読み方 (`answer_of`・`infobox_of`・`suggestion_of`) と上限の定数。`clean_text` が制御文字を空白にする (結果の文にも効く) | `router/src/search/searxng.rs` |
| `Search::run` が `SearchAnswer` を返す。1 ページ目から `besides` で読み、ドメインで絞る (`Domains::admit_from`)。結果が 0 件でも、答えか情報の箱があれば `unavailable` にしない。`search_for` は `SearchAnswer` を、`search_in_chat` (サーバー側の `web_search`) は今までどおり結果だけを返す | `router/src/search.rs` |
| 試験 | `router/client/src/search.rs`・`router/src/search/tests.rs`・`router/src/search/searxng.rs`・`router/src/client_tests.rs` |
| 利用者向けの文書 | `docs/ai-router.md` (いま動くもの・機能の一覧・「Web 検索」の例と「結果のほかに SearXNG が言うこと」) |

`/v1/capabilities` は検索が使えるかだけを言い、応答の形を言わないので変えていない。OpenAPI の記述はこのリポジトリに無い。生成する型 (`apps/ai-types` の `*.generated.ts`) は、検索の型を TypeScript に書き出していないので変わらない (`AI_ROUTER_WRITE_GENERATED=1 cargo test --workspace --locked -- the_frontend` で流し、差分が無いことを見た)。

## 取り決め

```
POST /v1/search {"query": "rust programming language"}
→ 200 {"results": [...],
       "answers": [{"text": "…", "url": "https://…"}],
       "infoboxes": [{"title": "Rust (programming language)", "content": "…", "url": "https://en.wikipedia.org/wiki/…"}],
       "suggestions": ["rust programming language book", …]}
```

| 欄 | 中身 | 上限 |
| --- | --- | --- |
| `answers` | SearXNG が語に答えたもの (計算・定義・エンジンの即答)。`text` と、あれば出どころの `url` | 3 つ・240 字 |
| `infoboxes` | 情報の箱 (Wikipedia・Wikidata など)。`title`・`content`・あれば `url`。題と本文が両方空のものは返さない | 3 つ・題 120 字・本文 220 字 |
| `suggestions` | ほかの検索の語の候補 (文字列) | 5 つ・160 字 |

文は結果と同じく `clean_text` を通す (タグを除き、実体参照を読み戻し、制御文字を空白にし、空白を 1 つにまとめ、字数で切る)。`url` は結果と同じ決まり (`http`・`https` の絶対 URL・2,048 字まで・空白と制御文字なし) に合うものだけで、合わなければ `url` を書かずに残りを返す。

## 判断

- **空の欄は書かない (空の配列にしない)。** W1 の流儀に合わせた: 結果の欄で、いつも書くのは `results`・`title`・`url`・`snippet`・`engine` で、あるときだけのもの (`published`・`thumbnail_url`・`image_url`) は無ければ書かない。要求の `categories` も空なら書かない。3 つの欄は「SearXNG が言ったときだけある」ものなので後者に当たる。書かなければ、SearXNG が何も言わない検索 (多くの検索) の応答は前のものとバイトまで同じで、今の呼び手と文書の例 (`{"results": []}`) がそのまま正しい。読む側は `#[serde(default)]` で、無い欄を空として読む。`SearchAnswer` は知らない欄を断らない (`deny_unknown_fields` が無い) ので、この段より前のクライアントも、新しい応答を読める。
- **`search` を残し、`search_answer` を足した。** チャットサーバーの `RouterSide` (`chat/apps/backend-rs/server/src/turns/services.rs`) が `RouterClient::search` の `Vec<SearchResult>` を使う。返す型を変えると `chat/` が組み上がらない。結果だけが欲しい呼び手の口としても残す。HTTP を呼ぶのは `search_answer` だけで、`search` はその結果を取り出すだけ (古い形を読むための別の道ではない)。
- **形は SearXNG の固定の版の実物に合わせた。** インストーラが固定する `searxng/searxng:2026.11.6-ac11e14c5` の中を `ai-router-dev` で読んだ (`searx/webutils.py` の `get_json_response`・`result_types/answer.py`・`result_types/_base.py` の `LegacyResult`・`engines/wikipedia.py`・`wikidata.py`・`jisho.py`・`cloudflareai.py`)。
  - 答えはオブジェクトで、文は `answer`、出どころは `url` (`Answer`)。天気 (`WeatherAnswer`) と翻訳 (`Translations`) は `answer` を持たないので返さない (文にできる 1 行が無い)。古い SearXNG は文字列を返していたので、文字列も読む (運用者が自分の SearXNG を渡せるため。外のデータの版の違いの読み方で、AI-Router 自身の古い形の互換ではない)。
  - 情報の箱は辞書のままの結果 (`LegacyResult`) で、題は `infobox` にあり、`title` は空の文字列になる。ページは `id` (Wikipedia・Wikidata) か、`urls` の最初の URL (jisho)。どちらも無いもの (Cloudflare AI) もある。
  - 候補は文字列の集合。
- **上限の数はハーネスの数。** ハーネスの要約 (`chat/apps/backend-rs/harness/src/searxng.rs`) が使う数 (答え 3・240 字、候補 5・160 字、情報の箱 3・題 120 字・本文 220 字) にした。W1 が結果の題と抜粋にハーネスの数 (160・360) を写したのと同じで、ai-chat が要約に使うときに、直に SearXNG を呼ぶ道と同じ量になる。
- **1 ページ目だけを読む。** 答えと情報の箱を出すエンジンは `paging` を持たず (SearXNG の既定は `False`)、2 ページ目には呼ばれない。プラグイン (単位の換算・ハッシュなど) も 2 ページ目には答えない。2 ページ目以降を読むのは結果の数を埋めるためだけ。
- **ドメインは答えと情報の箱にも効く。** `allowed_domains` は「このドメインの結果だけ」の約束なので、Wikipedia の情報の箱を `docs.rs` に絞った検索で返すと、約束を破る。そこで、答えと情報の箱を、その `url` で結果と同じに絞る (`Domains::admit_from`)。`url` の無いもの (SearXNG が自分で計算した答え・ページの無い情報の箱) は、`allowed_domains` のときは返さない (そのドメインのものと言えない)。`blocked_domains` のときと絞らないときは返す。候補は語で、ページではないので絞らない。
- **答えか情報の箱は「見つかったもの」。** W1 は「結果が 0 件で、エンジンの一部が答えていない」を `unavailable` にした (「無い」と「探せていない」を分けるため)。答えか情報の箱があれば、SearXNG は何かを見つけているので、200 で返す (ドメインで絞った後で数える)。候補だけのときは、見つかったものに数えない (別の語の案で、答えではない)。
- **制御文字は空白にする (結果の文にも効く)。** 頼まれたのは「外の文の制御文字を通さない」ことで、W1 の `clean_text` はタグを除いても制御文字 (`\u{0}`・`\u{1b}` など、空白でないもの) を通していた (`split_whitespace` は空白の制御文字だけを除く)。結果の文と同じ扱いにするため、文を整える 1 か所 (`clean_text`) で空白にした。結果の `title`・`snippet`・`engine`・`published` にも効く。ハーネスの写しとはこの点で違う (下の「残したこと」)。
- **サーバー側の `web_search` (W2) は変えていない。** Anthropic の `web_search_tool_result` は `web_search_result` の並びだけを持ち、答えや情報の箱を置く場所が無い。`search_in_chat` は結果だけを返す。
- **訂正 (`corrections`) と答えなかったエンジン (`unresponsive_engines`) は足していない。** W9 は 3 つの欄の段。ハーネスの要約はこの 2 つも使うので、ai-chat が要るなら同じ形で足せる (足すだけ)。
- **ログには書かない。** 3 つの欄も語と結果と同じく呼び手のもので、ログに書かない (試験に印を足した)。

## どう確かめたか

- 足した試験は 4 つ。前からの 2 つを広げた。
  - `ai-router-client` の `search::tests::an_answer_without_what_searxng_says_besides_reads_and_writes_as_before`: 3 つの欄の無い応答 (この段より前のルーター、何も言わない検索) を空として読み、書き戻すと同じ JSON。既定の `SearchAnswer` は `{"results": []}`。知らない欄 (`corrections`、答えの中の知らない欄) は読み飛ばす。
  - `search::tests::what_searxng_says_besides_the_results_comes_with_them` (模擬の SearXNG、固定の版の形): 答え 5 つ (オブジェクト・天気・古い文字列・長い文と `javascript:` の URL・4 つ目) から 3 つ、タグ・実体参照・エスケープの列・制御文字を除き 240 字で切る。情報の箱 5 つから 3 つ (`id` の URL・`urls` の 2 つ目の URL・URL でない `id`・空のものを除く・題 120 字と本文 220 字)。候補は空・数・null を除いて 5 つ・160 字。`corrections` は出ない。2 ページ目の答え・情報の箱・候補は出ない。応答の全文に制御文字・`\u00`・`<` が無い。ルーターは答えと情報の箱の URL に取りに行かない。3 つの欄が無い・空・SearXNG の形でない (文字列・オブジェクト・null の並び) ときは、前と同じ `{"results": [...]}`。
  - `search::tests::what_searxng_says_besides_is_kept_to_the_domains`: 絞らない・`allowed_domains` (URL の無い答えと情報の箱を除く)・`blocked_domains` (URL の無いものは残る)。候補はどれでも残る。結果 0 件・エンジンの一部が答えない・情報の箱だけ → 200。同じでドメインで情報の箱が消える → `unavailable`。答えだけ → 200。候補だけ → `unavailable`。
  - `search::searxng::tests::the_text_passes_on_no_control_character`: 結果の題・抜粋・エンジンの制御文字 (`\u{0}`・`\u{1b}`・`\u{85}`・`\u{7f}`・`\u{9b}`・`\u{8}`) が空白になる。答え・情報の箱・候補も同じ。答えの URL に制御文字があれば URL を落とす。文の無い答え・情報の箱・候補は無し。
  - 広げた: `search::tests::the_words_and_the_results_stay_out_of_the_log` (答え・情報の箱・候補の印がログに出ない)、`client_tests::a_search_is_asked_and_its_results_read` (本物のルーターを `search` と `search_answer` で呼び、`search` は結果だけ・`search_answer` は 3 つの欄も型で読む・設定なしの `not_configured`)。
- ミューテーション (1 つずつ入れて、落ちることを見て戻した。7 つ):
  - M1 `answers` をいつも書く → クライアントの試験・`a_search_answers_what_searxng_found`・`what_searxng_says_besides_the_results_comes_with_them` が落ちる。
  - M2 `suggestions` の `#[serde(default)]` を外す (古い形を読めない) → クライアントの試験が落ちる。
  - M3 URL の無い答えと情報の箱を `allowed_domains` でも残す → `what_searxng_says_besides_is_kept_to_the_domains`。
  - M4 答えの数の上限を外す → `what_searxng_says_besides_the_results_comes_with_them`。
  - M5 `clean_text` の制御文字の置き換えを外す → `the_text_passes_on_no_control_character`・`what_searxng_says_besides_the_results_comes_with_them`。
  - M6 どのページからも読む → `what_searxng_says_besides_the_results_comes_with_them`。
  - M7 答えと情報の箱を「見つかったもの」に数えない → `what_searxng_says_besides_is_kept_to_the_domains`。
  - 一度目は、戻すときに元の更新時刻のまま写したので、cargo が戻したファイルを組み直さず、M1 の変異が後の回に残った (関係の無い試験が落ちた)。新しい時刻で書き戻すようにして、全部を流し直した。上の結果は流し直しのもの。
- `cargo test --workspace --locked` (`apps/backend-rs`): 全部通る。router 415 (前 412)・client 12 (前 11)・core 307・llm-wire 99・harness 186・contract 13・host-contract 3・image 7 + 7。1 回目は `llm-wire` の `a_body_held_back_keeps_the_call_no_longer_than_its_idle_or_its_stop` が落ちた (呼び出しが 1.5 秒より短いことを壁時計で見る試験で、全体を並べて流す負荷で越えた。検索とは関係が無い)。単独で 3 回続けて通り、`--no-fail-fast` の全体の流し直しでも通った。
- `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0。
- `scripts/check-pack-crates.sh`: OK。`python3 -P scripts/check-doc-links.py`・`check-code-doc-refs.py`: OK。
- `chat/apps/backend-rs` の `cargo check --workspace --all-targets`: 通る (`ai-router-client` を path で読むので、変えたクライアントで組み上がることを見た)。

## 残したこと

- **ai-chat が使うこと。** ハーネスの `router_search_payload` (`chat/apps/backend-rs/harness/src/searxng.rs`) は `RouterSearch::search` (結果だけ) を呼び、答え・情報の箱・候補は空のまま。`search_answer` に替えて、3 つの欄を SearXNG の形に写せば、直に SearXNG を呼ぶ道と同じ要約になる。`chat/` の段 (この段は `chat/` を触っていない)。
- **ハーネスの読み方の不具合 (範囲外、直していない)。** ハーネスの `run_web_search` は、答えを `clean_text_value` で読む。固定の版の答えはオブジェクトなので、モデルにはオブジェクトの JSON の文字列が 240 字で切れて渡る (`answer` の欄は最後にあるので、切れて消えうる)。情報の箱の題は `label`・`title` から読むが、固定の版では題は `infobox` にあり、`title` は空なので、題がいつも空になる。どちらも直に SearXNG を呼ぶ道の不具合で、ai-chat の段で直す。`a_searxng_answer_is_read_and_tidied` は結果だけを見るので、これを見ていない。
- **写しの表。** ルーターの写し (`router/src/search/searxng.rs`) は、ハーネスと次の点で違うようになった: 制御文字を空白にする・答えと情報の箱を固定の版の形で読む。[repo-split-2026-11-02.md](repo-split-2026-11-02.md) の「ずれの恐れがある写し」の SearXNG の行に足すべきだが、その文書にはほかの作業のまだコミットしていない変更があるので、この段では触っていない (写しの先頭の注釈には書いた)。

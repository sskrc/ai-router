# 互換 API のサーバー側の `web_search` (段 W2・W4、2026-11-07)

方針は [ai-router-web-search-2026-11-07.md](../plan/open/ai-router-web-search-2026-11-07.md) の §2 と W2・W4。元の調査は [web-search-for-callers-2026-11-07.md](../research/open/web-search-for-callers-2026-11-07.md) の §3 (Anthropic の取り決めの出典)。検索そのものは W1 の [ai-router-web-search-w1-2026-11-07.md](ai-router-web-search-w1-2026-11-07.md)。互換 API の拡張は [chat-product-split-r-2026-11-07.md](chat-product-split-r-2026-11-07.md)・[chat-product-split-r5-2026-11-07.md](chat-product-split-r5-2026-11-07.md)、思考の署名は [anthropic-thinking-signature-tool-search-2026-10-28.md](anthropic-thinking-signature-tool-search-2026-10-28.md)。利用者向けの取り決めは [docs/ai-router.md](../../ai-router.md) の「サーバー側の `web_search`」。

AI-Router の Anthropic 互換 API (`POST /v1/messages`) が、呼び手が標準の形で宣言したサーバー側の `web_search` を動かす。Claude Code などのエージェントを AI-Router に向けたとき、Web 検索も使える。取り決めは、2026-11-08 に Anthropic の文書 (Web search tool・Server tools・Streaming messages・Models overview) を読み直して合わせた。

読むだけの子のレビューの指摘を直してからコミットした。レビューは、SDK の確認 25 件を自分のビルドで流し直し、試験を 8 回続けて流して揺れが無いことを見た。公式の文書との照合と、悪意のある呼び手の実測もした。暗号の所見は「足りる」。直したのは次の 8 つ:

- 方針 §2 への書き足し
- 送り返されたブロックの順の検査
- 1 分の回数が尽きた後も 1 つの要求が行を呼び続けること
- 検索の語が外へ出ることの文書
- 古いコメントと、印の判定が 2 か所にあったこと
- 続きの要求の `message_start` の記述
- 封じる鍵を要求ごとに読んでいたこと
- コードの実行から呼ばれたブロックを受けていたこと

## 何を変えたか

| 何 | どこ |
| --- | --- |
| 宣言の読み (`Declared::read`)・モデルに見せる道具 (`function_tool`)・送り返されたブロックの読み (`call_of`・`result_of`・`History`)・ループの 1 歩 (`Turn::plan`・`search`・`go_on`・`run_pending`・`finish`)・モデルに渡す結果の文 (`result_text`)・止まり方 (`stop_reason`) | `router/src/web_search.rs` (新) |
| `encrypted_content` の封と読み戻し (`Sealer`) | `router/src/web_search/sealed.rs` (新) |
| 宣言を `tools` から読む・送り返された返事を歩に分けて読む (`Said`)・ターンの始まり | `router/src/anthropic_wire.rs` の `parse`・`read_assistant` |
| 返事のブロック: 検索の呼び出しを `server_tool_use` に (`call_block`)・前の歩のブロックと使用量 (`render_turn`)・ストリームの歩の終わりと結果のブロック (`Stream::step`・`block`)・`stop_reason` (`pause_turn`・`tool_use`) | 同上 |
| 要求のループ: 宣言を断る (`web_search_not_allowed`・`web_search_not_supported`)・送り返された結果を読み戻す・残った検索を先に・歩ごとに枠とモデルを取る・検索の間は放す・強いた `tool_choice` を 1 歩目だけに (`after_search`)・切断で止める。封じる道具は 1 つをプロセスで持つ (`Serving::sealer`) | `router/src/completion.rs` の `serve`・`Serving` |
| 送り返されたブロックの順 (`History::user`・`block`・`called`・`answered`・`ended`・`check_end`)・1 分の回数が尽きた後の最後の歩 (`Turn::spent`) | `router/src/web_search.rs` |
| `ChatRequest` の `web_search`・`searches`、`StreamWriter` の `step`・`block` (既定は何もしない。OpenAI の形は呼ばない) | `router/src/chat_request.rs` |
| チャットの中の検索 `search_in_chat` (1 分の回数に数え、同時実行の席は取らない)・`Domains::of` (宣言のドメインを同じ決まりで確かめる) | `router/src/search.rs` |
| 秘密 `content_key` (`Db::content_key`。`session_key` と同じ作り方を `secret` 1 つに) | `router/src/db.rs`・`schema.sql` (コメントだけ。表は同じ) |
| `/v1/models` の `capabilities.server_tools`・`capabilities` の行と束の `web_search` (判定は `models::runs_web_search` の 1 か所: 方針の `search`・SearXNG の有無・行の `tools`) | `router/src/models.rs`・`capabilities.rs`・`router/client/src/capabilities.rs` (`RowInfo::web_search: Option<bool>`・`BundleInfo::web_search: bool` を足しただけ) |
| 依存 `ring` (`default-features = false`)。workspace は rustls のために前から組んでいる (`Cargo.lock` は 1 行) | `router/Cargo.toml`・`Cargo.lock` |
| 試験: 模擬の SearXNG を `testing` に移して共有 (`Searxng`・`search_at`。W1 の試験はそれを読む) | `router/src/testing.rs`・`search/tests.rs` |
| 利用者向けの文書 | `docs/ai-router.md` (いま動くもの・API の表・エラーの表・`/v1/models`・ツール・クラスと上限・「サーバー側の `web_search`」の節・Web 検索・`capabilities`) |

生成した型 (`*.generated.ts`) は変えていない (`/v1/models` と `capabilities` は TypeScript に書き出していない)。`docs/ai-service-protocols.md` はエンジンの取り決めで、互換 API を書いていないので変えていない。

## 取り決め

### 宣言

- 受ける版: `web_search_20250305`・`web_search_20260209`・`web_search_20260318`。どれも同じに、直に呼ぶ。ほかの `web_search_…` と版なしの `web_search` は `400 unsupported_tool_version`。
- `name` は `web_search` だけ。宣言 2 つ・呼び手のツールと同じ名前・`max_uses` が 1 以上の整数でない・`allowed_callers` が文字列の配列でない・`response_inclusion` が `full`・`excluded` でない: `400 invalid_web_search_tool`。
- `max_uses` の既定は 10 (`DEFAULT_MAX_USES`)。`allowed_domains`・`blocked_domains` は W1 の決まり (`Domains::of`。両方は `conflicting_domains`、`*` を含め読めないものは `invalid_domains`)。`user_location` は `type: approximate` と 4 つの欄の 1 つ以上を要り (`invalid_user_location`)、`country` だけを SearXNG のロケールに写す (`LOCALES`: SearXNG の `sxng_locales` にある地域つきのもの 55 か国。無い国は言語を送らない)。`allowed_callers`・`response_inclusion` は読んで捨てる。`cache_control`・`defer_loading`・`strict`・`citations` などは読まない (呼び手のツールの知らない欄と同じ)。

### ブロックの形と順

- モデル (行) には `web_search` を `query` 1 つの関数の道具として、宣言の場所に見せる。説明は宣言によらず固定。
- 呼び手には起きた順に: 各歩のモデルのブロック (思考・文・`server_tool_use`)、その歩の検索の `web_search_tool_result` (歩の呼び出しが 2 つなら `server_tool_use` 2 つのあとに結果 2 つ)、次の歩…。
- `server_tool_use` の `id`: Anthropic の行の `toolu_X` は `srvtoolu_X` (行に同じ id を返せる)、ほかは `srvtoolu_` + 24 桁の 16 進。行に返す id は `row_id_of` (`srvtoolu_X` → `toolu_X`) で、ループの中も後の要求も同じ (Anthropic の行のブロックをそのまま返すときだけ、行の id そのもの)。
- `web_search_result`: `url`・`title`・`encrypted_content`・`page_age` (SearXNG の `publishedDate`。無ければ null)。モデルに渡す文は `[n] 題\nURL: …\nPublished: …\n抜粋` (`result_text`)。読み戻しも同じ関数で、ループの中と同じ文になる。
- ストリーム: `server_tool_use` は `content_block_start` (`input: {}`)・`input_json_delta` 1 つ・`content_block_stop`。結果は `content_block_start` に丸ごと・`content_block_stop`。`index` は通し。Anthropic の文書の例 (Streaming messages の「web search tool use」) と同じ並び。`message_delta` の `usage` は全部の歩の和と `server_tool_use.web_search_requests` で、これが最終の値。
- `message_start` の `input_tokens` は、行が返事の前に読んだ量を言ったときだけ 1 歩目のその値 (Anthropic の行)、ほかの行は前から 0。残った検索の結果がモデルより先に出る続きの要求でも 0 になる (結果のブロックを出す時点では、行はまだ何も言っていない)。見積もりは入れなかった: 窓の数え方は行ごとに違い、`message_delta` が正しい値を言うので、近い値を作っても呼び手が頼れるものにならない。
- `stop_reason`: 検索の呼び出しが残った歩で終わるとき、呼び手のツールもあれば `tool_use`、検索だけなら `pause_turn` (`web_search::stop_reason`)。ほかは行の言ったとおり。
- 宣言した要求の `usage` にはいつも `server_tool_use` がある (0 も)。宣言しない要求には出さない (今までどおり)。

### ループと上限

- 1 つの要求でモデルを呼ぶのは 10 回まで (`STEPS_PER_REQUEST`)。10 回目の歩が検索を頼んだら、動かさずに `pause_turn` (文書: 「A paused turn can end with a `server_tool_use` block whose tool has not run yet」)。送り返された要求は、その検索を最初に動かす。
- 長さ (`max_tokens`) や拒否で切れた歩の検索の呼び出しは、動かさず、見せもしない (途中で切れた呼び出しを残すと、次の要求が `invalid_web_search_block` になるため)。
- 行の枠とモデルは 1 歩ごとに取り、検索の間は放す (ハーネスと同じ)。トークンの同時実行の席と束の行は、要求の間ずっと持つ。行は要求の間で替えない。
- `tool_choice` で道具を強いた要求は、検索した歩のあと `auto` にする (強い続けると歩ごとに検索する)。
- **1 分の回数が尽きた後の最後の 1 歩** (`Turn::spent`)。検索が `too_many_requests` で断られたら、モデルにそれを伝え (「検索せずに答えて」と添える)、次の歩をその要求の最後にする。その歩がまた検索を頼んだら、動かさずに `pause_turn` で返す (最終として本文だけを返す案は採らなかった: 検索を頼んだ歩は本文が空のことが多く、呼び手は答えの無い返事を「答え」として受け取ってしまう。`pause_turn` なら呼び手は続けるかを決められる)。続きの要求は、それ自身が 1 分の回数に数えられるので、回数が戻るまではモデルを呼ぶ前に `429 rate_limited` になる。だから回数が尽きた後に 1 つの要求が呼ぶのは、多くて 1 歩。
  - 検索の道具をその歩だけ行に見せない案 (レビューの案) は採らなかった。Anthropic の行の思考の署名は送った `tools` に結び付く ([anthropic-thinking-signature-tool-search-2026-10-28.md](anthropic-thinking-signature-tool-search-2026-10-28.md))。道具を外すと、前の歩の思考がその印で外れ、ツールの呼び出しの続きで思考を送れなくなる。道具を残し、`too_many_requests` の文で答えるように促すほうが、行を壊さない。
  - `max_uses` を超えた呼び出しと入力の悪い呼び出しは、検索をせず 1 分の回数も使わないので、10 歩の上限だけで縛る (`docs/ai-router.md` の「クラスと上限」に書いた)。

### `max_uses` の数え方

- ターンは、呼び手の最後の「自分のメッセージ」(ツールの結果だけの user メッセージを除く) から始まる (Anthropic の文書: 「A request continues a turn when it resumes after `pause_turn` or when its last message contains only `tool_result` blocks」)。そこから後の assistant メッセージの `server_tool_use` を数え (`History::turn_calls`)、この要求の呼び出しは続きの番号。番号が `max_uses` を超えたら検索せず `max_uses_exceeded`。失敗も入力の悪い呼び出しも 1 回に数える (「Failed searches count against the limit」)。

### 送り返されたブロックの順

Anthropic の API が守る順だけを受ける (Server tools の文書。`History`)。違えば、モデルを呼ぶ前に `400 invalid_web_search_block`。

- 呼び出しと結果は id で組になる。結果は呼び出しと同じ返事の中にあるか、結果の無いまま残った呼び出し (呼び手のツールと同時・`pause_turn`) なら次の返事の最初のブロック (「the next response starts with the result block」)。
- 残る呼び出しは、その返事の最後の呼び出しの並びの中にある (後ろに文や結果が無い)。そのあとに来てよいのは、呼び手のツールの結果だけの user メッセージ 1 つ (文を足すと、ターンが答えの無い呼び出しを残して終わる。文書の Warning の 400)。呼び手のツールと同時に残った呼び出しで要求が終わってはいけない (呼び手のツールに答えが無い)。
- 1 つの id は 1 つの呼び出し。同じ id の 2 つ目の呼び出し・呼び出しの無い結果・2 つ目の結果は断る。
- 同じ返事の中では、呼び出しとその結果の間に文があっても受ける。文書が「位置でなく id で組になる」と書いており、Anthropic の行が呼び出しのあとに文を書いた歩は、ルーター自身がその順で返す (行のブロックを来たまま返すので並べ替えられない) ため。
- コードの実行から呼ばれたブロック (`caller` が `{"type": "direct"}` でないもの) は、AI-Router にコードの実行が無いので `400 unsupported_content`。黙って直の呼び出しとして読まない。
- レビューの実測は試験になっている (`blocks_out_of_order_are_refused`)。
  - P1: 呼び手のツールと同時の返事 → 平文の user → 結果だけの assistant → user。前は 200 で、行に崩れた並びが届いた。
  - P9: 呼び手のツールと同時の返事で要求が終わる。前は 200。
  - P2: 同じ id の呼び出しが 2 つ。前は 200 で、結果が同じ `tool_use_id` で 2 つ返った。
  - ルーターが返す順 (1 歩の呼び出し 2 つとその結果、呼び手のツールと同時の続き、`caller: direct`) は通ることも見る。

### 失敗のコード

| 何 | `error_code` |
| --- | --- |
| SearXNG が答えない・巡回が `down` と見た・`[search]` が無い (`not_configured`) | `unavailable` |
| トークンの 1 分の回数 (`rate_limited`) | `too_many_requests` |
| 語が 512 字を超える | `query_too_long` |
| モデルの入力に文字列の `query` が無い・空・制御文字 (`invalid_query`) | `invalid_tool_input` |
| `max_uses` を超えた | `max_uses_exceeded` |

`request_too_large` は使わない (宣言のドメインは要求の初めに 400 で断る)。応答は 200 のまま。モデルにも失敗の文 (`error_text`) を渡す。

### 使えないトークン (`service_not_allowed` の扱い)

方針の `services` に `search` が無いトークンが宣言したら、**`400 web_search_not_allowed` で断る**。候補は「断る」「宣言を無視する」「`unavailable` の失敗にする」だった。無視すると、呼び手は検索されないことに気づかずに答えを受け取る。`unavailable` は「いま使えない」の意味で、方針で決まった恒久の不可と混ざる。Anthropic も、組織が Web 検索を切っていれば 400 (`invalid_request_error`) で断る (Web search tool の文書)。403 にしなかったのは、Anthropic と同じく要求の形の誤りとして SDK に `BadRequestError` で出すため。一方、`[search]` が無い機械は、運用の状態として方針どおり `unavailable` の失敗のブロックにした (`/v1/models` は偽を言う)。

ほかに、行のモデルがツールを呼べないと分かっている (`tools` が `false`) 行は `400 web_search_not_supported` にした (`/v1/models` が偽を言う行で、Ollama は道具つきの要求を断る)。

### `encrypted_content`

- 形: base64url (詰め物なし) で `[版 1][nonce 12][ChaCha20-Poly1305 の暗号文 + タグ 16]`。中身は `Found` (題・URL・抜粋・公開日) の JSON。結果 1 件ごと。
- 鍵: `router.db` の `secrets` に新しい秘密 `content_key` (32 バイト、はじめて要るときに作る) を置き、HKDF-SHA256 (塩なし、info `ai-router web_search_result v1`) でこの用途の鍵を作る。短いトークンの鍵 (`session_key`) は使わない: 用途が違い、短いトークンの鍵を回す (`token rotate-session-key`) と会話の検索の結果まで読めなくなるのは困るため。`content_key` から用途ごとに鍵を作るので、後で別の封じたものを足しても鍵は分かれる。
- 署名: AEAD のタグで足りるので、別の HMAC は付けない。鍵を持つのはルーターだけで、タグが通るのはルーターが封じたものだけ (書き換え・切り取り・別の鍵はどれも開かない)。
- 結び付け (AAD): 版・トークンの id・`server_tool_use` の id (長さつき)。別のトークンの結果は使い回せない (短いトークンは元のトークンの id なので、同じアプリのトークンの中では持ち込める。利用者の名は呼び手が名乗るもので、変わると会話が壊れるので入れない)。別の呼び出しの下に移すこともできない。同じトークンの別の会話への持ち込みは防がない (Anthropic も同じ。中身は公開の検索結果で、持ち込めるのは自分が受け取ったものだけ)。
- 封じる道具 (`Sealer`) は、はじめて要るときに `content_key` を 1 回読んで作り、プロセスで 1 つ持つ (`Serving::sealer`、`tokio::sync::OnceCell`)。読んだ鍵の写しは、この用途の鍵を作ったらすぐ 0 で埋める。`Sealer` の `Debug` は鍵を出さない。
- 欠け・書き換え・別のトークン・別の呼び出し・別の鍵 (データベースの作り直し): どれも `400 invalid_encrypted_content`、モデルを呼ぶ前 (`completion::serve` の初め、同時実行の数に数える前)。古い鍵を「期限切れ」として通す道は作らなかった: データベースを作り直すとトークンも替わり、どのみち結び付けで開かないため。
- 回す手段は置かない (鍵は `router.db` と同じだけ生きる)。版のバイトで、後で形を替えられる。
- 平文の `url`・`title`・`page_age` は読まない。読み戻すのは封じた中身だけ (呼び手が題を書き換えても、モデルに渡るのは検索したときの文)。失敗のブロックは封じない (知っているコードだけを受け、モデルに渡すのは固定の文)。
- 結果の中身はログに出さない (W1 の検索の決まりのまま。ループと読み戻しも中身を書かない。試験がログを見る)。

### R の拡張との関係

- `X-AI-End-User`・`X-AI-Prefer-Row`: 行選びは要求の初めに 1 回。束の前の行の覚えは、最後の歩が答えたあとに 1 回。
- `X-AI-Wait-Events`: 知らせは最初の中身より前だけ (R3 の取り決め)。残った検索 (`pause_turn` の続き・呼び手のツールの結果の要求) は枠を取る前に動かし、その結果のブロックは枠を得てから、モデルの言葉の前に出す。だから待ちの知らせはその前に出る。2 歩目からの枠の待ちは知らせない。
- 窓 (`X-AI-Window`): 検索は窓に入れない。`search_in_chat` は見出しを読まない (W1 の罠 `window_not_supported` を通らない) ので、窓の下の要求も検索できる。クラスはチャットの要求のもの。
- 思考の署名: 歩をまたぐとき、Anthropic の行の返事のブロック (`wire_blocks`、`bind_blocks` の印つき) を assistant のメッセージに付けて返す。道具の並びは要求の間で同じで、宣言の中身によらず同じ道具を見せるので、印が合い、思考は署名ごと届く。後の要求で送り返されたら、`server_tool_use` を行の `tool_use` (行の id) に戻し、結果ごとに歩に分けて、歩ごとに思考を付け直す (`attach_thinking`)。試験 `an_anthropic_rows_signed_thoughts_go_on_through_the_searches` が、ループの中と送り返しのあとで、行に届くブロックが同じことを見る。

## どう確かめたか

- `cargo test -p ai-router --lib -- web_search search:: models::`: 通過。`web_search::tests` 20 件・`web_search::sealed::tests` 2 件・`models` の束の印。`-- web_search search:: completion::` を 5 回続けて流し、74 件が毎回通った。
  - `a_declared_search_runs_and_the_model_goes_on` (ストリームあり・なしで同じ形・ID・結果・使用量の和・モデルに見せた道具と結果・ログに語と結果が無い・結果の URL に行かない)
  - `the_blocks_sent_back_go_on_with_the_conversation` (OpenAI 互換・Ollama・Anthropic の 3 系統で、送り返しの読み戻しがループの中と同じ)
  - `a_changed_or_anothers_encrypted_content_is_refused` (書き換え・欠け・別の呼び出し・別のトークンが 400、モデルを呼ばない。平文の題の書き換えは読まない)
  - `max_uses_counts_the_searches_of_the_turn` (超えると `max_uses_exceeded`・前の要求の検索を数える・新しいターンで戻る)
  - `a_tool_of_the_callers_beside_a_search_stops_the_request` (ストリームあり・なし。`tool_use` で止まり、次の要求の最初のブロックが結果。3 つめの要求でも同じに読む)
  - `a_failed_search_is_a_block_of_its_own` (`unavailable` 2 通り・`invalid_tool_input`・`too_many_requests`・`query_too_long`)
  - `the_declaration_keeps_the_search_to_its_domains_and_place` (許す・断るドメイン・`user_location` の `JP` が `ja-JP`・ロケールの無い国・400 の 6 通り)
  - `the_versions_and_the_fields_of_the_declaration` (3 つの版と欄、400 の 9 通り)
  - `who_may_search_and_a_request_without_the_declaration` (`web_search_not_allowed`・宣言なしの呼び手の `web_search` は `tool_use` のまま・`usage` に `server_tool_use` が無い・ツールを呼べない行の `web_search_not_supported`)
  - `the_steps_of_a_request_end_in_pause_turn` (ストリームあり・なし。10 歩で `pause_turn`、送り返すと残りから)
  - `a_caller_that_goes_away_during_a_search_stops_the_request` (検索の途中の切断で、同時実行の席と行の枠が戻り、モデルを呼ばない)
  - `an_anthropic_rows_signed_thoughts_go_on_through_the_searches` (ストリームあり・なし)
  - `blocks_that_do_not_fit_are_refused` (`invalid_web_search_block` 4 通り・`web_search_not_declared`・`unsupported_content`、失敗のブロックは宣言なしで読む)
  - `the_models_say_whether_the_server_tool_runs`・`a_request_under_a_window_searches`・`a_forced_search_is_forced_once`
  - レビューのあとに足した試験:
    - `blocks_out_of_order_are_refused`: P1・P9・P2 と 5 つの順の誤り、ルーターの順は通る。
    - `a_minute_used_up_ends_the_request_at_the_next_step`: レビューの probe3 の形。`rate_per_minute: 3` で、行を呼ぶのは 4 回。結果は 2 つ通り、3 つ目が `too_many_requests`。最後は `pause_turn`。続きの要求は `429 rate_limited` で、行を呼ばない。
    - `the_calls_of_a_step_cut_short_are_left_out`: ストリームあり・なし。
    - `a_wait_is_told_before_the_result_of_a_call_left_over`: 残った検索は枠を待つ間に動き、待ちの知らせ → 結果 → 本文の順。
  - 切断の試験の待ちのループには、10 秒の上限を付けた。
  - `sealed`: 開くのは同じトークン・呼び出し・鍵だけ。全部のバイトを 1 つずつ変えて開かない。鍵は `content_key` そのものではない。
- **標準の SDK** (`anthropic` 0.125.0、scratchpad の venv): 本物の `ai_router serve` (debug ビルド、scratchpad の `router.db`) を、模擬の SearXNG と模擬の OpenAI 互換の行 (Python の標準ライブラリ) に向けて流した。29 件通過 (レビューのあとに、順の誤りの 400 の 2 件と、1 分の回数が 3 のトークンの最後の歩・続きの `RateLimitError` の 2 件を足した): 非ストリームの型 (`ServerToolUseBlock`・`WebSearchToolResultBlock`・`WebSearchResultBlock`)・`usage.server_tool_use.web_search_requests`・`messages.stream()` の `get_final_message()` が非ストリームと同じブロック・`create(stream=True)` の出来事・SDK のオブジェクトをそのまま送り返して続く・書き換えた/別のトークンの `encrypted_content` が `BadRequestError` (`invalid_encrypted_content`)・呼び手のツールとの同時 (`tool_use`、次の要求の最初が結果)・`pause_turn` と送り返し (`web_search_20260209` に `allowed_callers: ["code_execution_20260120"]` を書いても直に呼ぶ)・`max_uses_exceeded`・`allowed_domains`・両方の 400・知らない版の 400・`models.list()` の `capabilities.server_tools`・宣言なしの要求が今までどおり (`usage.server_tool_use` が None)。ルーターのログに語と結果が無い。道具はリポジトリに入れていない。
- 全体 (作業ツリーで。最初の確かめは、別の段の書きかけがあったので `git archive HEAD` に重ねた木で流した):
  - `cargo test --workspace --locked`: 全部通過。router 383 (前 361、+22)・core 304・`llm-wire` 89・contract 13・client 9・image 7 + 7。RN7 の番人 (`router/src/guards.rs`)・`llm-wire` の番人・core の番人も中に入っていて、変えずに通った。
  - `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0。
  - `scripts/check-pack-crates.sh`: 通過 (`ai-router-client` を足しただけ。`ring` は router だけの依存で、tarball に入らない)。
  - `chat/apps/backend-rs` の `cargo check --workspace --locked --all-features --all-targets`: 通過。
- `python3 -P scripts/check-doc-links.py`・`check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests` (21 件): 通過。生成した型は変えていない (試験が書き出しと突き合わせて通る)。
- `cargo audit --no-fetch` (手元の advisory-db、11-06): `ring` 0.17.14 に該当なし。`deny.toml` は無く、`.cargo/audit.toml` は変えていない。前からある 9 件 (rustls 0.23.45 の 4・quinn-proto 0.11.17 の 3・rustls-webpki 0.103.15・webpki-roots 1.0.7) と警告 5 件 (users・anyhow・tokio・yanked の spin) は、この段の範囲外として直していない。

## 残したこと・親が決めること

- **方針 §2** には「W2 で決めたこと・上の文と違うところ」を理由つきで書き足した。
- **受けるが効かないもの** (直していない。事実として):
  - `response_inclusion` は `web_search_20250305` の宣言でも受ける (Anthropic は `20260318` からの欄)。効く相手が無いので、読んで捨てるのは同じ。
  - `allowed_domains` と空の `blocked_domains: []` の組は受ける (空の配列は書かないのと同じ、W1 の決まり)。Anthropic が両方の欄を見て断るかは確かめていない。
  - 束の `/v1/models` の `web_search` は、中の行の能力の最小で決まる。ツールを呼べる行と分からない行の束は真。要求を受けた行がツールを呼べないと分かっていれば、その要求は `web_search_not_supported`。
- **ドメインの `*`**: Anthropic はパスの中の `*` を許す (`example.com/*`)。W1 の決まりのまま断っている。エージェントがそれを送るなら、`Domain::parse` で末尾の `/*` を読むか決める。
- **引用**: 付けない。結果の URL を文に含めるよう、モデルに見せる道具の説明で促すかは、実機 (W5) で見て決める。
- **`caller` の欄**: Anthropic の新しいブロックは `server_tool_use` に `caller: {"type": "direct"}` を付けることがある。SDK では省ける欄なので付けていない。
- **`request_too_large`**: 使っていない。
- **鍵を回す手段**: 置いていない (上の判断)。漏れたときは `router.db` ごと作り直す。
- **dev (`ai-router-dev`) の実機**: W5 で。`[search] searxng_url` は W3 のインストーラが書く。

# `/v1/models` と `/v1/capabilities` に行のサーバーの答えを出した (段 R5、2026-11-07)

読むだけの子のレビュー (試験 5 回で揺れなし。規則が前と同じこと・要求の中でサーバーに聞かないこと・鮮度・束・番人は問題なし) の指摘を直してからコミットした。直したのは、llama-server の `tools` の読み方 (片方だけの組は分からない)・互換 API の画像の関門 (表の値だけを読んでいた)・答えを持つ行の比べ方・モデルの無い行を巡回ごとに尋ねること・`/props` の窓の 0・同じ形の型が 2 つあったこと・文書の不正確。

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §2 (サブエージェントに渡す行) と R5。前の段は [chat-product-split-r-2026-11-07.md](chat-product-split-r-2026-11-07.md) (R4 の「残したこと」の 1 つ目を解く)・[chat-product-split-l1-2026-11-07.md](chat-product-split-l1-2026-11-07.md) (`llm-wire`)。巡回の形は [ai-router-engine-info-2026-11-01.md](ai-router-engine-info-2026-11-01.md) (`engine_info::warm`) に倣った。利用者向けの取り決めは [docs/ai-router.md](../../ai-router.md) の「GET /v1/models」と「GET /v1/capabilities」。

チャットサーバーが互換 API だけを見て動く (C2) ための段。ハーネスは、行の窓・画像・思考を、行のサーバーの答え (`ModelFacts`) と表の値から欄ごとの決まりで決めて呼ぶが、`/v1/models`・`/v1/capabilities` は表の値だけを返していた。管理者が欄を空けた Ollama・llama-server の行では、ハーネスは分かっているのに答えは null だった。ツールを呼べるかは、だれも調べていなかった。

## 何を変えたか

| 置き場 | 変えたこと |
| --- | --- |
| `llm-wire/src/llm.rs` | 欄ごとの決まりを `LlmClient::abilities_of(facts, catalog) -> Abilities` の 1 か所に集めた (下の表)。`image_capability`・`window`・呼び出しが送る思考 (`thinking`) は、これを読む形にした (答えは前と同じ)。`LlmClient::abilities(catalog)` は、`facts_without_pull` で尋ねてから同じ決まりで読む (C2 のチャットサーバーのため)。`ModelFacts` に `tools` を足した。`Abilities` は `window`・`images`・`thinking`・`thinking_levels`・`tools`。`LlmRow::same_facts_as`: サーバーの答えが今の行にも当てはまるか (系統・URL・鍵・モデル・窓が同じか) |
| `llm-wire/src/ollama.rs` | `supports_tools`: `/api/show` の `capabilities` に `tools` があるか。能力の配列が無ければ `None` |
| `llm-wire/src/openai_compat.rs` | `props_tool_calls`: `/props` の `chat_template_caps` (下の「llama-server の `/props`」)。`props_context_length` は 0 を `None` に (下の「窓の 0」) |
| `router/src/row_facts.rs` (新) | 巡回が聞いた LLM の行のサーバーの答えの登録 (`Register`)、巡回の `warm`、要求が読む `Heard` (`Heard::abilities`: `/v1/models`・`capabilities`・互換 API の画像の関門が行の能力を取る 1 か所) |
| `router/src/liveness.rs` | 巡回の終わりに、`engine_info::warm` と並べて `row_facts::warm` を流し、`Liveness::row_facts` に持つ。`Probes` に呼び出しの catalog を足した |
| `router/src/completion.rs`・`server.rs` | `Serving::catalog` を `Arc` にし、巡回と互換 API が同じ catalog (サーバーの答えの 1 分の写し・断られた深さ) を使う。画像の付いた要求を断るかを `Heard::abilities` の `images` で決める (前は表の `images` だけ) |
| `router/src/models.rs`・`capabilities.rs`・`api.rs` | 行と束の能力を `Heard` から取る。`tools` を足した。LLM の行の `capabilities` の能力は、`/v1/models` と同じ関数から |
| `router/client/src/capabilities.rs` | `RowInfo`・`BundleInfo` に `tools` |
| `core/src/llm_bundles.rs` | 束の能力の型 `Capabilities` を消し、`llm-wire` の `Abilities` を受ける `least` にした (同じ形の型が 2 つあった)。`tools` は画像と同じ形 (全部が真なら真・1 つでも偽なら偽・ほかは分からない) |
| `docs/ai-router.md` | `/v1/models` に欄ごとの決まりの表・無い欄は「分からない」(`thinking_levels` は「選べる深さが無い」)・モデルの無い行・巡回で更新・鮮度・尋ねる先・画像の関門・束。`capabilities` の `rows`・`bundles` の欄。Release の crate の表の `llm-wire` の行 |

管理画面 (`apps/ai-router-admin`) は変えていない。表に `tools` の欄は足していない (null のときは、チャットサーバーが試す)。同じ公開 API の行を示す不透明な印 (SR-45) も足していない (方針 §2)。`ai-router-client` の公開の型は、`tools` を足しただけで形を変えていない。

## 欄ごとの決まり (`LlmClient::abilities_of`)

| 欄 | 決まり | 聞けていないとき |
| --- | --- | --- |
| `context_length` (窓) | Ollama: 呼び出しが送る `num_ctx` (行の値、無ければモデルの窓を `OllamaWindow` に収めたもの、モデルが言わなければ上限)。llama-server: `/props` の `n_ctx` (0 は無し)、無ければ行の値。Anthropic: 行の値、無ければモデルの `max_input_tokens`。ほかの OpenAI 互換: 行の値 (後の 3 つは `read_facts` が前から合わせていたもの) | 行の値 |
| `images` | サーバーの答え、無ければ行の値 (`facts.images.or(row.images)`) | 行の値 |
| `thinking` | 行の値、無ければサーバーの答え (`row.thinking.or(facts.thinking.support)`、`thinking::resolve` と同じ順) | 行の値 |
| `thinking_levels` | `thinking::choosable_levels`: 行が出す深さのうち、モデルが考え (`toggle`・`always`)、呼び出しが運べ (llama-server の雛形の切り替え `chat_template_kwargs` は深さを運ばない)、このプロセスでサーバーが断っていないもの。思考の欄そのものを断られた行は空 | 同じ決まり (思考は行の値) |
| `tools` | サーバーの答えだけ。Ollama: 能力 `tools`。llama-server: `chat_template_caps` の 2 つが両方真なら真・両方偽なら偽・ほかは無し。Anthropic・ほかの公開 API: 無し | 無し |

系統ごとに、サーバーが言うもの:

| 系統 | 尋ねる所 | 窓 | 画像 | 思考 | ツール |
| --- | --- | --- | --- | --- | --- |
| Ollama | `POST /api/show` (モデルを読み込まない) | `model_info` の `*.context_length` | 能力 `vision`・`projector_info` ほか | 能力 `thinking` | 能力 `tools` |
| llama-server | `GET /props` | `default_generation_settings.n_ctx` | `modalities.vision` | 雛形が `enable_thinking` を取るか | `chat_template_caps` |
| Anthropic | `GET /v1/models/{model}` | `max_input_tokens` | `capabilities.image_input.supported` | 常に `always` | 無し (取り決めの `capabilities` に欄が無い) |
| ほかの OpenAI 互換 (公開 API) | `GET /props` (404) | 無し | 無し | 無し | 無し |

## 巡回の形と鮮度

- 死活の巡回 (`liveness::run`、15 秒ごと) は、状態を出したあとで、エンジン (`engine_info::warm`) と並べて `row_facts::warm` を流す。表の LLM の行のうち、そのサーバーが今の巡回で上と答えたものだけを、`LlmClient::facts_without_pull` で尋ねる。行ごとに並べて、1 行 5 秒 (`ASK_TIMEOUT`) で切る (Ollama の `/api/show` は 20 秒待つため)。
- **モデルを作らせない。** Ollama は `/api/show` だけで、引き込み (`/api/pull`) も読み込み (`/api/chat`・`/api/generate`) もしない (catalog は `NoPull`)。llama-server は `/props`、Anthropic は models の道だけ。試験 `the_rows_offer_what_their_servers_said_in_both_answers` が、模擬のサーバーに来た要求を全部並べて確かめる。
- 答えは `Register` に、**尋ねたときの行 (`LlmRow`) と組で**持つ (行の id ごと)。要求は、今の行と組の行の **答えに効く欄** (系統・URL・鍵・モデル・窓。`LlmRow::same_facts_as`) が同じときだけ使う。窓が入るのは、OpenAI 互換と Anthropic の答え (`ModelFacts`) が行の窓を畳み込んでいるため。温度や思考を書き換えても答えはそのまま使い、表の新しい値と読む。行を丸ごと比べていた最初の形では、温度が `NaN` の行 (`NaN != NaN`) がいつまでも聞けない扱いになっていた。
- 要求 (`GET /v1/models`・`/v1/models/{id}`・`/v1/capabilities`、互換 API の画像の関門) は、持った答えを `abilities_of` で読むだけで、サーバーに尋ねない。答えは遅いサーバーに待たされず、落ちたサーバーでも答える。
- 鮮度: 登録は巡回ごとに替わる。サーバーの答えは catalog が 1 分持つ (`ModelCatalog` の `FACTS_TTL`・`ShowCache` の `SHOW_TTL`) ので、値は古くて 1 分あまり。行ごとの聞いた時刻は出していない (`capabilities` の `router.checked_at` が巡回の終わり)。
- **聞けなかった行は表の値だけ** (前の巡回の答えは持ち越さない): 巡回の前・サーバーが落ちている・Ollama にモデルが無い・5 秒で答えない。落ちている行は `state` が `down` なので、呼び手は使わない。戻れば、その巡回で聞く。`engine_info` の「答えない行は載せない」と同じ扱い。
- **答えなかった行は 1 分尋ね直さない** (`RETRY_AFTER`)。`ollama::show_without_pull` は失敗を写しに残さない (`ollama.rs` の `show_without_pull` は成功だけを `ShowCache` に置く) ので、最初の形では、モデルが無い行・時間切れの行に、巡回ごと (15〜20 秒ごと) に `/api/show` が飛んでいた。今は、サーバーが上なのに答えなかった行を、尋ねたときの行と時刻と一緒に登録に覚え (`Register::missed`)、次の巡回はそれを読んで 1 分は尋ねない。答える行 (catalog が 1 分持つ) と同じ頻度になる。行の答えに効く欄が変わったら、すぐ尋ねる。失敗を写しに残す形を `llm-wire` の写しの方に入れなかったのは、写しが呼び出しと共有で、運用者がモデルを引き込んだ直後の呼び出しを止めないため。
- 巡回と互換 API は catalog を共有する。巡回が聞いた答えは、呼び出しの `facts` にも効く (同じ 1 分の写し)。断られた深さ (互換 API の呼び出しが覚えたもの) は、`thinking_levels` に出る。
- 負荷: 表は 512 行まで (`endpoints::MAX_ROWS`)。サーバーへの問い合わせは、Ollama はモデルごと・llama-server はサーバーごと・Anthropic はモデルごとに、答えても答えなくても多くて 1 分に 1 回 (上の 2 つ)。並べる数に上限は置いていない (`engine_info` と同じ)。同じサーバーの写しが同時に切れたときの問い合わせはまとめない。Anthropic の行の `GET /v1/models/{model}` は、前はハーネスが使うときだけだったが、今は 1 分に 1 回になる (状態の巡回は前から 15 秒ごとに `GET /v1/models` を呼んでいる)。
- **公開の OpenAI 互換の行にも `/props` が飛ぶ。** 使われていなくても、上と答えた行には 1 分に 1 回、行の鍵を付けて `GET <根>/props` を尋ね、404 が返る (404 も 1 分写す。`ModelCatalog::remembered`)。宛先は行の URL から末尾の `/v1` を除いたもの (`openai_compat::Endpoint::server_root`) で、行の呼び出しと同じ相手 (スキームとホストとポートが同じ) にしか行かない。鍵はその相手に呼び出しのたびに送っているもの。クライアント (`LlmHttp` の `external`) はリダイレクトをたどらない (`core/src/http.rs`、試験 `the_external_client_does_not_follow_a_rows_redirect`) ので、鍵がほかの相手へ出ることはない。

## llama-server の `/props` で分かったこと

`ai-router-dev` の llama-server (`ai-embedding.service`、`/var/lib/ai-router-state/native-stack/prebuilt-binaries/llama.cpp/b10087/`、`build_info` は `b50-a6c8ccc9`) の `/props` を、そのユニットの鍵で読んだ。LLM の行は無く、埋め込みのモデル (bge-m3) の既定の ChatML の雛形だった。

```json
"chat_template_caps": {
  "supports_object_arguments": false, "supports_parallel_tool_calls": false, "supports_preserve_reasoning": false,
  "supports_string_content": true, "supports_system_role": true, "supports_tool_calls": false,
  "supports_tools": false, "supports_typed_content": false
}
```

コンテナに置いてある llama.cpp の源 (native-stack の束の `native/llama.cpp`。版の番号は源から分からないが、実物の `/props` の欄 (`media_marker`・`cors_proxy_enabled` など) が源の組み立てと一致する) で確かめたこと:

- `/props` の `chat_template_caps` は `common_chat_templates_get_caps` (`tools/server/server-context.cpp`)。`tool_use` の雛形があればそちら、無ければ既定の雛形の `jinja::caps` (`common/jinja/caps.cpp`)。`supports_tools` は雛形がツールの一覧を書くか、`supports_tool_calls` は助手の `tool_calls` を書くか (雛形を試しに流して調べる)。
- **両方真なら真、両方偽なら偽、片方だけなら無し。** 最初の形は「`supports_tool_calls` が偽なら偽」だった。汎用の読み方 (`common/chat-auto-parser-generator.cpp`) は `supports_tool_calls` が偽の雛形の返事を本文として読むが、llama.cpp はそれより先に、名の知れた雛形を専用の読み方で読む (`common/chat.cpp`)。LFM2・LFM2.5 の雛形は、ツールを並べて (`<|tool_list_start|>` か `List of tools: [`) 助手の `tool_calls` を書かない (`supports_tools` 真・`supports_tool_calls` 偽) が、`common_chat_params_init_lfm2` が `<|tool_call_start|>[...]<|tool_call_end|>` を呼び出しとして読んで返す (レビューが b10087 の `llama-template-analysis` と llama.cpp の試験 `tests/test-chat.cpp` で確かめた)。この組には、呼べる雛形と呼べない雛形の両方があるので決めない。`supports_tool_calls` だけが真の組も、llama.cpp が「雛形がツールを書かないので代わりの書き方で伝える。結果は悪いかもしれない」と警告して受ける (`common/chat.cpp`) ので決めない。
- 雛形の能力は `--jinja` の有無によらず調べる。`--no-jinja` で起こしたサーバーは、雛形が何であれ `tools` を断る (`tools param requires --jinja flag`、`server-common.cpp`)。`/props` からは `--jinja` の有無が確かには分からない (`chat_template_tool_use` は jinja で `tool_use` の雛形があるときだけ出る)。この版の既定は jinja が有効 (`common.h` の `use_jinja = true`)。思考の切り替えの読み方 (`enable_thinking`) も前から同じ前提。
- `chat_template_caps` の無い古い llama-server は **無し**。

試験の模擬の `/props` は、この実物の形に倣った (`props_say_whether_a_template_calls_tools`)。

### 窓の 0

router モードの llama-server は、`model` を付けない `/props` に `default_generation_settings.n_ctx: 0` を返す。`props_context_length` は 0 をそのまま返していたので、`read_facts` の窓が `Some(0)` になり (`/props` は行の値より先)、呼び出しの使用量 (`ContextUsage::context_length`) が 0 の窓で数えられていた (前からの不具合)。今は 0 を「分からない」とし、行の値か、無ければ無しになる。**挙動が変わるのは、`n_ctx: 0` を返すサーバーの行だけ** (窓が 0 から行の値か無しへ)。試験 `a_zero_window_from_props_is_none`。

## 互換 API の画像の関門

互換 API は、画像の付いた要求を、受ける行 (束なら選んだ行) が画像を読まないとき `400 images_not_supported` で断る。最初の形は表の `row.images == Some(false)` だけを見ていたので、表が偽でサーバーが真の行は、`/v1/models` が `images: true` と言うのに画像が断られた (RAG-System の `router_vision.rs` は `capabilities.rows[].images == Some(true)` で画像の行を選ぶので、そこで外れる)。今は `Heard::abilities(row).images == Some(false)` で決める。サーバーの答えが先・表があと・分からなければ試す (`/v1/models` と同じ値)。要求の中でサーバーには聞かない。表が真でサーバーが偽の行は断る。Ollama の行は、前は表の `images` が無い (Ollama の行は持たない) のでいつも通していたが、巡回のあとは、サーバーが画像を読まないと言うモデルを断る。試験 `an_image_goes_where_the_models_say_images_go` (巡回の前は表の値・巡回の後はサーバーの答え・束は受けた行・何も言わないサーバーは表の値、無ければ試す)。

## 束の合わせ方

`llm_bundles::least` (束の使える行の全部): 画像とツールは、全部が真なら真・1 つでも偽なら偽・ほかは分からない。思考の切り替えは全部が持つときだけ (`toggle`、次に `always`、次に `none`。1 つでも分からなければ分からない)。深さは共通のもの。窓は一番短いもの (1 つでも分からなければ分からない)。`tools` は画像と同じ形にした。

## 出す欄 (例)

`GET /v1/models` の行 (管理者が欄を空けた Ollama の行。サーバーが `["completion", "tools", "vision", "thinking"]` と 16k の窓を言う):

```json
{"id": "auto", "object": "model", "type": "model", "kind": "row", "state": "up", "external": false,
 "context_length": 16384, "images": true, "thinking": "toggle", "tools": true}
```

同じ行は `capabilities` の `rows` に `"context_length": 16384, "images": true, "thinking": "toggle", "tools": true` で出る。サーバーが何も言わない OpenAI 互換の行は、表の `context_length`・`images` だけで、`thinking`・`tools` は出ない (無い欄は分からない。`thinking_levels` が無いのは選べる深さが無い)。束 (`auto` と、ツールを呼べる llama-server の行) は `"context_length": 8192, "images": false, "thinking": "toggle", "tools": true`。

## 判断

- **規則は `LlmClient` に 1 つ、呼び出しもそれを読む。** 前は画像が `image_capability`、窓が `window`、思考と深さが呼び出しの中 (`thinking`) に別々にあった。`abilities_of` を 1 つ置き、3 つはそれを読む形にしたので、`/v1/models` と呼び出しの決まりがずれない。答えは前と同じ (`llm-wire` の既存の試験がそのまま通る)。
- **型は 1 つ。** 束の合わせ方は core の `llm_bundles::least` が `llm-wire` の `Abilities` を受ける (core は `llm-wire` に頼る)。前は core に同じ形の `Capabilities` があり、ルーターが写し替えていた。
- **登録はサーバーの答え (`ModelFacts`) を持ち、要求のたびに今の行と読む。** 読み方は I/O を持たず、行の値・catalog の窓と断られた深さを今のもので読める。答えは尋ねたときの行と組で持ち、答えに効く欄が同じときだけ使う。
- **`thinking_levels` も同じ決まりにした** (レビューで承認)。前の `/v1/models` は表の深さをそのまま出していたが、呼び出しは、モデルが考えると分かっていて呼び出しが運べるものしか送らない (`choosable_levels`)。表で思考を空けた行は、サーバーが考えると言うまで深さが出ない (前は出ていた)。
- **聞けなかった行は持ち越さない** (レビューで承認)。副作用は下の「残したこと」。
- **表の行は管理者が書いたとおりに読む** (`row_facts::as_written`、レビューで承認。暫定)。ルーターの `llm_models(rows, &Default::default())` は、割り当てが無いと、最初のこの機械の行をキャプションの行にし、`LlmModel::wire` がその行の `images` を真にする。アプリの割り当ての名残で、モデルについては何も言わないので、R5 の答えには入れない (R4 までの `/v1/models` も行の `images` を出していた)。
- **巡回と互換 API は catalog を共有する。** 別々にすると、同じサーバーに 2 倍尋ね、互換 API が覚えた「断られた深さ」が答えに出ない。
- **`tools` は表に足さない** (方針どおり、管理画面を変えない)。
- **Ollama の `tools` は、能力の配列があって `tools` が無ければ偽**。Ollama は、ツールを付けたチャットを、能力 `tools` の無いモデルには断る (Ollama の `server/routes.go` の `ChatHandler` が `CapabilityTools` を足して `CheckCapabilities`。能力の名前は `types/model/capability.go`)。配列が無い答えは何も言っていないので無し。

## 試験

- `llm-wire`: `what_a_row_offers_is_read_field_by_field` (欄ごとの決まり・系統ごとの窓・聞けていないとき・深さ (運べる道・断られた深さ・思考の欄を断られた行))・`a_rows_server_says_what_it_offers_without_a_model_loaded` (Ollama・llama-server・Anthropic・何も言わないサーバーを模擬し、`abilities` が決まりどおり。Ollama は `/api/show` だけ、無いモデルは引き込まずに誤り)・`a_zero_window_from_props_is_none`・`a_servers_word_holds_while_what_it_was_asked_of_stays` (温度 `NaN`・思考・画像を替えても当てはまり、モデル・URL・鍵・窓・系統を替えると当てはまらない)・`ollama::tool_calling_is_read_from_show`・`openai_compat::props_say_whether_a_template_calls_tools` (片方だけの 2 つの組は無し)。`props_helpers_read_llama_server_fields` に窓の 0 を足した。既存の `ModelFacts` の比較に `tools` を足した。
- `router/src/row_facts/tests.rs`: `the_rows_offer_what_their_servers_said_in_both_answers` (方針の (a)(b)(c)(e)(f)(g): 表が空でサーバーが言う行・表に値がある行・何も言わない行・Anthropic・落ちている行・モデルが無い行・2 つの束を、`/v1/models` と `capabilities` の両方で同じ値と見る。模擬のサーバーに来た要求は巡回の分だけで、`/v1/models`・`/v1/models/{id}`・`capabilities` を 3 回ずつ叩いても増えない)・`a_row_not_heard_as_it_stands_is_the_tables` ((d): 巡回の前・窓を書き換えた後・落ちた後は表の値だけ、次の巡回で戻る。モデルが無い Ollama には 4 回の巡回で 1 回しか尋ねない)・`a_servers_word_holds_while_what_it_was_asked_of_stays` (温度 `NaN` の行も聞ける。思考を書き換えても答えは残り、窓を書き換えると表の値だけ)・`an_image_goes_where_the_models_say_images_go` (画像の関門)・`the_liveness_round_hears_the_llm_servers` (本物の `liveness::run` が、上と答えた Ollama だけに `/api/version`・`/api/ps`・`/api/show` を尋ね、登録を埋める)。
- `router/src/models.rs`: `a_bundle_calls_tools_if_all_its_rows_do`。`core/src/llm_bundles.rs` の `a_bundle_offers_the_least_of_its_members` に `tools` の 4 例を足した (`least` が `Abilities` を受ける形に)。
- (h) R の拡張 (`X-AI-End-User`・`X-AI-Prefer-Row`・`X-AI-Wait-Events`) は、`completion/tests/extensions.rs` の 15 件がそのまま通る (catalog を `Arc` にしただけで、呼び出しの道は変えていない)。互換 API の既存の画像の試験 `an_image_goes_to_each_family_as_it_takes_one` もそのまま通る。

## 確かめたこと

- `cargo test --workspace --locked` (`apps/backend-rs`): 全部通過。core 304 (304)・`llm-wire` 89 (83 から +6)・router 361 (355 から +6)・contract 14・client 9・image 7+7。`cargo test -p ai-router --lib row_facts` を 5 回: 揺れなし。
- `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0。
- `AI_ROUTER_WRITE_GENERATED=1 cargo test --workspace --locked`: `apps/ai-types` に差分なし (`/v1/models` と `capabilities` の型は TypeScript に書き出していない)。
- `scripts/check-pack-crates.sh`: 通過 (tarball の中で `llm-wire` の 89 件)。
- `chat/apps/backend-rs` の `cargo check --workspace --locked --all-features --all-targets`: 通過 (`LlmClient` の API は足しただけ。ハーネスとチャットサーバーは `ModelFacts`・束の能力の型を組み立てていない)。
- RN7 の番人 (`router/src/guards.rs`)・`llm-wire/src/guards.rs` (環境変数を読まない・HTTP のクライアントを作らない・`ai-contract` だけに頼る)・core の系統の番人 (`llm_wire_callers.rs`: 系統を見分けるのは `llm.rs` だけ) は変えずに通った。
- `python3 -P scripts/check-doc-links.py`・`check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests`: 通過。
- dev (`ai-router-dev`) の実機では流していない (LLM の行が dev に無く、Ollama にもモデルが無い)。

`docs/ai-service-protocols.md` は重い AI サービス (tts・separation・image-gen・music-gen) の取り決めで、LLM の行の答えを書いていないので、変えていない。

## 残したこと

- **持ち越さないことの副作用** (決めたこと、直していない): 束の能力は、メンバーの死活でぶれる。落ちたメンバーは表の値だけになるので、`least` が「分からない」に寄る (たとえば `tools` が真の束が、メンバーが落ちている間は無しになる)。5 秒を超える遅いサーバーは、catalog の写しが切れた巡回でだけ表の値に一時的に戻り、そのあと 1 分は尋ね直さないので、その間は表の値のまま。どちらも「分からない」の向きに倒れ、偽や真をでっち上げることはない。
- **`as_written` は暫定**。本当の直し方は、ルーターの `llm_models(rows, &Default::default())` がキャプションの既定を持たないこと (RAG-System の割り当ての名残)。ルーターのターン API のハーネス (`turns`) は A1 までその既定を持つので、画像についての判断が `/v1/models` と違いうる。
- **ハーネス (`chat/`) は今の読み方のまま**。`image_capability`・`window` を自分の catalog で呼ぶ (答えは `abilities_of` を通るので同じ)。C2 で、チャットサーバーが `/v1/models` か `LlmClient::abilities` を読む形に替える。
- **互換 API の呼び出しの中** (送る思考と深さ・使用量の窓) は、`facts` を catalog から読む (1 分の写し。写しが切れていればサーバーに尋ねる)。決まりは同じ `abilities_of` だが、読む答えは巡回の登録でなく、呼び出しのその時のもの。画像の関門だけが巡回の登録を読む (`/v1/models` と同じ値にするため)。
- **`--no-jinja` の llama-server** は、雛形がツールを取ると `tools: true` に見えるが、`tools` を断る。`/props` から確かには分からない (思考の `enable_thinking` の読み方も同じ前提)。
- **Anthropic の `tools` は無し**。今のモデルはどれもツールを取るが、models の道は言わない。チャットサーバーは無しのとき試す。
- **Ollama の能力 `tools` は実物のモデルで見ていない** (dev の Ollama 0.40.12 にモデルが無い)。Ollama の源 (`types/model/capability.go`・`server/routes.go`) と、`/api/show` の取り決め (`capabilities` の配列) で確かめた。
- **モデルの無い LLM の行**は、`capabilities` の `rows` に能力の欄が出なくなった (前は表の値)。モデルが無ければ呼べず、`/v1/models` にも出ない行。
- **行ごとの聞いた時刻は出していない。** 要るなら `rows[].checked_at` を足す。
- 巡回の問い合わせを並べる数の上限・同じサーバーの写しの切れ目をまとめること (single-flight) は置いていない (上の「負荷」)。

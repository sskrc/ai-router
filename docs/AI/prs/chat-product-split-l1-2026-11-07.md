# LLM の口を `llm-wire` に切り出した (段 L1、2026-11-07)

方針は [chat-product-split-2026-11-07.md](../plan/open/chat-product-split-2026-11-07.md) の §2・§6 と L1。元の調査は [harness-placement-2026-11-07.md](../research/open/harness-placement-2026-11-07.md) の §2 (ハーネスが中の部品を直に使う所) と [ai-router-split-coupling-2026-11-02.md](../research/open/ai-router-split-coupling-2026-11-02.md)。Release の crate の形は [repo-split-2026-11-02.md](repo-split-2026-11-02.md) に倣った。

チャットサーバー (別のリポジトリの ai-chat) が、`ai-router-core` の順番待ちの部品 (`arbiter`・`llm_slots`・`row_choice`・`gpu_group`・`ai_service_client`・`ai_backends`) に頼らずに、LLM の API の口だけを Release の crate として読めるようにする段。

## 何を変えたか

新しいクレート `llm-wire` (`apps/backend-rs/llm-wire/`、lib 名 `llm_wire`)。依存の向きは `ai-contract` ← `llm-wire` ← `ai-router-core` ← `ai-router`・`ai-harness`。`ai-router-core` に再エクスポートは残していない。読み手 (core・router・harness) は `llm_wire::…` を直に読む。

| 置き場 | 中身 |
| --- | --- |
| `llm-wire` に移した | `llm` (行を 1 つ呼ぶ `LlmClient`・サーバー `LlmServer`・`ModelCatalog`・系統 `LlmProvider`)・`openai_compat`・`anthropic_compat`・`tool_draft` (方針の 4 つ)。それに `llm_call` (呼び出しの欄 `CallOptions`・`FinishReason`。`llm` が読む)・`ollama` (Ollama の口。`LlmServer` が包む)・`keyed_locks` (`ollama::Pulls` の 1 モデル 1 回の pull。使い手はこれだけ、`llm-wire` の中だけに見える) |
| `llm-wire` に写した | `http.rs`: 行の鍵を付ける `with_api_key`・`join_url`・上限つきの読み取り (`read_capped` ほか)・状態の問い合わせ・上限の値 (`AI_RESPONSE_MAX_BYTES` ほか)・`INFERENCE_REQUEST_TIMEOUT`。試験用の終わらないサーバー (`endless_server` の `serve`・`within` だけ) |
| `ai-contract` に移した | `call` (`ToolCall`・`ContextUsage`)。前は `ai-host-contract` にあった |
| core に残した | 表の行 `LlmModel` (グループ・枠の数・用途・`confirm_reads`・ラベル)・`AiEndpoint`・行の欄の表 (`ai_backends`)・既定のグループの名前・`Clients`・HTTP の上限つきの読み取りの本体 (AI サービスの口が使う)・順番待ちの部品の全部 |

core の側の新しいもの:

- `LlmModel::wire()`: 呼び出しが読む欄だけの `LlmRow` を作る。用途の割り当ての「キャプションの行は画像を読む」も、ここで `images` に入れる。
- `AiEndpoint::llm_server(&LlmHttp)`: 行の LLM サーバー (前の `LlmServer::for_endpoint`)。
- `Clients::llm()`: 行を呼ぶ 2 つのクライアント (前の `LlmHttp::of`)。
- `config::default_llm_group(provider)`・`config::ollama_window()`・`ai_backends::llm_row_fields(provider)`。
- `core/src/llm_wire_callers.rs` (試験だけ): 系統を見分けるのは `llm-wire/src/llm.rs` だけ、Ollama の道を書くのは `llm-wire/src/ollama.rs` だけ、の 2 つの番人 (前は `llm.rs`・`ollama.rs` の中にあった。ワークスペースを読む番人なので、core に残した)。

ハーネスの側: 1 歩 (`chat_once`) は行の枠と GPU のグループのモデルの使用を表の行 (`LlmModel`) で取り、そのあと `LlmClient` で呼ぶ。2 つが別々に渡ると、A の行の枠を取ったまま B の行を呼べてしまうので、組でしか作れない型 `RowClient` (行とそのクライアント。欄は外から触れない。作るのは `RowClient::new(state, row)` だけ) にし、`chat_once` はそれを受ける。`TurnModels` も欄を閉じ、`RowClient` を 1 つ持つ (`call()`)。`client_for` は `llm_calls.rs` の中だけのものにした (行の枠を自分で取る画像の説明と、枠を取らない問い合わせだけが使う)。

`llm-wire` の公開の型のうち鍵を持つもの (`LlmRow`・`openai_compat::Endpoint`・`ollama::Ollama`) は、`Debug` を手で書いて鍵を `[redacted]` にした (`LlmClient` の `Debug` もこれで鍵を出さない)。ほかのアプリが取る crate で、行はログに出るため。core の `LlmModel` の `Debug` は前のまま。

### 依存の調べ (`rg` で 4 つのモジュールが core の何を読んでいたか)

| 読んでいたもの | 読み手 | どうしたか |
| --- | --- | --- |
| `config::{AiEndpoint, LlmModel}` | `llm` (`LlmClient::new`・`LlmServer::for_endpoint`)・`openai_compat` (`Endpoint::from_ai_endpoint`) | `LlmRow` を `llm-wire` に置き、`LlmClient` はそれを受ける。`LlmServer::new` を公開し、core が `AiEndpoint::llm_server` で呼ぶ。`from_ai_endpoint` は呼び手が無かったので消した |
| `config::{DEFAULT_AI_ENDPOINT_GROUP, DEFAULT_OPENAI_ENDPOINT_GROUP}` | `LlmProvider::default_group` | GPU のグループの名前は core に戻した (`config::default_llm_group`)。`llm-wire` は系統の事実「既定で公開 API か」(`hosted_by_default`) だけを言う |
| `ai_backends::RowField` | `LlmProvider::row_fields` | 管理画面の欄の表は core のもの。`llm-wire` は系統の事実 (`takes_sampling`・`server_says_images`・`thinking_wires`) を言い、core の `llm_row_fields` が欄を並べる (並びは前と同じ。試験 `the_llm_families_take_their_fields_in_order`) |
| `env` (`AI_OLLAMA_NUM_CTX_MIN`・`MAX`・`OLLAMA_HOST`) | `LlmClient::ollama_num_ctx`・`LlmProvider::local_url` | 窓の範囲は `OllamaWindow` にして `ModelCatalog::with_ollama_window` で呼び手が渡す。core の `config::ollama_window()` が環境変数を読み、AI-Router の 3 つの catalog (互換 API・ハーネスの 2 つ) が同じものを使う。`local_url` は試験だけが使っていたので、`config.rs` の試験の中に移した |
| `http` (読み取り・上限・`RowServer`・`Clients`) | 4 つと `ollama` | 上限つきの読み取りは写した (下の「判断」)。`RowServer` は `Ollama` の中に畳んだ。`Clients` は読まない (`LlmHttp` を呼び手が作る) |
| `llm_call`・`ollama`・`keyed_locks` | `llm` | `llm-wire` に移した |
| `thinking`・`byte_lines`・`image_message` | 4 つ | もとは `ai-contract` のもの (core の再エクスポートを通っていた)。`ai_contract::…` を直に読む |
| `ai_host_contract::call::{ToolCall, ContextUsage}` | `llm`・`openai_compat` | `ai-contract` の `call` に移した (下の「判断」) |
| `source_scan` | `llm`・`ollama` の番人 | 番人を core に残した (`llm_wire_callers.rs`) |
| `arbiter`・`llm_slots`・`row_choice`・`gpu_group`・`settings`・`language`・`util` | (読んでいなかった) | — |

順番待ちの部品を `llm-wire` が読む所は、もとから無かった。結び付きは、表の行の型 (`LlmModel` が持つグループ・枠の数・用途) と、系統ごとの既定のグループ・管理画面の欄の表を、系統の enum が答えていたことだった。

## 判断

- **行は `LlmRow` で受ける。** `LlmModel` をそのまま移すと、グループ (GPU)・`max_parallel` (枠)・用途の割り当て・`confirm_reads` (チャットの確認の方針) が口に入る。呼び出しが読む欄 (id・系統・URL・鍵・モデル・温度・窓・画像・思考) だけを `LlmRow` にした。`LlmModel` を `LlmRow` を含む形にすると、core・router・ハーネスの行の欄を読む所が全部 `row.wire.id` の形になるので、`LlmModel` は今の形のまま、`wire()` で写す形にした。`wire()` は構造体の字面で全部の欄を書くので、`LlmRow` に欄が増えれば、そこで組めなくなる。この捕まえ方は一方向で、`LlmModel` に「呼び出しが読むべき欄」を足して `wire()` に写し忘れても、組めなくはならない。
- **キャプションの行の画像は `wire()` で決める。** 前は `LlmClient::image_capability` が「サーバー → 行の `images` → キャプションの割り当て」の順に見ていた。割り当ては AI-Router の用途なので、`wire()` が `images` を「行の `images`、無ければキャプションの行なら読む」にし、`image_capability` は「サーバー → 行」だけを見る。答えは前と同じ (試験 `a_call_reads_the_rows_own_and_a_caption_row_sees_images` と、`llm-wire` の `whether_a_model_takes_images_is_the_server_then_the_row`)。
- **系統の見分けは `llm-wire` の `llm.rs` だけ。** core がグループや欄を系統ごとに `match` すると、番人 (`families_are_told_apart_in_the_wire_only`) が言う「4 つ目の系統を足すとき 2 か所を直す」になる。core は系統に事実を尋ね、名前や欄の並びは core で決める。
- **`ToolCall`・`ContextUsage` は `ai-contract` へ。** `ai-host-contract` はチャットと一緒に ai-chat のリポジトリへ移る (§6 の「配布」)。`llm-wire` がそれに頼ると、ai-router の Release の crate が ai-chat の crate に頼る逆の向きになる。2 つは serde_json だけの型で、`ai-contract` には思考の型 (`thinking`)・画像の部品 (`image_message`) のような LLM の言葉がもうある。`ai-host-contract` は `ai-contract` に頼るようにした (チャットが AI-Router から読んでよい 3 つの 1 つ)。`ai-host-contract` からの再エクスポートは置いていない。`llm-wire` 自身に置かなかったのは、RAG-System が `ai-host-contract` を取る (RAG-System の `apps/backend-rs/Cargo.toml` の path 依存) ので、`ai-host-contract` が `llm-wire` に頼ると、RAG-System に reqwest と LLM の口を連れていくためである。I/O を持たず serde_json だけの `ai-contract` が合う。
- **上限つきの読み取りは写した。** `ai-router-client` と同じ形: Release の crate は core に頼らないので、要る分だけを `llm-wire/src/http.rs` に持ち、同じ試験 (`a_capped_read_keeps_to_its_limit_and_says_so`) を core・クライアント・`llm-wire` の 3 か所に置いた (3 か所の注釈を合わせた)。読み取りを `llm-wire` の公開の部品にして core の AI サービスの口からも読ませる形もあるが、LLM の口が SearXNG や AI サービスの読み取りの持ち主になるので取らなかった。core から使い手の無くなった `INFERENCE_REQUEST_TIMEOUT`・`AI_STREAM_MAX_BYTES`・`AI_STREAM_LINE_MAX_BYTES` は消し、`llm-wire` の 1 か所にした (ハーネスは `llm_wire::http::INFERENCE_REQUEST_TIMEOUT` を読む)。
- **`ollama` も `llm-wire` へ。** `LlmServer` が Ollama の口を包み、`ensure_model`・`ShowCache`・`PullModel` は `LlmClient` の中で使う。AI-Router の VRAM の測り (`router/src/vram.rs`) も `llm_wire::ollama::Ollama` を読む。
- **`llm-wire` は環境変数を読まず、HTTP のクライアントを作らない** (番人 `the_wire_makes_no_http_client_and_reads_no_environment`)。系統の鍵の環境変数の名前 (`LlmProvider::api_key_env`) は言うが、読むのは core の `AiEndpoint::api_key_to_send`。
- **`ai-router-core` の `ai-host-contract` への依存が無くなった。** core で `ai_host_contract` を読んでいたのは、移した 2 つだけだった。
- **crate の形は `ai-contract`・`ai-router-client` と同じ** (`version.workspace`・`rust-version.workspace`・`[lints] workspace`・`[lib]`)。2 つとも `description`・`license`・`publish` を持たないので、`llm-wire` にも書いていない。`pack-crates.sh` が版と lints を書き出す。

## 番人

- `llm-wire/src/guards.rs`: `the_wire_builds_on_the_contract_alone` (`ai-router-core`・`ai-router`・`ai-harness`・`ai-host-contract`・`ai-router-client`・`fs` に頼らず、path の依存は `../contract` だけ)・`the_wire_makes_no_http_client_and_reads_no_environment` (`reqwest::get(` も見る)。`router/client/src/guards.rs` の形に倣ったが、マニフェストは TOML として読む (開発用の依存に `toml` を足した)。行で読む形では、`[target.'cfg(..)'.dependencies]`・`[dependencies.x]` の表の形・`path="…"` (空白なし)・名前を替えた依存 (`package = ".."`) を見落とす。
- `core/src/source_scan.rs`: 読む木に `llm-wire/src` を足した。core のワークスペースの番人 (環境変数は `env` だけ・クライアントは `http.rs` だけ・応答は上限つきで読む・設定の環境変数は `settings` だけ・AI サービスと順番待ちの道) が `llm-wire` も見る。`http.rs` の `BOUNDED_READ_FILES` を `llm-wire/src/{llm,ollama,openai_compat,anthropic_compat}.rs` にした (`anthropic_compat` は前は無かった)。この表は無いパス (アプリの `src/` のもの) を黙って飛ばすので、`src/` で始まらない行はファイルがあることを assert するようにした (移したのにパスを直さないと、番人が黙って抜けていた)。
- 上限つきの読み取りの写し: core の `the_copies_of_the_capped_read_keep_one_test` が、core・`ai-router-client` の `body.rs`・`llm-wire` の `http.rs` の `a_capped_read_keeps_to_its_limit_and_says_so` の本体を、行ごと (前後の空白と空行を除いて) 突き合わせる。前は `llm-wire` の写しだけ 1 行違った (`read_json_capped`) ので、`llm-wire` にも `read_json_as_capped` を置き (core と同じ形)、3 つの本体を同じにした。RAG-System の写しは別のリポジトリなので、手で保つ。[repo-split-2026-11-02.md](repo-split-2026-11-02.md) の「ずれの恐れがある写し」の最初の行に `llm-wire/src/http.rs` を足した。
- `core/src/llm_wire_callers.rs`: 系統と Ollama の道の 2 つの番人。見るはずのファイルが読む木に無ければ落ちる (前は無かった)。
- RN7 の番人 (`router/src/guards.rs` の `ai_router_says_nothing_of_the_app_that_calls_it`): `apps/backend-rs` を読むので、`llm-wire` はもとから範囲に入る。`LEFT_OUT` は変えていない (`llm-wire` は外さない)。`llm-wire/src` が読まれたことを確かめる assert を足した。移したモジュールの注釈のうち、RAG-System の部品を名指していたもの (`common::ollama`・`AppContext::llm_models`・「バックエンド」「索引のワーカー」「RAG index」) は、`llm-wire` の中の名前か一般の言い方に直した。

## Release の crate

`scripts/pack-crates.sh` の tarball (`ai-router-crates-vX.Y.Z.tar.gz`) に `llm-wire/` を足した。`scripts/check-pack-crates.sh` は、外の workspace の下の消費者の crate が `llm-wire` にも頼って組めることと、展開した tarball の workspace で `cargo test --locked -p llm-wire` が通ることを確かめる。Release は出していない (関門)。

## 試験の件数

| crate | 前 (T-R の後) | 後 |
| --- | --- | --- |
| `ai-router-core` | 374 | 304 |
| `llm-wire` | — | 83 |
| `ai-router` | 341 | 341 |
| `ai-harness` | 186 | 186 |
| 計 | 901 | 914 |

core から移した試験は 79 件 (`llm` 26・`openai_compat` 15・`anthropic_compat` 16・`tool_draft` 6・`llm_call` 4・`ollama` 11・`keyed_locks` 1)。76 件を `llm-wire` に、3 件を core に残した (系統と Ollama の道の番人 2 件は `llm_wire_callers.rs`、`openai_compat` のリダイレクトの試験は呼び手のクライアントの試験なので `http.rs` の `the_external_client_does_not_follow_a_rows_redirect`)。足したのは `llm-wire` 7 件 (`a_capped_read_keeps_to_its_limit_and_says_so`・`a_rows_key_goes_with_its_request_only`・番人 2 件・`an_ollama_is_asked_for_the_catalogs_window`・`a_family_says_what_its_rows_are`・`a_rows_key_is_not_in_its_debug`) と core 6 件 (`a_row_keeps_only_the_depths_its_family_sends`・`a_call_reads_the_rows_own_and_a_caption_row_sees_images`・`only_an_llm_row_has_an_llm_server`・`the_ollama_window_is_the_environments`・`the_llm_families_take_their_fields_in_order`・`the_copies_of_the_capped_read_keep_one_test`)。

`llm-wire` の試験の行は、表の行の解釈 (`parse_ai_endpoints`・`llm_models`) を通さず、`LlmRow` を直に作る。前の試験のうち、行の解釈を見ていた assert (提供の深さの並べ替えと、系統の取らない深さを落とすこと) は、core の `a_row_keeps_only_the_depths_its_family_sends` に移した。`llm-wire` の側では「系統の取らない深さは、選ばれても行の既定でも送らない」を呼び出しで確かめる。

## 確かめたこと

- `cargo test --workspace --locked`: 全部通過 (上の表。ほかに `ai-contract` 14・`ai-host-contract` 4・`ai-router-client` 9・`ai_router_image` 7+7)。`cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0。
- `AI_ROUTER_WRITE_GENERATED=1 cargo test --workspace --locked`: `apps/ai-types` に差分なし (ts-rs の型は 1 つも動いていない)。
- `scripts/check-pack-crates.sh`: 通過 (`llm-wire` の 83 件が tarball の workspace の中で通る)。
- `python3 -P scripts/check-doc-links.py`・`check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests` (21 件)・`scripts/check-shell.sh` (shellcheck-py): 通過。

文書: `docs/ai-router.md` に「Release の crate」の節、`README.md` の「中身」の表と Release の tarball の中身・`.github/workflows/ci.yml` の注釈の crate の一覧に `llm-wire` を足した。`docs/AI_Chat.md`・`docs/ai-features.md` の古いパス (`common::llm` ほか) を直した。

## 残したこと

- **ファイルを書く道具の名前は `llm-wire` の中にある。** `tool_draft::is_drafted` が、ハーネスのファイルの道具 (`write_file`・`edit_file_replace`・`edit_file_lines`) を名指し、Anthropic の `eager_input_streaming` もこれで決める。チャットの道具の名前を LLM の口が知っている形で、ほかのアプリの道具には効かない。C2 で、下書きを出す道具を呼び手が渡す形にする。
- **互換 API の `completion.rs` は系統を名指す** (`row.provider != LlmProvider::Anthropic` ほか)。系統の番人は core のワークスペースの木 (`src`・`core/src`・`contract/src`・`llm-wire/src`) しか読まず、router とハーネスは前から範囲の外。範囲を広げるのは L1 の外。
- **RAG-System の読み方が変わる。** RAG-System は `ai_host_contract::{ToolCall, ContextUsage}` を読んでいる (`src/ai_chat`)。Release の crate を新しくするとき (S2) に `ai_contract::call::…` に替える。今は v0.2.0 の写しを読むので、何も壊れていない。
- **`llm-wire` に `ai-contract` の型の再エクスポートが残っている。** `llm::ContextUsage`・`llm::ToolCall` (`llm.rs`)・`openai_compat::{data_url, guess_image_mime, image_part}`・`openai_compat::ToolCall` は、core にあったときからの持ち越し。ハーネスと router はこれを通して読む。C2 で、ハーネスと router が `ai_contract::call::…` を直に読む形に揃える余地がある。
- 試験の材料のアプリの道具の名前 (`search_rag`・`photo_search`) と人の名は、中立な名前に替えた。`tool_draft` の `write_file` ほか (上) と、`list_files`・`read_file` の材料は残した。

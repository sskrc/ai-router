# LLM の行の窓・画像・思考・道具をバックエンドから自動で取り、登録と編集の画面に出した (2026-11-22)

方針: [model-facts-from-backend-2026-11-22.md](../plan/done/model-facts-from-backend-2026-11-22.md) (F1〜F9)。事実: [model-facts-unloaded-llama-2026-11-22.md](../research/done/model-facts-unloaded-llama-2026-11-22.md)。元: sskrc/ai-router#5。

ブランチ `feat/model-facts-standard-fields` (最後のコミット 13445c1) は、利用者の指示 (「Issue を優先し feat は無視、問題なければ破棄」) で使わずに消した。そこから使ったのは、実測の fixture 3 つ (起動引数のパスを `/opt/llama/` に置き換えた。ブランチの記録は「パスは伏せた」と書いていたが、実際は残っていた) と調査の事実だけ。

## 変えたもの

### `llm-wire`

- 新しい `model_list`: 一覧の 1 項目 (`data[]`) から窓 (`meta.n_ctx` → `max_model_len` → `max_input_tokens`)・起動引数の窓 (`status.args`。`--kv-unified`・`n_ctx_train` の頭打ち・後の引数が勝つ・短い名前)・画像 (`architecture.input_modalities` → `capabilities.image_input.supported`) を読む。`ListedModel` に `facts` を足し、OpenAI 互換と Anthropic (Strata) の一覧の読み手がこれを埋める。
- `LlmClient::read_facts`
  - OpenAI 互換: `GET {base}/models` を 1 分覚え (サーバーごと)、窓は 一覧 → `/props` → 起動引数、画像は 一覧 → `/props`。一覧と `/props` は並べて聞く (`tokio::join!`。巡回の行ごとの 5 秒に収める)。行の窓を混ぜない。
  - Strata: 一覧 (`GET /v1/models?limit=1000`、1 分覚える) の値を先に、無ければ `GET /v1/models/{id}` の値。2 つは並べて聞く。Anthropic の公開 API は今までどおり `GET /v1/models/{id}` だけ。
- `/props?model=` は全部 `autoload=false`。`openai_compat::RouterLoad` を消した。`ModelCatalog::props` は、呼び出し (`call`) のときは「断られた」を覚えない (`remembered_answer`)。
- 行が先: `abilities_of` の窓 (`stated_window`) と画像、呼び出しが使用量に使う窓。`LlmRow::same_facts_as` から窓を外した (サーバーの言葉に行の窓が入らなくなったため。窓を変えてもサーバーに聞き直さない)。

### `router`

- `POST /admin/models/discover`: 各モデルに、一覧が言う `context_length`・`images` (言わなければ欄ごと無し)。一覧のほかには聞かない。
- `GET /admin/endpoints` (と `PUT` の答え): `status[].server` に、LLM の行のサーバーが言ったこと (`row_facts::Heard::from_server`: 行の窓・画像・思考を空にして読んだ値。Ollama の窓は呼び出しが送る `num_ctx`)。巡回が聞いていない行は `null`。

### 管理画面

- モデルの追加 (手順 2): 各モデルに「コンテキスト 32,768」「画像入力」の札 (`ModelChecklist`)。
- モデルのペイン (`LlmFields`): 空の欄にサーバーの値を出し、「サーバーから取得」の札。コンテキスト長はサーバーの値を欄の値として出し (編集すると行の値になる。入力中は打った文字を保つので、空にしてから打ち直せる)、画像入力と Thinking の「自動」は「サーバーの値 (対応)」のように出す。書いた欄は「手入力」の札・サーバーの値・「サーバーの値に戻す」(欄を消す)。ツール呼び出しはサーバーの値を読むだけで出す。
- 型: `ServerSaid`・`RowStatus.server`・`DiscoveredModel`。文言: `rowEditor.source.*`・`rowEditor.fields.tools`・`admin.servers.list.window`・`images`。`rowEditor.images.hint` を「指定するとサーバーの値より優先します。」に。
- `e2e/layout.mjs`: 立て替えの答えにサーバーの値と、窓と画像つきの一覧。手順 2 (`models-add-list`) と、手入力の窓の行 (`models-model-written`) を撮る。コンテキスト長の欄を空にして 8192 と打つ操作をブラウザで行い、空のまま打てて「手入力」になることを確かめる (`models-model-typed`)。

### 文書

`docs/backends/openai.md` (行の事実の表・道の表・行の欄の表・任意の一覧の欄)・`docs/backends/strata.md` (「行の事実」の節を足した)・`docs/api/reference.md` (3.4)・`docs/api/admin-api.md` (`status[].server`・discover の答え)・`docs/ai-router.md` (行の能力の決まり)。

## 振る舞いの変わるところ

- 保存済みの表で `context_length`・`images` を書いていた `openai` 行は、今までは llama-server の `/props` が勝っていたが、これからは表の値が効く。`images` を書いていた行は、サーバーの答えより表の値が効く。
- router mode の llama-server に、呼び出しの直前に `/props?model=` を `autoload=false` 無しで聞くことは無くなった。読み込まれていないモデルへの最初の呼び出しは、思考の切り替えが分からず思考の指定を送らない (行の `thinking` を書けば送る)。モデルはその呼び出しで読み込まれ、次の呼び出しから `/props` が読める。

## 検証

- `cargo test --workspace` (1047 件)・`cargo clippy --workspace --all-targets` (新しい警告なし。残る 2 つは前からのもの)。足した試験: `model_list` の 3 つ (実測の fixture 9 件・各サーバーの欄・起動引数)、`a_routers_models_are_heard_one_by_one_and_none_is_loaded` (一覧 → `/props` → 起動引数・全部 `autoload=false`・呼び出しは「断られた」を覚えない)、Strata の一覧、`a_discovery_says_the_window_and_images_the_list_says`、`the_admin_table_shows_what_each_server_said`。行が先になった既存の試験を直した。
- `pnpm lint`・`typecheck`・`test` (184 件)・`build`。`node e2e/layout.mjs`: 全画面で横のはみ出しとエラー無し、コンテキスト長の欄の操作 (デスクトップ幅と 390px)。手順 2・サーバーの値の欄・手入力の欄の絵を目で見た。
- ai-chat (`~/Desktop/ai-chat`) は、変えた公開の型と関数 (`RouterLoad`・`llama_router_model_props`・`ListedModel`) を使っていない (grep で確かめた)。
- `scripts/check-doc-links.py`: 壊れたリンク 0。

## していないこと・確かめていないこと

- 実サーバーでの確認は、このあと dev に入れて行った: [dev-deploy-model-facts-2026-11-22.md](dev-deploy-model-facts-2026-11-22.md) (Gemma・Bonsai・SyncStrata は Issue の値と同じ。Strata の 1 行は行の `model` の名前が一覧の id と違い、空)。
- 道具 (`tools`) の欄を表に足すこと (F8)。
- 読み込まれていないモデルの思考の切り替えを、読み込まずに知ること (llama-server に言う形が無い)。

# LLM の行の窓・画像・思考・道具をバックエンドから自動で取り、登録と編集の画面に出す (2026-11-22)

元: sskrc/ai-router#5 (「LLM の行: モデルの窓・画像入力をバックエンドの /v1/models から自動で取得し、登録時に初期値として埋める(後から編集可)」)。事実: [model-facts-unloaded-llama-2026-11-22.md](../../research/done/model-facts-unloaded-llama-2026-11-22.md)。修正内容: [model-facts-from-backend-2026-11-22.md](../../prs/model-facts-from-backend-2026-11-22.md)。

利用者 (2026-11-22): 「Issue を優先し、feat (`feat/model-facts-standard-fields`) は無視。問題なければ破棄」。ブランチは Issue と食い違っていた (登録時の初期値が無い・Strata が対象外・読む順・`autoload` の付かない呼び出しが残る・vLLM・文書)。

## 判断

| # | 判断 |
| --- | --- |
| F1 | **取る欄は Issue のとおり。独自の欄は作らない。** `GET {base}/models` の `data[]` の `meta.n_ctx` (窓)・`architecture.input_modalities` に `"image"` (画像)。vLLM の `max_model_len`、Anthropic の一覧の `max_input_tokens`・`capabilities.image_input` も同じ読み手 (`llm-wire` の `model_list`) で読む。`context_length` (llama.cpp では `n_ctx_train`) は窓にしない |
| F2 | **OpenAI 互換の窓の順は Issue のとおり** (一覧と `/props` は並べて聞き、行ごとの 5 秒に収める): 一覧の `meta.n_ctx` (と `max_model_len`) → `/props` の `n_ctx` (0 は無視) → 一覧の `status.args` (`--ctx-size ÷ --parallel`)。起動引数の計算には、llama.cpp が実際にする 2 つ (`--kv-unified` なら割らない・`n_ctx_train` で頭打ち) を入れる (実測 8 件が読み込み後の `/props` と一致。調査の表)。画像は一覧 → `/props` の `modalities.vision` |
| F3 | **Strata も一覧を読み、一覧を先にする** (Issue が Strata の窓を `meta.n_ctx` と言うため): 一覧の `meta.n_ctx`・`input_modalities`、無ければ `GET /v1/models/{id}` (今まで) の `max_input_tokens`・`image_input`。2 つは並べて聞く。Strata の実物では確かめていない (ソースも実サーバーも手元に無い)。Issue の文面に合わせ、試験の作り物もその形 |
| F4 | **`/props?model=` は全部 `autoload=false`** (呼び出しの時も)。`RouterLoad` を消す。呼び出しは「断られた」を覚えない (巡回の「断られた」は 1 分覚える)。呼び出しが読み込んだモデルは次の呼び出しで読める。読み込まれていないモデルへの最初の呼び出しは、思考の切り替えが分からない (行の `thinking` を書けば決まる) |
| F5 | **管理者が書いた値が常に先** (窓・画像・思考)。`ModelFacts` はサーバーの言葉だけにし (行の窓を混ぜない)、行を先にするのは `abilities_of` と呼び出しの窓 (`stated_window`) の 1 か所。今まで llama-server の `/props` が行より先だった窓と、サーバーが先だった画像は、行が先に変わる。保存済みの表で窓・画像を書いていた行は、その値が効くようになる |
| F6 | **登録時の「初期値」は表に書き込まない。** 空の欄は「サーバーの値」で、画面はその値を欄に出して「サーバーから取得」と印を付ける。書いた欄は「手入力」で、横にサーバーの値と「サーバーの値に戻す」を出す。書き込むと、サーバーの設定が変わっても表の古い値が勝ち続け、どれが取った値かも分からなくなるため。Issue の「初期値として入る・編集できる・編集が先・出所が分かる」をこれで満たす |
| F7 | **登録 (`POST /admin/models/discover`) は一覧が言う窓と画像だけを足す。** モデルごとに `/api/show`・`/props?model=` は聞かない (30 秒の中で数百のモデルに聞けない)。保存のあと、巡回が読んだもの (思考・道具も) を `GET /admin/endpoints` の `status[].server` で返す。要求の中でサーバーに聞かない決まり (`row_facts`) はそのまま |
| F8 | **道具 (`tools`) は表に欄を足さない。** 画面に読むだけで出す。行の欄は `ai-router-core` (RAG-System の写し) の `AiEndpoint` にあり、足すと両方に響く。必要になったら別に決める |
| F9 | ブランチの `/v1/models` への OpenRouter・Anthropic の形の欄は持ち込まない (Issue に無い)。実測の fixture 3 つと調査の事実だけ使う (fixture の起動引数のパスは置き換えた) |

## 段と進捗

1 件直して検証が通るごとに ✅ を付ける (先書きしない)。

| 段 | 中身 | 状態 |
| --- | --- | --- |
| 1 | `llm-wire`: `model_list` (一覧の 1 項目の読み手)・`ListedModel.facts`・fixture と試験 | ✅ |
| 2 | `llm-wire`: 読む順 (F2・F3)・`autoload=false` だけ (F4)・行が先 (F5)。既存の試験を新しい決まりに直す | ✅ |
| 3 | `router`: `discover` の答えに窓と画像・`/admin/endpoints` の `status[].server`。試験 | ✅ |
| 4 | 管理画面: 型・モデルの選択に窓と画像・モデルの欄にサーバーの値と出所・戻す・道具。試験・`e2e/layout.mjs` | ✅ |
| 5 | 文書: `openai.md`・`strata.md` の「行の事実」・`reference.md`・`admin-api.md`・`ai-router.md` | ✅ |
| 6 | `cargo test --workspace`・clippy・`pnpm lint`・`typecheck`・`test`・`build`・目視 | ✅ |
| 7 | 見直し: Strata は一覧を先に (F3)・一覧と `/props` を並べて聞く・コンテキスト長の欄を空にすると戻ってしまうのを直す (入力中は打った文字を保つ。`e2e/layout.mjs` でブラウザで確かめる) | ✅ |

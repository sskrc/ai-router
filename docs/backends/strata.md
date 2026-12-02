# strata: Strata (Anthropic の Messages API を話し、モデルを下ろせるサーバー)

種類 `strata` (family `llm`、用途: 文章)。Strata は、別の機械で動くモデルのサーバーです。**チャットの話し方は `anthropic` の行と同じ** (Anthropic の Messages API、`POST /v1/messages`) で、それに加えて、モデルを手放す Strata 独自の道 `POST /v1/unload` を持ちます。AI-Router は、この道を管理画面の「アンロード」と、GPU のグループを渡すときの下ろす操作で使います。行の URL の例は `http://127.0.0.1:8080` (Strata の既定のポート)。GPU のグループの既定は `cloud` (この機械の GPU を使わない行の既定) ですが、実際の Strata の機械が受け持つグループを管理者が指します。

共通の前提は [README.md](README.md) にあります。チャットの要求・応答・思考・誤りの形は **[anthropic.md](anthropic.md) と同じ**なので、ここには書きません。この文書は、`anthropic` と違う所だけを書きます。

## `anthropic` と同じ所

- 道: `POST {root}/v1/messages` (非ストリーム・ストリーム)・`GET {root}/v1/models`・`GET {root}/v1/models/{model}`。`{root}` は行の URL から末尾の `/` と `/v1` を除いたもの。
- 認証: `x-api-key: <行のキー>` と `anthropic-version: 2023-06-01`。Strata は API キーを設定していれば、`x-api-key` か `Authorization: Bearer` のどちらでも受けます。
- 送る欄 (思考の欄を除く)・`temperature` と `top_p` を送らないこと・途中の `system` の扱い・応答の読み方。思考だけは、次の節のとおり Strata の形に合わせます。
- 管理画面の「モデルの取得」(`GET {root}/v1/models`)。
- キーの環境変数の代わりは**ありません** (`anthropic` の行の `ANTHROPIC_API_KEY` のようなものは無い)。キーは行に書きます。

## `anthropic` と違う所: 思考

Strata の思考の深さは `none`・`low`・`medium`・`high` の 4 段で、何も指定しなければモデル既定の `high` です (Strata の `docs/DETAILS.md`)。`/v1/messages` では次の 3 つの言い方を読みます。行の深さは `low`・`medium`・`high` の 3 つだけで (`none` は「切る」)、`xhigh`・`max` はありません。

| 指示 | 送る欄 |
| --- | --- |
| 頼む (深さあり。`thinking_wire` が `disabled`、既定) | `"output_config": {"effort": "low" \| "medium" \| "high"}` だけ。`thinking` は送りません (Anthropic の `adaptive` は Strata の文面に無い) |
| 頼む (深さなし) | 何も送りません (Strata の既定の `high`) |
| 頼む (`thinking_wire` が `budget_tokens`) | `"thinking": {"type": "enabled", "budget_tokens": N}`。Strata は N が 2K 未満なら low、8K 未満なら medium、それ以上なら high と読むので、AI-Router は深さの帯の中の値 (low 1024・medium 4096・high 8192。`max_tokens` の内) を送ります |
| 切る | `"thinking": {"type": "disabled"}` |

- この種類は思考を「切れる」(`toggle`) と見なします (Anthropic の行は「いつも考える」)。
- 深さは、トークン数の上限ではなく、モデルが学習した指示です。上限を付けたいときは、Strata の `reasoning_budget_tokens` (要求か設定ファイル。AI-Router は送りません)。
- 既定の深さを Strata 側で変えるには、`strata-<model>.json` の `"args"` の外に `"reasoning_effort": "low"` を書きます (深さを指さない要求の既定になる。要求の指定が常に優先)。
- Claude Code など、`output_config.effort` を毎回 `high` で送る呼び手は、深さを指しているので Strata の既定を上書きします。AI-Router の行の `thinking_levels` で、その行が受ける深さを絞れます。

## `anthropic` と違う所: 下ろす

| 道 | 使い方 | いつ |
| --- | --- | --- |
| `GET {root}/health` | `loaded` (モデルが載っているか) を読む。認証は要りません | 下ろす前と後 |
| `POST {root}/v1/unload` | モデルを手放す。本文は `{}`、`Content-Type: application/json` が必須 (CSRF 除けで、無いと断られる) | 下ろすとき |

- 下ろす道は、サーバーの `{root}/unload` でも同じに通ります。AI-Router は `/v1/unload` を使います。
- `Authorization: Bearer <行のキー>` を付けます (Strata は `x-api-key` も受けます)。
- **順序 (管理画面のアンロード)**: (1) `GET /health` の `loaded` が `false` なら何も送りません (もう下りている)。(2) `POST /v1/unload` を 1 回送ります。(3) `GET /health` を 0.5 秒おきに最大 10 回読み、`loaded` が `false` (または `loaded` の欄が無い) になれば下りたものとします。それでも `true` なら「まだ読み込まれたまま」です。
- **順序 (同じグループの別のモデルのために下ろすとき)**: `GET /health` の `loaded` を見ずに、`POST /v1/unload?wait=60` を送ります。Strata は、エンジンを起動している間も `loaded: false` と答えながら VRAM を取るためです (V100 で約 30 秒。`in_flight` も 0)。Strata は走っている要求が終わるのを最大 60 秒待ち、下ろしてから答えます。下ろさずに答えたら (`409`)、または 75 秒のうちに答えなければ、AI-Router は次のモデルを読み込ませません。待っている呼び出しが 2 秒置いて送り直します (model-switch-unload-refused-2026-12-02.md)。
- Strata は、エンジンのプロセスを終えて VRAM と RAM を**すぐ**手放します (RTX 5060 Ti で約 0.3 秒)。**次の要求で自動で読み込み直す**ので、AI-Router は読み込む道 (`POST /v1/load`) を使いません。
- **処理中**: Strata が実行中の要求を持つとき (エンジンの起動中も)、`POST /v1/unload` は `409` を返します。管理画面のアンロードには `?wait=` を付けず、そのまま「処理中のため断られた」と出します (他の呼び手の処理を待って画面を止めません)。
- 管理画面のアンロードは、AI-Router が見て「今使っている処理がある」モデルも断ります (`gpu_group` の台帳)。
- `403` は、ブラウザの別のページ (Origin ヘッダ付き) からの要求です。AI-Router は Origin を付けません。`401` はキーの誤りです。
- Strata 側の設定 `--idle-unload N` (無通信 N 秒で自動で下ろす)・`--min-free-vram-mib`・`--before-load` は、AI-Router からは触りません。

## 状態

- **死活**: `anthropic` と同じ `GET {root}/v1/models` (2xx なら `up`)。
- **載っているか (GPU のグループの調停)**: AI-Router は 10 秒ごとに `GET {root}/health` の `loaded` と `model` を読み、調停の表に反映します。載っていれば表に入れ (再起動のあとや、AI-Router を通さずに読み込んだ場合も)、同じグループの別のモデルを呼ぶと、この Strata が `POST /v1/unload?wait=60` で下ろされます。`loaded: false` では表から外しません。Strata はエンジンの起動中 (VRAM を取っている間) も `loaded: false` と答えるためで、表から外すのは下ろす要求の答えだけです (model-switch-unload-refused-2026-12-02.md)。Strata は 1 つのモデルを、自分の名前 (`model`) で言います: 行の `model` と同じ名前の行が載っているもの、同じ名前の行が無く、その URL の行が 1 つだけなら、その行が載っているものです。名前がどの行とも違い、行が複数あるときは、どの行も「下りた」とは見ません。大きさは言わないので、グループは 1 つずつ載せます。
- **一覧の `loaded`**: AI-Router の行の一覧 (`models/discover`) は、Strata の `/v1/models` の `data[].id` を読みます。`loaded` は言いません (載っているかは、上の `GET /health` の巡回が読みます)。

## 行の事実

Strata は `GET {root}/v1/models` の `data[]` の各モデルに、llama.cpp と同じ欄で窓と画像を書きます (sskrc/ai-router#5)。AI-Router はモデルを読み込まずにこれを読みます。**管理者が行に書いた値 (`context_length`・`images`・`thinking`) が常に先**で、空の欄だけ次の値を使います。

| 欄 | 読む順 (先に見つかったもの) |
| --- | --- |
| 窓 (`context_length`) | 行の値 → 一覧の `meta.n_ctx` → `GET {root}/v1/models/{model}` の `max_input_tokens` |
| 画像 (`images`) | 行の値 → 一覧の `architecture.input_modalities` に `"image"` → `GET {root}/v1/models/{model}` の `capabilities.image_input.supported` |
| 思考 (`thinking`) | 行の値 → いつも `toggle` (Strata のモデルは `none` で切れる) |
| 道具 (`tools`) | 分からない (Strata は言わない) |

- 一覧は 1 分覚え、Strata のモデル全部に使います。管理画面の「モデルの取得」も同じ一覧を読み、選ぶときに窓と画像を並べて出します。
- Issue の文面 (`meta.n_ctx`・`input_modalities`) に合わせたもので、実際の Strata・SyncStrata の答えでは確かめていません。

## 管理画面で足す

1. 「サーバーを足す」で種類 `strata` を選びます (モデルの取得・チェックの選び方は `anthropic` と同じ)。
2. URL は Strata の根 (`http://<機械>:8080`。末尾の `/v1` は付いても付かなくてもよい)。キーを設定している Strata なら、行のキーに入れます。
3. 行の「アンロード」を押すと、`POST /v1/unload` が送られます。結果 (下りた・処理中・キーの誤りなど) は画面に出ます。

## 確かめ方 (curl)

```sh
curl -s http://HOST:8080/health
curl -s -X POST http://HOST:8080/v1/unload -H "Authorization: Bearer <キー>" -H "Content-Type: application/json" -d '{}'
curl -s http://HOST:8080/health   # loaded が false になる
```

出典: Strata の `LOCAL-SERVE.md` と `docs/DETAILS.md` (2026-11-16 に利用者が渡した文面。実サーバーで動作を確かめたものではありません)。

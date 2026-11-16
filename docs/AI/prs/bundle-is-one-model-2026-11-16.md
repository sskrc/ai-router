# 束は呼び手には 1 つのモデル (2026-11-16)

利用者の要望: 「モデルのまとめ (束) は、完全に同一のものとして扱い、外部に露出させない。1 個のモデルに見えるように」。方針は [bundle-is-one-model-2026-11-16.md](../plan/done/bundle-is-one-model-2026-11-16.md)。

外部 = トークンを持つ呼び手が見る `/v1/*`。管理の API (`/admin/*`) と管理画面は、束を編集するところなので、今までどおり束の中の行を見せる。

## 変えたこと

| 面 | 前 | 後 |
| --- | --- | --- |
| `GET /v1/models` | 項目に `kind: "row"`・`"bundle"`。束の中の行も (方針が `*` なら) 並ぶ | `kind` は無い。束の項目は行の項目と同じ形。束の中の行は並ばない |
| `model` に束の中の行の id | 呼べた | `404 model_not_found` (知らない名前と同じ)。`GET /v1/models/{id}`・窓の `work.model`・`work.row` も同じ |
| `GET /v1/capabilities` | 束は別の配列 `bundles[]` (`rows`・`up` つき) | `bundles` は無い。束は `rows[]` の 1 行 (`id` は束の名前、`kind: "llm"`)。`services[]` の `llm` は束を 1 つと数える。束の中の行は `rows[]` に出ない |
| 応答の `X-AI-Row` (チャット) | 答えた行の id | 付けない (埋め込み・AI サービスの応答には、その行の id を付けたまま) |
| 要求の `X-AI-Prefer-Row` | 束の中の行を指名できた。使えない値は `400 invalid_prefer_row` | 廃止 (読み飛ばす)。`invalid_prefer_row` も無い。クライアントの `Extensions::prefer_row`・`PREFER_ROW` も削除 |
| 窓 `POST /v1/windows` の `row` | 振り分けた中の行 | 呼び手が書いた名前 (束の名前) |

- `router/src/models.rs`: `held_by_a_bundle` (束が持つ行の id の集合)。`row_target`・`listing` が除く。`ModelEntry.kind` を削除。
- `router/src/capabilities.rs`: 束を `RowInfo` にして `rows[]` へ。状態は中の使える行のうち 1 つでも上なら `up`、なければ分からないものがあれば `unknown`、全部下なら `down`。`latency_ms` は上の行のうち最短。能力は中の使える行の最小 (`models::bundle_abilities`)。`service`・`model` は中の最初の使える行のもの。`max_parallel` は中の使える行の合計。`ai_router_client::capabilities::BundleInfo` を削除。
- `router/src/completion.rs`: `served_by` は `X-AI-Class` と `X-AI-Ignored` だけ。`preferred_row` を削除。会話を行に留めるのはルーターの記憶 (`Serving::remember`・`previous_row`) だけ。
- `router/src/window_api.rs`: `window_json` は呼び手が言った名前を `row` に書く。`resolve_row` も束の中の行を断る。
- 管理画面: 「モデルのまとめ」の説明に 1 文 (日本語・英語)。

## 検証

`cargo test --workspace` が全部通る (router 480・client 11・ほか)。`pnpm exec vitest run src/locales` が通る (管理画面の文言の日英そろい)。

試験は、どの行が答えたかを `X-AI-Row` で見ていたものを、各行の偽サーバーに届いた要求の数で見る形に直した。

- `models::tests`: 一覧は「束に入っていない行・束」の順。束の項目と行の項目は欄の名前が同じ。`kind`・`members`・`rows` は無い。
- `capabilities::tests::the_answer_is_cut_to_the_policy`: `bundles` が無い。束は `rows[]` の 1 行で、行と同じ欄をもち、`services[]` が 1 つと数える。
- `completion::tests::extensions::a_bundle_does_not_tell_its_row_nor_take_one_asked_for`・`a_row_a_bundle_holds_is_not_a_name`・`each_end_users_row_is_remembered_apart`・`a_request_refused_before_the_call_is_not_remembered`: 応答に行が出ない・`X-AI-Prefer-Row` は効かない・束の中の行の名前は `404`・利用者ごとの行の記憶。
- `completion::tests::a_batch_request_is_taken_under_a_window_and_no_other_way`: 窓の `row` は束の名前。
- `row_facts::tests`: 束の中の行 (`auto-in` など) は両方の答えに出ない。

## 呼び手 (ai-chat) への影響 (見ていない)

`sskrc/ai-chat` が `X-AI-Row` を会話に記録して `X-AI-Prefer-Row` で返す作りなら、この変更で止まる (見出しは読み飛ばされ、`X-AI-Row` は来ない)。会話はルーターが覚える行に続くので、動きは変わらないが、**記録が空になる**。ai-chat 側の直しは、そちらの `docs/AI/` に書く。また、`model` に束の中の行の id を書いていた割り当ては `404` になる。

## 残ること

- ルーターの記憶 (再起動で消える・1024 件まで) が消えたあと、同じ会話の続きは「最初の要求」と同じに扱う。Anthropic の行が思考を持つ会話では、別の行が前の行の署名を受けて断ることがある。見出しで行を指名できた間は、呼び手がこれを避けられた。この版では避ける手段がない。
- 実機 (dev) の確認はしていない。

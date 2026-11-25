# モデルを実際に試して、Thinking・画像入力・コンテキスト長を DB に保存する (2026-11-25)

方針: [model-checks-2026-11-25.md](../plan/done/model-checks-2026-11-25.md)。調査: [model-checks-2026-11-25.md](../research/done/model-checks-2026-11-25.md)。置き換えた前の段: [model-thinking-fetch-2026-11-25.md](model-thinking-fetch-2026-11-25.md)。

利用者 (2026-11-25):「今のままだと対応しているのかもわからないし、本当に送り方のやり方がそれであっているのかもわからない。また画像の入力も同じようにしてほしい」「普通に AI-Router の DB に保存して、AI-Router の API では保存したものを出せばいい」「コンテキスト長もその方式に」。

## 変えたこと

| 何 | どこ |
| --- | --- |
| スキーマ: 表 `model_checks` (種類・URL・モデル名ごと。鍵は持たない) | `router/src/schema.sql` |
| 保存・読み出し・行への当てはめ (`Checks::fill`: 行が空にした Thinking・送り方・画像・窓を、試した結果で埋める。Ollama の窓は埋めない)。起動時に読み、試すたびに読み直してメモリに持つ (`Liveness::checks`) | `router/src/model_checks.rs` (新)、`liveness.rs`、`server.rs` |
| 試す処理: Thinking は送り方ごとにオン・オフで呼び、返りの最初の部分 (考え・本文の `<think>`・答え・断り) を見て止める。画像は赤い PNG の色を聞く。窓は 1 トークン呼んで読み込んでから、サーバーの値を読む。外の呼び出しと同じ順番待ち (`user_job`) を通り、試すために読み込んだモデルは下ろす | `router/src/model_checks/trial.rs` (新)、`benchmark/measure.rs` (`in_table`・`let_go` を共用に) |
| `POST /admin/models/check` `{row_id, part}`。`GET /admin/endpoints` の `status[].checked`。前の段の `POST /admin/models/facts` は消した | `router/src/admin.rs` |
| 読み方: `/v1/models`・`/v1/capabilities` (`Heard::abilities`)・呼び出し (`completion.rs`)・ベンチマークが、行 → 試した結果 → サーバーの申告の順に読む | `row_facts.rs`、`completion.rs`、`benchmark/measure.rs` |
| 画面: Thinking・画像入力・コンテキスト長の欄に「実際に試す」(保存した行だけ)。結果と日時、Thinking は送り方ごとのオン・オフの表と、考えが本文に混じるときの注意。空欄の値は「試した結果 (…)」と出す。前の段の「サーバーに問い合わせる」は消した | `apps/ai-router-admin/src/screens/endpoints/editor/LlmFields.tsx`・`serverModel.ts` (`canCheckRow`・`checkErrorKey`)・`rowEditor.ts`、`screens/models/panes/ModelPane.tsx`・`ModelsScreen.tsx`、`api/`、`locales/` |
| 文書 | `docs/api/admin-api.md` (§6.1.1)、`docs/ai-router.md` (API の一覧・`router.db` の形) |

## 決めたこと

- **申告でなく、呼んで確かめる。** `/props` のテンプレートに `enable_thinking` の文字があっても、効くとは限らない。送り方 (`thinking_wire`) は種類の候補を全部、オンとオフで試し、オンで考えてオフで考えない最初のものを使う。
- **考えが本文に `<think>` で混じるのも見分ける。** AI-Router は本文から考えを分けないので、混じっていれば画面で注意を出す (llama-server の `--reasoning-format`)。
- **保存した行だけを試す。** 試すとモデルを読み込むので、行のスロットと GPU グループの順番待ちを通す。保存前の行・URL やモデル名を変えたままの行は「保存してから試せます」。
- **保存はモデルごと (種類・URL・モデル名)。** 行の id は付け替えられ、同じモデルの行は同じ結果を使う。鍵は持たない。試した部分だけ上書きする。
- **読む順は「行 → 試した結果 → サーバーの申告」。** 管理者が書いた値が一番強いのは今のまま。試した結果は呼び出しにも効くので、llama.cpp のルーターモードで読み込まれていないモデルにも、最初の呼び出しから Thinking のオン・オフを送れる (model-facts-from-backend-2026-11-22.md で残っていた穴)。
- **窓は、読み込んだあとのサーバーの値。** 窓は短い呼び出しでは確かめられないので、読み込んだ状態で聞く (ルーターモードでも、読み込まれていれば `/props?model=` が答える)。Ollama の窓は AI-Router が決めて送る `num_ctx` なので、保存して見せるだけで呼び出しには使わない。

## スキーマ

前の `router.db` は開くときに止まる。残すなら `docs/ai-router.md` の 1 文 (`CREATE TABLE model_checks …`) を流す。1 つ前の形 (HEAD の `schema.sql`) で作った DB にこの 1 文を流したものが、新しいバイナリで開くこと、流さないものは `table model_checks is missing` で止まることを確かめた。dev・本番への配備はしていない。

## 確かめたこと

- `cargo test --workspace`・`cargo clippy --workspace --all-targets -D warnings`。足した試験:
  - `the_tries_say_how_the_model_thinks` (送り方の結果から toggle・always・none を決める、断られた送り方は数えない、本文の `<think>`)。
  - `what_was_found_is_kept_and_fills_what_the_row_leaves_empty` (部分ごとの上書き、URL の末尾の `/`、行の値が勝つ、別のモデルには効かない、Ollama の窓は埋めない)。
  - `a_model_is_tried_and_what_was_found_is_kept_and_read` (模擬の llama-server を実際に 8 回呼んで toggle・`reasoning_effort`、赤を読む、窓 16384、`status[].checked`、`/v1/models` がサーバーの申告 (画像なし) より試した結果を出す)。
  - `a_refused_image_is_no_image_and_only_a_saved_llm_row_is_tried` (画像を断るサーバー、保存していない行・モデルでない行)。
  - `a_call_tells_the_model_the_way_found` (`reasoning_effort` を聞かず `enable_thinking` を聞くサーバーで、試したあとの外からの呼び出し (`reasoning_effort: "none"`) が `chat_template_kwargs: {enable_thinking: false}` で送られる。`/props` にスイッチが無くても)。
- 管理画面: `lint`・`typecheck`・`vitest` (ボタンの有効/無効、結果・表・注意・試行中・失敗の表示、`canCheckRow`)・`build`。
- 実際に押した (使い捨ての台本、コミットしていない): 本物の `ai_router` (debug) と、考えを本文に `<think>` で返し `enable_thinking` だけを聞く模擬の llama-server で、ブラウザから 3 つのボタンを押した。画像「読めました (答え: Red)」、窓 32,768、Thinking「切り替え可 (送り方 chat_template_kwargs)」と本文に混じる注意、空欄の選択肢は「試した結果 (…)」。ルーターを起動し直しても `status[].checked` と `/v1/models` が保存した値を出した。
- 実物の llama.cpp ルーター・Strata・Anthropic では、まだ試していない。

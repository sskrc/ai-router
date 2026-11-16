# Strata と router mode の「載っているモデル」を調停の表に反映する (2026-11-16)

[strata-backend-unload-2026-11-16.md](strata-backend-unload-2026-11-16.md) の後。利用者の報告: 同じ GPU グループで別のモデルに要求を送っても、Strata のアンロードが起きなかった。

## 原因

調停の表 (`GpuGroups`) が追い出せるのは、表に載っているモデルだけ。表に入る経路は、(1) ルーターが使わせたモデル (メモリ上。再起動で消える)、(2) 定期巡回 (`vram.rs`) でサーバーが「載っている」と申告したモデル、の 2 つで、(2) が読むのは Ollama の `/api/ps` と AI サービスの状態だけだった。`strata` と `openai` (router mode) の行は読み飛ばしていた。dev では、再配備 (14:04:55 の再起動) で表が空になり、Strata (`/health` は `loaded: true`) は表に無いまま、同じグループ (V100) の `gemma4-e4b` が呼ばれ、追い出す相手がいなかった (`GET /admin/arbiter` の V100 には `gemma4-e4b` だけ。`gemma4-e4b` の呼び出しは `HTTP 500: failed to load` で失敗。Strata が VRAM を持ったままだったためと思われるが、失敗の理由はログに無く、断定はしていない)。

## 変えたこと

- `llm-wire/src/llm.rs`: `LlmServer::resident` と `Resident` (`NoSay`・`Unreachable`・`Models { loaded, single }`)。Strata は `GET /health` の `loaded` と `model`、`router_mode` の `openai` 行は `GET /models` の各 `status` (`loaded`・`loading` が載っている)。`status` の無い一覧・空の一覧・ほかのサーバーは `NoSay`。`llm-wire/src/strata.rs` に `health`。
- `router/src/vram.rs`: `follow_resident`。サーバーは 1 巡に 1 回だけ聞き、結果を行ごとの「載っている・載っていない・分からない」にして、既存の `observe_loaded` と `forget_unloaded` の道に流す (答えない・言わないサーバーは何も変えない)。Strata は 1 つのモデルを自分の名前で言うので、行の `model` と同じ名前の行が載っているもの。同じ名前の行が無く、その URL の行が 1 つだけならその行。別の行の名前なら、この行は載っていない。どの行の名前でもなく行が複数なら、どれも「下りた」とは見ない。大きさは言わないので、グループは 1 つずつ載せる (大きさが分かるまでの既存の決まり)。
- 文書: `docs/backends/strata.md`・`docs/backends/openai.md`・`vram.rs` の説明。

## 検証

`cargo test --workspace`: 1012 件全部通った。単独で走らせた (二重に走らせると `job_api` の試験が競合で落ちる)。

- `vram::tests::strata_and_a_router_say_what_they_hold_and_the_table_follows`: Strata が載っていれば表に入る・載っていなければ出る・2 行が同じ Strata を指すとき名前で分ける・名前がどれとも違うと何も忘れない・router mode は `loaded`/`loading` が載り `unloaded` が出る・単体のサーバー、`router_mode` でない行、答えないサーバーは何も変えず、答えない Strata は表の既存のモデルを忘れない。
- `vram::tests::another_model_of_the_group_unloads_the_strata_the_round_found`: 再起動で表が空の Strata を巡回が表に入れ、同じグループの別のモデルを呼ぶと、`POST /v1/unload` が 1 回届き、Strata の `/health` が `loaded: false` になり、表が入れ替わる (利用者の事象の通し)。

## 見られなかったこと

- dev の実機で、Strata を実際に下ろす操作 (実際にモデルを下ろしてしまうため)。配備後は、`GET /admin/arbiter` の V100 に Strata のモデルが載ることまでを見る。

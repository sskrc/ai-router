# `strata` 行を llama-swap の後ろでもアンロードできるようにする (2026-11-28)

発端: sskrc/ai-router#21。Strata を llama-swap (v275) の後ろで動かすと (`:8080` でモデル名により Qwen3.8-Flash-Next と Inkling-2-Mini を切り替える)、`strata` 行のアンロードが「サーバーのモデル一覧を読めませんでした」で止まる。llama-swap の `/health` は `text/plain` の `OK` で、`/v1/unload` は `404`。

## 決めたこと

- 行の種類や切り替え (`router_mode` のような欄) は**足さない**。`strata` 行のままで、`/health` が JSON でなければ llama-swap と見なして `GET /running` を読む。
  - 理由: 行の表・管理画面・`router.db` の形を変えずに済み、配備 (再起動) だけで今の行 (dev の `Inkling-2Mini`・`Qwen3.8FlashNext-IQ3`) が直る。Strata 本体の `/health` は必ず JSON (`loaded` を持つ) なので、取り違えは起きない。
  - Issue が挙げた「別の行の種類にする」は、llama-swap の後ろが Strata 以外 (llama-server など) になったときに考える。今の `strata` 行は Anthropic の Messages API で話すので、後ろが Strata である限りこのままでよい。
- llama-swap の `GET /unload` (全部のモデルを下ろす) は使わない。`POST /api/models/unload/<行の model>` で、その行のモデルだけを下ろす。

## 変えたこと

- `llm-wire/src/strata.rs`
  - `holds()`: `/health` が 2xx の JSON なら `Holds::Strata(Health)`、そうでなければ `GET /running` を読んで `Holds::Swap(<動いているモデル>)`。どちらでもなければ `Err`。`/running` の `state` が `stopped`・`shutdown` のものは持っていないと見なす (`starting`・`ready`・`stopping` は持っている)。`health()` は `holds()` の Strata の場合だけを返す。
  - `unload()` は行の `model` を取るようにした。llama-swap なら、`/running` にそのモデルが無ければ何も送らず `Gone`。あれば `POST /api/models/unload/<model>` (行の鍵を Bearer で。名前は URL の文字でないものを `%XX` にし、`/` は残す。llama-swap の口は `{model...}`) を送り、`/running` から消えるまで読み直す。2xx 以外は `Refused(status)` (鍵違いの `401`、知らないモデルの `404`)。
  - 読み直しの回数と間隔は `Checks` にまとめた。Strata は今までどおり 10 回・0.5 秒 (`Checks::STRATA`)、llama-swap はプロセスを止めるので llama-server のルーターと同じ 30 回・1 秒 (`Checks::SWAP`)。
- `llm-wire/src/llm.rs`: `LlmServer::resident` は llama-swap なら `Resident::Models { loaded: <動いているモデル>, single: false }` を返す。llama-swap は行と同じ名前 (設定の名前) でモデルを言うので、同じ URL の行それぞれが自分の名前で照らせる (`vram.rs` の `follow_resident`)。`release` は行の `model` を `strata::unload` へ渡す。GPU グループの順番待ちが別のモデルのために下ろすときも、この道を通る。
- 文書: `docs/api/admin-api.md` の 6.2 と `docs/ai-router.md` の「順番待ち (GPU)」に llama-swap の道を書いた。

## 限り

- 行の `model` が llama-swap の**別名** (`aliases`) だと、`/running` は本名で言うので「動いていない」と見なし、何も送らずに `released: true` を返す。行の `model` には llama-swap の設定のモデル名 (本名) を書く。
- `/running` は llama-swap の `apiKeys` の下にある。行の鍵が違うと、読めずに「サーバーのモデル一覧を読めませんでした」になる。

## 検証

- `cargo test --workspace` (全部通る)、`cargo clippy -p llm-wire -p ai-router --all-targets` (警告なし)。
- 足した試験: `llm.rs` の `a_strata_row_behind_llama_swap_unloads_its_model_alone` (`OK` の `/health`・`stopped` を除く・その行のモデルだけ・Bearer・`/v1` 付きの URL・動いていないモデルには送らない・`/v1/unload` と `GET /unload` を送らない・`StillLoaded`・`401`・`/running` も無いサーバー・名前の `%XX`)、`vram.rs` の `strata_rows_behind_llama_swap_say_what_it_runs` (同じ llama-swap の 2 行)、`admin.rs` の `a_strata_row_behind_llama_swap_is_unloaded_by_its_model` (管理の API から、もう 1 行のモデルは残る)。
- llama-swap の実物 (`http://100.119.12.1:8080`、v275): `/health` は `200 text/plain` の `OK`、`/running` は `{"running":[{"model":"inkling-2-mini-sq-10","state":"ready","cmd":…,"proxy":…,"ttl":0,"name":…,"description":""}]}` を返した。

## dev (`ai-router-dev`) への配備 (2026-11-28)

- コンテナの中で、`setup/container/60-builds.sh` の dev の手順と同じに (ビルド用の利用者 `ai-dev-build`) `ai_router`・`ai_router_image` をビルドし直し、`ai-router` を再起動した。`router.db` の形は変えていない。管理画面はビルドし直していない (変えていない)。`/healthz` は `{"status":"ok","version":"0.7.1"}`。
- 一時の管理トークン `check-swap-20261128` で確かめ、すぐ取り消した: Inkling (`inkling-2-mini-sq-10`) を読み込んだ状態で `POST /admin/endpoints/unload {"row_id":"Inkling-2Mini"}` → `{"released":true}` (0.6 秒)。llama-swap の `/running` は `{"running":[]}` になった。もう一度送ると、何も送らずに `{"released":true}`。

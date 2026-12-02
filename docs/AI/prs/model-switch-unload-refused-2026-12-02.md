# 前のモデルが下りるまで、次のモデルを読み込ませない (2026-12-02)

調査は [model-switch-unload-refused-2026-12-02.md](../research/done/model-switch-unload-refused-2026-12-02.md)、方針と進みは [model-switch-unload-refused-2026-12-02.md](../plan/done/model-switch-unload-refused-2026-12-02.md)。Issue: sskrc/ai-router#25。
版は上げていない。Release は切っていない。`ai-router-dev` の `ai_router` は作り直して入れ替えた。

## 何が壊れていたか

V100 のグループで、Strata の qwen (`batch`) から bonsai (`interactive`) に切り替えると、bonsai が
`500 failed to load` (`cudaMalloc failed: out of memory`) で落ち、チャットに `502 upstream_error` が返っていた (11-29 から 25 回)。

- 裁定役は、前のモデルを下ろす要求の成否を見ずに、そのモデルを表から消し、次のモデルに許可を出していた。
- Strata は処理中に `409` で断り、AI-Router は 1 回で諦めていた (型 A)。
- Strata はエンジンの起動中 (約 30 秒) も `/health` に `loaded: false` と答える。AI-Router はそれを見て、何も送らずに「下りた」としていた (型 B)。

## 変えたもの

- **`llm-wire/src/strata.rs`**: `unload_for_room` を足した。裁定役の道では、`/health` を見ずに `POST /v1/unload?wait=60` を送る
  (Strata の #1997、走っている要求が終わってから下ろす)。待ち + 15 秒のうちに答えなければ `StillLoaded`。
  管理画面の `unload` は今まで通り (`loaded: false` なら何も送らない・`?wait=` なし)。
- **`llm-wire/src/llm.rs`**: `LlmServer::release_model` が「場所が空いたか」(`bool`) を返すようにした。
  - `false` になるのは、`Refused` の `408`・`409`・`429`・`5xx` と、`StillLoaded` のとき。
  - `NoWay`・`NotARouter`・ほかの `4xx`・`Unlisted` は、警告を出して今までどおり先へ進む。待っても変わらないもので、グループ全体を止めないため。
  - Strata の待ちは `STRATA_ROOM_WAIT` (60 秒)。
- **`core/src/gpu_group.rs`**: `evict_model` と `EndpointEvictor` が、上の結果を返す。AI サービスの下ろし (`unload_service`) は今まで通り (失敗はログだけ)。
- **`core/src/arbiter/models.rs`**:
  - `Evictor::evict` が `bool` を返すようにした。
  - 下ろせなかったモデルは表に残し、`held` に入れる。VRAM の巡回は、`held` のモデルを `loaded: false` と読んでも消さない。下ろせたら `held` から外す。
  - 待ち手は `EVICT_AGAIN` (2 秒) 置いて頼み直す。期限 (`model_wait`) が来たら `None` を返し、呼び手は `503 model_busy` (`Retry-After: 5`) を返す。
- **`llm-wire/src/llm.rs` の `resident`**: Strata の `/health` の `loaded: false` を `Resident::NoSay` にした。VRAM の巡回は、Strata の行を表から外さない。外すのは、下ろす要求の答えだけ。冷えた起動の途中で呼び手が取り消したあとも、表に残る (dev で再現した `502` の道)。
- **文書**: `docs/backends/strata.md` (順序と処理中)・`docs/ai-features.md` (下ろせなかったときの扱い、`strata` 行)・`strata.rs` の頭。

## 決めたこと

- 「読み込みに失敗したモデルの行を表から外す」は行わない。前のモデルが下りるまで次に許可を出さないので、表に残った行は害が無い。
  上流のエラーから「載っていない」と決めると、載ってから `400` を返したモデル (窓あふれ・画像を読めない) を消し、その上に次を読み込ませる。

## 確かめたこと

- `cargo test -j4 --workspace --no-fail-fast`: すべて通った (router 549・core 438・llm-wire 115 ほか)。`cargo clippy --workspace --all-targets`: 警告なし。
- 直した試験: `vram::tests::strata_and_a_router_say_what_they_hold_and_the_table_follows` (Strata の `loaded: false` で行は残る)。
- 足した試験:
  - `arbiter::models::tests::a_model_its_server_still_holds_keeps_the_room_until_it_lets_go`: 2 回断られるあいだ表に残り、巡回の `forget_unloaded` でも消えず、3 回目で許可が出る。
  - `arbiter::models::tests::a_model_that_is_never_let_go_ends_the_wait_at_its_deadline`: 期限の 10 秒で終わる。
  - `llm::tests::a_strata_row_unloads_through_its_own_command`: 起動中の Strata に、管理画面は何も送らず、裁定役は `?wait=60` で送ることを確かめた。待たない Strata なら場所なし、待つ Strata なら場所あり。答えない Strata は場所あり。載ったままなら `StillLoaded`。
- V100 で Strata に直接 (調査の文書の表): 起動中の `/health` は `loaded: false`・`in_flight: 0`。待たない unload は `409`、`?wait=` で 31 秒待って `unloaded`。
- `ai-router-dev` で AI-Router を通して (`rag-system` のトークン。窓を開けて qwen へ `batch`、bonsai へ `interactive`):
  - 冷えた Strata の起動中に割り込み: bonsai は 30.1 秒で `200`。Strata は起動を終え、止めた要求が `cancel` で終わってから `model unloaded`。止めた `batch` は走り直して `200`。
  - Strata の生成中に割り込み: bonsai は 6.8 秒で `200`。Strata は 927 トークンで `cancel` し、そのあと `model unloaded`。
  - どちらも bonsai のルーターに `exited with status 1` は無く、AI-Router に外せなかったという警告も無い。
  - 冷えた Strata に `interactive` の qwen を送って 5 秒で取り消し、12 秒 (巡回 1 回分) 置いて bonsai: 直す前は `502 upstream_error`、巡回の直しのあとは 22 秒待って `200`。
- 確かめていない: 「`?wait=` のあとも `409`」→ 表に残す → 期限で `503 model_busy` の道は、単体の試験だけ。実機の Strata は、どの場面でも 1 回目の要求で下ろした。

## 呼び手 (RAG-System) への影響

- API の形は変わらない。
- 切り替えで前のモデルを待つ間、`interactive` の呼び出しが Strata の起動の分 (最大約 30 秒) 遅れて答えることがある。待ちが `model_wait` を超えると、今までの `502 upstream_error` の代わりに `503 model_busy` (`Retry-After: 5`) が返る。

残りの調べ: [model-switch-unload-refused-remaining-2026-12-02.md](../research/open/model-switch-unload-refused-remaining-2026-12-02.md)。

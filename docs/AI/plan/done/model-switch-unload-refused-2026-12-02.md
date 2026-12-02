# 切り替えで前のモデルが下りていないのに次を読み込ませない

2026-12-02。調査は [model-switch-unload-refused-2026-12-02.md](../../research/done/model-switch-unload-refused-2026-12-02.md)。 Issue: sskrc/ai-router#25。
利用者は「おすすめの方法で解決して」と言った (2026-12-02)。決めたことは下の「決めたこと」。

## 元から直すところ

壊れているのは「下ろせなかったのに、下ろせたことにして次のモデルに許可を出す」裁定役の判断と、
起動中の Strata を「空」と読む外し方。RAG-System のチャットで呼び直す、bonsai の読み込みを繰り返す、といった回避は当てない
(どちらも VRAM を持ったままの Strata には効かず、失敗を遅らせるだけ)。

## 決めたこと

- **裁定役の道では Strata に `POST /v1/unload?wait=60` を送る** (候補 (b))。Strata は「GPU が要る別のサーバーのため」にこの待ちを持つ (Strata の #1997)。
  止めた要求が終わった直後に Strata 自身が下ろすので、外から聞き直すより確か。管理画面のアンロードは今までどおり即答 (`?wait=` なし)。
- **裁定役の道では `/health` の `loaded: false` を信じず、いつも送る。** 起動中の Strata は `loaded: false`・`in_flight: 0` と言いながら VRAM を取る (実測)。
  本当に空なら `200 not loaded` が返るだけ。
- **下ろせなかったと分かるもの** (`409`・`408`・`429`・5xx の断り、待っても載ったまま、`?wait=` の間に答えない) は次に許可を出さない。
  それ以外 (下ろす道が無い・鍵の誤りなどの 4xx・サーバーが答えない) は今までどおり先へ進む。待っても変わらないものでグループ全体を止めないため。
- **AI サービスの下ろし (`unload_service`) は今のまま** (`unload-every-model-2026-11-30.md` の決め)。いまの答えは「断った」と「つながらない」を分けていない。
- **段 3 (読み込みに失敗したモデルの行を表から外す) は行わない。** 前のモデルが下りるまで次に許可を出さなくなれば、表に残る行は害が無い
  (次に別のモデルが要るとき、その行を下ろす要求が `not loaded` で終わるだけ)。上流のエラーから「載っていない」と決めると、
  載ってから `400` (窓あふれ・画像を読めない) で返したモデルを表から消し、その上に次を読み込ませてしまう。

## 段

| 段 | 中身 | 状態 |
| --- | --- | --- |
| 1 | 型 B の原因を V100 のログで決める | ✅ 2026-12-02。bonsai のルーターのログでは、型 B の各回の 6〜20 秒前に bonsai が下ろされ、Strata が冷えた状態から起動していた。起動中の `/health` は `loaded: false` (調査の文書に追記) |
| 2 | 実機で量る: 起動中・生成中に接続を切ったあとの `POST /v1/unload` | ✅ 2026-12-02。起動中は待たないと `409`、`?wait=240` で 31 秒待って `unloaded`。生成中に切った直後は `200`。下ろしたあと VRAM は 4 MiB |
| 3 | `strata.rs`: 裁定役の道 (`unload_for_room`) は `loaded` を見ずに `POST /v1/unload?wait=60` を送る。送った要求が待ちの間に答えなければ `StillLoaded` | ✅ 2026-12-02。`strata::unload_for_room`。試験 `a_strata_row_unloads_through_its_own_command` に裁定役の道を足した |
| 4 | `LlmServer::release_model` が「場所が空いたか」(`bool`) を返す。`Refused` の 408・409・429・5xx と `StillLoaded` は `false` | ✅ 2026-12-02。`STRATA_ROOM_WAIT` (60 秒)・`held_for_now` |
| 5 | 裁定役: `Evictor::evict` が `bool` を返す。下ろせなかったモデルは表に残し (`held`)、待ち手は 2 秒置いて頼み直す。`model_wait` が切れたら `503 model_busy` | ✅ 2026-12-02。`EVICT_AGAIN` (2 秒)。試験 `a_model_its_server_still_holds_keeps_the_room_until_it_lets_go`・`a_model_that_is_never_let_go_ends_the_wait_at_its_deadline` |
| 6 | 裁定役: `held` のモデルは、VRAM の巡回が `loaded: false` と読んでも表から消さない (起動中の Strata)。下ろせたら `held` から外す | ✅ 2026-12-02。同じ試験の中で `forget_unloaded` が `false` |
| 7 | 文書: `docs/backends/strata.md`・`strata.rs` の頭・`docs/api` の待ちの説明 | ✅ 2026-12-02。`strata.md`・`ai-features.md`・`strata.rs` の頭 |
| 8 | `ai-router-dev` に入れ、実機で切り替える: Strata が冷えた状態から起動中の `batch` と、生成中の `batch` のそれぞれに bonsai を割り込ませ、bonsai が答えること、Strata の `model unloaded` が bonsai の読み込みより前にあること | ✅ 2026-12-02。冷えた起動中: bonsai は 30.1 秒で `200` (Strata の起動を待って下ろした)。生成中: 6.8 秒で `200` (Strata は 927 トークンで `cancel`、`model unloaded` のあと bonsai が読み込み)。どちらも bonsai の `exited with status 1` は無く、止めた `batch` は走り直して `200` |
| 9 | 冷えた Strata の起動中に呼び手が取り消すと、qwen の行は使われていないまま残り、巡回が `loaded: false` で消していた (助言で見つけ、dev で `502` を再現)。Strata の `loaded: false` を巡回では「何も言っていない」(`Resident::NoSay`) として扱い、Strata の行を表から外すのは下ろす要求の答えだけにする | ✅ 2026-12-02。同じ場面で bonsai は 22 秒待って `200`。試験 `strata_and_a_router_say_what_they_hold_and_the_table_follows` を新しい約束に直した |

残りの調べ (切り替えと関係があるか分からないもの) は [model-switch-unload-refused-remaining-2026-12-02.md](../../research/open/model-switch-unload-refused-remaining-2026-12-02.md)。

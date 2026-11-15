# llama.cpp のアンロード (段 L1)

方針は [new-backends-2026-11-15.md](../plan/done/new-backends-2026-11-15.md) の §1 (a) と §4 の L1、事実は [同名の調査](../research/done/new-backends-2026-11-15.md) の §4、入口は [new-backends-p0a-2026-11-15.md](new-backends-p0a-2026-11-15.md)。2026-11-15。進捗表の ✅ はここでは付けない (親が付ける)。

## 変えたこと

- **`router_mode` が真の `openai` 行だけ**、`release_model` が llama-server の router mode へ下ろす。`router_mode` が無い・偽の行は今までどおり何も送らない (一覧を読むことも)。
  - `llm-wire/src/openai_compat.rs`: `unload_router_model` (送り先は行の URL の末尾の `/v1` を除いた根・鍵は同じ行の `api_key` を Bearer で)・`router_model_held` (`GET /models` の `data[].status.value` が `loaded`/`loading` なら載っている。`status` が無い一覧は単体のサーバーで `None`)・`RouterUnload` (結果)・`ROUTER_UNLOAD_CHECKS` (30)・`ROUTER_UNLOAD_PAUSE` (1 秒)。
  - `llm-wire/src/llm.rs`: `LlmServer::with_router_mode` (`openai` の系統だけが受ける。ほかの系統では何も変えない)・`release_model` の枝。結果が `Gone` 以外ならログ (`warn`) に残して先へ進む。
  - `core/src/config.rs`: `AiEndpoint::llm_server` が行の `router_mode` を渡す。
  - `core/src/ai_backends.rs`: `ServiceTraits::unloads(row)` が、`RouterMode` の欄を持つ系統で行が `router_mode: true` のとき真。`needs_group_alone` と `check_ai_endpoints` (`GroupOfItsOwn`) はこの行ごとの判定を使うので、真の行は同じグループに他のサービスを置ける。`gpu_group.rs` は変えなくてよかった (`evict_model` が `release_model` を呼ぶ)。
- **流れ** (Ollama の `unload_and_wait` に合わせた): `GET /models` で対象のモデルを見る → 載っていなければ何も送らず終わり → 載っていれば `POST /models/unload {"model": <行の model>}` を **1 回** 送る → 1 秒おきに最大 30 回 `GET /models` を読み、`unloaded`・`sleeping` など (載っていない状態) になるのを待つ。ロードは送らない。
- **失敗の扱い** (方針どおり「捨てる」。`gpu_group` は止めず、次のモデルへ進む): 一覧が読めない (`Unlisted`)・router が拒否した (`Refused`)・30 回見ても載ったまま (`StillLoaded`)・`status` の無いサーバー (`NotARouter`、何も送っていない) は `warn` に残して返る。拒否は **408・409・429 以外の 4xx** (鍵の誤り・道が無い) を直ちに諦める (やり直しても変わらない)。5xx・時間切れ・408/409/429 は次の確認の回にやり直す。受理された unload は再送しない (応答が成功なら、あとは待つだけ)。
- **模擬**: `core/src/ai_service_client/mock_llama_router.rs` (`MockLlamaRouter`。ほかの `mock_*.rs` と同じ流儀: `start`・`set(LlamaBehavior)`・`seen`・`unloads`。router の `/models`・`/models/unload`・Bearer の鍵・単体のサーバー・一覧の失敗・拒否・混雑 (503)・下りないモデル)。
- **文書**: `docs/ai-features.md` の「下ろす」の節の `openai` 行を 2 行に (router_mode が真 / 無いか偽)。

## 検証

- 足した試験: 流れ (載っている→1 回送る→確認)・載っていないモデル/一覧に無いモデルに送らない・単体のサーバーに送らない・一覧が読めない・鍵の誤り (一覧の段で止まる)・403 の拒否は 1 回で終わる・503 を 2 回受けてからの受理・下りないモデルは 1 回の送信で諦める・`status` の読み (`loaded`/`loading` ほか)・`router_mode` の行/無い行/偽の行を `evict` に通して、無い行には**一覧すら送らない**こと・2 つの router の行がそれぞれ自分の URL に自分の鍵だけを送ること・届かない URL で evictor が戻ること・`unloads`/`needs_group_alone`/`check_ai_endpoints` の行ごとの判定。
- `cargo test --workspace --locked --no-fail-fast`: 847 件 (今まで 839) すべて通る。clippy `-D warnings --all-features --all-targets`・`python3 -I -m unittest discover -s scripts/tests` (23 件)・`check-doc-links.py` (81 files, 0 broken)・`check-code-doc-refs.py`: 通る。
- **変異** (3 件。全部試験が落ちた): (1) `unloads` が `router_mode` を見ない (`can_unload` だけ) → 行ごとの判定の 2 件が落ちた。(2) `llm_server` が `with_router_mode(true)` を常に渡す → 「router_mode の無い行には一覧すら送らない」の `evict` の試験が落ちた。(3) `unload_router_model` の送り先を根でなく `/v1` つきの URL に → 流れ・単体・拒否の 3 件と `evict` の 1 件が落ちた。

## 見られなかったこと (実機は触っていない: llama.cpp は取得も起動もしていない)

- 同梱の b10087 の `llama-server --help` にルーターモードの旗があるか・`/models/unload` が `--api-key` で守られるか・存在しないモデルや単体のサーバーに送ったときの状態コード。**既存の文書にも b10087 の `--help` の記述は無い** (調査 §4・§6 が「読んでいない」と書くのみ)。README の事実 (`POST /models/unload {"model"}`・`GET /models` の `status.value`) だけで作り、模擬で確かめた。
- README の例の `unload` の応答は JSON として不正 (末尾のカンマ) とあるので、**応答の本文は読まない** (成功の状態コードだけ見て、効いたかは `GET /models` で確かめる)。
- 下ろしている途中の `status` の名前 (`unloading` のような値があるか)。`loaded`/`loading` 以外は「載っていない」と読むので、途中の値があれば早めに終わりうる (その場合も次のロードはルーターの自動ロード)。
- `--no-models-autoload` のサーバーは対象外 (ロードを送らないため。文書に書いた)。

## 次の段 (D) への注意

- `docs/ai-features.md` の行の表 (46〜 行) に `router_mode` の欄の行は足していない (この段は「下ろす」の節だけ)。D か P0b (管理画面の欄) で足す。
- 共有の `CARGO_TARGET_DIR` に別の写しがあると、**同名の path 依存 (`llm-wire`・`core`) の古い rlib が使われ**、「`RouterUnload` が無い」のような存在しない型の誤りが出た。`touch` で対象の `src/*.rs` の時刻を新しくすると直る。

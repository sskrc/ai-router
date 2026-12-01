# モデルを切り替えると upstream_error になる (V100 のグループ)

2026-12-02。利用者の報告: 「モデルの切り替え時に AI-Router が upstream error を起こすことが多い」。
`ai-router-dev` の `ai-router.service` のログ (2026-11-29 〜 12-02)、コード、行の設定を読んだ。
方針は [model-switch-unload-refused-2026-12-02.md](../../plan/open/model-switch-unload-refused-2026-12-02.md)。

## 何が起きているか

利用者の目に入る `502 upstream_error` の大半は、bonsai (`bonsai-2.5-27b-qsa`、llama-server のルーター `100.119.12.1:8110`) の
`HTTP 500 model name=bonsai-2.5-27b-qsa failed to load` だった。11-29 0 時から 12-02 までに 25 回。
直前のログで 3 つに分かれる。

| 型 | 回数 | 直前のログ |
| --- | --- | --- |
| A. 外すのを断られた | 9 | `a batch step made way for an interactive call` (8 回。11-29 00:08 の 1 回は無し) のあと、25 ms ほどで `the server did not let go of the model; continuing ... :8088 ... outcome=Refused(409)`。1〜2 秒後に bonsai が失敗 |
| B. 断られていないのに失敗 | 11 | `made way` のあと警告なし。2〜4 秒後に bonsai が失敗 (11-30 11:05・23:05、12-01 10:43〜10:49 の 8 回・17:12) |
| C. 外す要求すら出ない | 5 | 11-29 18:06:33〜38。A の失敗の直後に続けて呼ばれ、何も外さずに失敗 |

切り替えの相手は全部、Strata の `qwen3.8-flash-next-sync-xs` (`100.119.12.1:8088`) で動いていた `batch` の呼び出しだった
(RAG-System の裏の仕事)。どちらも GPU のグループ `V100` (16 GB、15.77 GiB) にある。

同じ型は bonsai 以外でも出ている。11-30 21:35:53 に `:8088` が `409` で断り、8 秒後に image-gen (ComfyUI) が
`ComfyUI exited during startup (code 1)` で失敗した。

## 確かめた仕組み

### 1. 外せなかったのに、表はモデルを消して次に許可を出す

- 裁定役の `ModelTable::acquire` は、場所が要るとき `Step::Evict(keys)` で `evict` を呼ぶ
  (`core/src/arbiter/models.rs`)。`Evictor::evict` は何も返さない。
- `evict` は、外す要求の成否にかかわらず `Evicting::finish` → `end(true)` を呼び、そのモデルを `rows` から消す。
  次に回ると `room_for` が `Free` を返し、次のモデルに許可が出る。
- 外す側 `LlmServer::release_model` (`llm-wire/src/llm.rs`) は、`Refused`・`StillLoaded`・`Unlisted` を警告に出すだけで、
  呼び手に何も返さない (「the caller has asked, and goes on」)。
- `gpu_group::unload_service` (AI サービス) も同じで、失敗はログだけ (`unload-every-model-2026-11-30.md` の決め)。

### 2. Strata は処理中だと `409` で断り、AI-Router は 1 回で諦める

- `strata::unload_strata` (`llm-wire/src/strata.rs`) は `POST /v1/unload` を 1 回だけ送り、2xx 以外は即 `Refused`。
- Strata は実行中の要求を持つと `409` を返す (`docs/backends/strata.md`)。`?wait=` を付けると待つ道があるが、
  AI-Router は付けない。これは管理画面のアンロードを他の呼び手の処理で止めないための決め
  (`strata-backend-unload-2026-11-16.md`) で、裁定役の切り替えも同じ関数を通る。
- 比べると、llama-server のルーター (`openai_compat::unload_router_model`) は `408`・`409`・`429` を
  「待てば変わる」として 1 秒おき最大 30 回まで見直す。Strata と llama-swap の道には、この見直しが無い。

### 3. 道を譲った直後に、Strata はまだ処理中

- `batch` の 1 手順は、急な呼び出しが来ると上流のストリームを閉じて手を引く
  (`router/src/completion.rs`、`batch-preemption-2026-11-29.md`)。閉じた時点で、枠とモデルの使用を返す。
- 裁定役から見れば、その時点で qwen は「誰も使っていない」。待っていた bonsai の呼び出しが、すぐ外す要求を出す。
  ログでは `made way` から `Refused(409)` まで 25 ms。
- Strata の側では、閉じられたストリームの要求がまだ終わっていない。だから `409`。
- `batch-preemption-2026-11-29.md` の PR は「実機でサーバーが生成をやめることは確かめていない」と書いている。
  ストリームを閉じてから Strata が処理中でなくなるまでの時間は、まだ量っていない。

### 4. 読み込みに失敗したモデルも表に「載っている」として残る (型 C)

- 許可を出した時点で `step` は `rows` に bonsai を入れる。読み込みが失敗しても、呼び手が使用を返すだけで、行は残る。
- `room_with` は、表にある行には `Free` を返す。続けて bonsai を呼ぶと、何も外さずにそのまま bonsai へ送り、また失敗する。
- 外したはずの qwen は、10 秒ごとの VRAM の巡回 (`observe_loaded`) が `:8088` の `/health` (`loaded: true`) を読んで表に戻す。
  bonsai の行は、巡回が「載っていない」と読んでも、そのあとに使われていれば消えない (`forget_unloaded` は
  `last_used < read_at` の行だけ)。呼び直しが続く間は、表が実際と食い違ったままになる。

## 確かめていないこと (型 B)

型 B の 11 回は、外す要求が `Gone` で終わった (警告が出ない) のに bonsai が読み込めなかった。考えられる筋は 2 つあり、
どちらも V100 の機械のログが無いと決められない。

- Strata の `/health` が、エンジンを止めている途中や立ち上げている途中に `loaded: false` と言う。
  その場合、`strata::unload` は何も送らずに `Gone` を返す。10:4x の組は、1 回目の失敗の約 1 秒後に
  `batch` が走り直している (`stops=2`)。Strata が読み込み直している最中に bonsai が来た筋と合う。
- Strata が `loaded: false` と言った時点では、VRAM がまだ空いていない (文書の「約 0.3 秒」は RTX 5060 Ti での値で、V100 では量っていない)。

V100 の機械には、このセッションから入れなかった (ssh のホスト鍵が未登録)。要るログは次の 2 つ。

- Strata: `~/.config/SyncStrata/run/strata-auto.log` の 12-01 10:43:10〜10:50:00 と 19:07:30〜19:08:20 (JST)。
- bonsai のルーター (`:8110`) の、同じ時刻のログ (子の llama-server が読み込みでどう落ちたか。CUDA の確保の失敗か)。

## 切り替えと関係ない upstream_error

同じ期間に出ていたが、切り替えとは別の原因のもの。

- bonsai の `decode() failed: failed to process speculative batch` (4 回)・`failed to process mtmd chunk` (1 回): bonsai のエンジンの不具合。
- qwen3.8-27b (P40) の `request (… tokens) exceeds the available context size (16384 tokens)` (4 回): 窓あふれ。
- gemma の `Failed to load image or audio file` (2 回): 渡した画像を読めない。

11-30 17:50〜18:05 の music-gen・image-gen の CUDA OOM (`Process 261765 has 12.79 GiB`) と、
18:05・18:35 の qwen の `the engine exited before it was ready` も V100 で VRAM が足りなかった型だが、
直前に外す要求のログが無く、何が場所を持っていたかは分からない。

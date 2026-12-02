# モデルを切り替えると upstream_error になる (V100 のグループ)

2026-12-02。**済み** (`model-switch-unload-refused-2026-12-02.md` の prs)。利用者の報告: 「モデルの切り替え時に AI-Router が upstream error を起こすことが多い」。
`ai-router-dev` の `ai-router.service` のログ (2026-11-29 〜 12-02)、コード、行の設定を読んだ。
方針は [model-switch-unload-refused-2026-12-02.md](../../plan/done/model-switch-unload-refused-2026-12-02.md)。
分類できずに残したものは [model-switch-unload-refused-remaining-2026-12-02.md](../open/model-switch-unload-refused-remaining-2026-12-02.md)。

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
  2026-12-02 に量った: 生成中に切ると、Strata は 1 秒足らずでやめる (`done: … (disconnect, cancel=True)`)。起動中に切ると、起動が終わるまで (約 30 秒) 処理中のまま (下の型 B)。

### 4. 読み込みに失敗したモデルも表に「載っている」として残る (型 C)

- 許可を出した時点で `step` は `rows` に bonsai を入れる。読み込みが失敗しても、呼び手が使用を返すだけで、行は残る。
- `room_with` は、表にある行には `Free` を返す。続けて bonsai を呼ぶと、何も外さずにそのまま bonsai へ送り、また失敗する。
- 外したはずの qwen は、10 秒ごとの VRAM の巡回 (`observe_loaded`) が `:8088` の `/health` (`loaded: true`) を読んで表に戻す。
  bonsai の行は、巡回が「載っていない」と読んでも、そのあとに使われていれば消えない (`forget_unloaded` は
  `last_used < read_at` の行だけ)。呼び直しが続く間は、表が実際と食い違ったままになる。

## 型 B: 起動中の Strata は `loaded: false` と言う (2026-12-02 に V100 で確かめた)

型 B の 11 回は、外す要求が `Gone` で終わった (警告が出ない) のに bonsai が読み込めなかった。V100 の機械
(`NekkoPVE-Ubuntu-Volta`、Tesla V100-PCIE-16GB) のログとコードで、原因は Strata の起動中の答えと決まった。

- bonsai のルーター (`~/AI/Bonsai2/router.log`、時刻は 11-28 22:10:01 の起動からの経過) では、型 B の失敗の 6〜20 秒前に、
  毎回 bonsai が下ろされていた (`unload: stopping model instance`)。下ろしたのは、`batch` の qwen の呼び出しに場所を作る裁定役。
  そのあと Strata が冷えた状態から起動し、その最中に bonsai の呼び出しが来た。
  - 12-01 10:43 の回: 10:43:11 に bonsai を下ろす → 10:43:14 に bonsai の読み込み → KV キャッシュの 5440 MiB で
    `cudaMalloc failed: out of memory` → `exited with status 1` (V100 の時計は AI-Router の約 2 秒遅れ)。
  - 11-30 11:05・23:05、12-01 17:12 も同じ形 (下ろしてから 6 秒・7 秒・20 秒後に失敗)。
- Strata (`~/.local/share/SyncStrata/app/engine/serve/serve/server.py`) の `/health` の `loaded` は `engine.alive()` で、
  エンジンは READY になるまで alive でない (Strata の #344)。`/v1/status` の `loaded` も同じで、`activity.in_flight` は起動中 0。
  外からは、起動中と空の区別が付かない。
- 起動中は、要求が `fifo` を握ったまま `ensure_loaded` を走らせるので、`POST /v1/unload` は `busy` (`409`) を返す。
  `?wait=<秒>` (Strata の #1997、「GPU が要る別のサーバーのため」) を付けると、走っている要求が終わるまで待って下ろす。
- AI-Router の `strata::unload` は、`loaded: false` を読むと何も送らずに `Gone` を返していた。

実機で量った値 (2026-12-02、V100 が空のとき、`:8088` に直接):

| 場合 | `/health` の `loaded` | `in_flight` | VRAM | 待たない `POST /v1/unload` | `?wait=` 付き |
| --- | --- | --- | --- | --- | --- |
| 冷えた状態から起動中に接続を切った | `false` | 0 | 730 → 1272 MiB (増えている) | `409` | `?wait=240` で 31.2 秒待って `unloaded`。そのあと 4 MiB |
| 生成中に接続を切った直後 | `true` (切る前) | 1 (切る前) | 15996 MiB | `200` | `not loaded` (もう下りていた)。そのあと 4 MiB |

Strata は接続が切れると生成をやめる (`server.out` の `done: … (disconnect, cancel=True)`)。載ると V100 をほぼ使い切る (15996 / 16384 MiB)。

## 切り替えと関係ない upstream_error

同じ期間に出ていたが、切り替えとは別の原因のもの。

- bonsai の `decode() failed: failed to process speculative batch` (4 回)・`failed to process mtmd chunk` (1 回): bonsai のエンジンの不具合。
- qwen3.8-27b (P40) の `request (… tokens) exceeds the available context size (16384 tokens)` (4 回): 窓あふれ。
- gemma の `Failed to load image or audio file` (2 回): 渡した画像を読めない。

11-30 17:50〜18:05 の music-gen・image-gen の CUDA OOM (`Process 261765 has 12.79 GiB`) と、
18:05・18:35 の qwen の `the engine exited before it was ready` も V100 で VRAM が足りなかった型だが、
直前に外す要求のログが無く、何が場所を持っていたかは分からない。

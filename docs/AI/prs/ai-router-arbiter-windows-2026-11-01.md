# AI-Router の順番待ちと窓 (段 R3、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/done/ai-router-2026-11-01.md) の R3。設計は §3 (モデルの出し入れ)・§4 (待ち行列と窓)。前の段は [ai-router-compat-api-2026-11-01.md](ai-router-compat-api-2026-11-01.md) (R2)。モデルの表と呼び手の載せ替えは [model-table-in-arbiter-2026-11-01.md](model-table-in-arbiter-2026-11-01.md) (A2a)・[gpu-callers-on-use-model-2026-11-01.md](gpu-callers-on-use-model-2026-11-01.md) (A2b)。利用者向けの文書は [docs/ai-router.md](../../ai-router.md)。

## 何が起きていたか

R2 の互換 API は、行の枠までを通すだけだった。AI-Router は GPU の順番待ちを使わず、同じグループの別のモデルへの呼び出しが重なっても、誰も待たせず、誰も下ろさなかった。`batch` の要求は同時実行の数だけで受けていて、裏の処理がいくらでも流れ込めた。順番待ちの表は、モデルの大きさを知らなかったので、同じグループには常にモデルを 1 つずつしか載せなかった。

## 変えたもの

### `rag-core`

| 何 | どこ |
| --- | --- |
| モデルの表に VRAM の予算と大きさ。`GpuGroups::set_budget(グループ, 量, 余白)`・`observe_size(鍵, 大きさ)`。規則 4 の「大きさが分かるグループでは、予算に入るだけ一緒に載せる」を `ModelGroup::room_for` に実装した: 載っていれば使う・予算に余白があれば下ろさず載せる・足りなければ使っていないモデルを、最後に使ったのが古い順に、入るまで下ろす・使っているモデルは下ろさず待つ。常駐 (`declare_model`) は下ろさず、予算から引く。大きさは、モデルを下ろしたあとも覚える (次に載せるときの大きさ) | `core/src/arbiter/models.rs` |
| 大きさが分からないとき・予算を超えるモデルは、今までどおり 1 つずつ。「予算より大きいモデルは載せない」にはしない (締め出されて、永久に動かないため) | 同上 `room_by_size` |
| `GpuGroups::fits_now(鍵)` (下ろさず・待たずにすぐ使えるか)・`is_loaded(鍵)` | 同上。窓の選び方が使う |
| ダッシュボードの型 `GpuGroupSnapshot` に `budget` (量 − 余白)。`arbiter.generated.ts` を作り直した | `core/src/arbiter/gpu.rs`・`apps/frontend-web/src/types/arbiter.generated.ts` |
| **`gpu_group` を `fs` から `rag-core` へ移した** (`endpoint_key`・`llm_key`・`use_key`/`use_llm`・`ModelHeld`・`EndpointEvictor`・`evict_model`・その試験 3 件)。AI-Router は `fs` に頼れない (方針 §10) が、行の鍵と下ろし方は同じ表の行のものだから。`fs` は `common::gpu_group` として再エクスポートするので、呼び手は変えていない。`use_key_in`・`use_llm_in` は、組を指定する形 (AI-Router は自分のプロセスの `arbiter()` を渡し、試験は自分の組を渡す) | `core/src/gpu_group.rs`・`core/src/lib.rs`・`src/common/mod.rs`・`core/src/http.rs` (有限の読みの走査の一覧のパスを直した) |
| `nvidia-smi` を読む部品。グループの量 (`--query-gpu=index,memory.total`)・プロセスの使用量 (`--query-compute-apps=pid,used_memory`、`/proc/<pid>/status` の `NSpid` も数える)。無い・答えない・見えないときは空か `None` | `core/src/gpu_memory.rs` (新規)・`core/src/converter.rs` (外部プログラムの一覧に理由つきで足した) |
| `Ollama::loaded` (`/api/ps` の `size_vram` つき)・`loaded_models` | `core/src/ollama.rs` |
| whisper サービスの `/api/ai/status` が `vram_bytes` を返す (載っているとき、子プロセスの量)。`status` は排他を取らない決めなので、子の pid も排他の外に写してある。ドライバが言う番号 (PID 名前空間の中の子には分からない) は、子を起こす前後の `nvidia-smi --query-compute-apps` の差で、新しく増えた 1 つだけを選んで知る (2 つ以上増えたら誰のか分からないので `null`) | `core/src/whisper_service/mod.rs`・`core/src/gpu_memory.rs` |

### `ai-worker` (Python)

`/api/ai/status` が `vram_bytes` を返す。モデルが載っているときだけ、NVML (なければ `nvidia-smi`) が答える、このプロセス (と `NSpid` の別の番号) の使用量。載っていない・答えられないときは `null`。`ai_worker_common.process_vram_bytes`・`main.py`。`docs/ai-service-protocols.md` の約束の表に足した。

### AI-Router (`router/`)

| 何 | どこ |
| --- | --- |
| 設定に `[arbiter]` (`margin_mb` 512・`min_hold_seconds` 180・`max_hold_seconds` 1200・`lease_seconds` 60) と `[groups.<名前>]` (`vram_mb` か `gpu_index`) | `config.rs` |
| 量と大きさを知る巡回 (10 秒ごと): 表を読み直し、グループの量を `vram_mb` → `gpu_index` の `nvidia-smi` → 「AI-Router と同じ機械のグループで GPU が 1 枚」の順に決めて渡し、Ollama の `/api/ps` と AI サービスの `vram_bytes` を読んで大きさを渡す。公開 API だけのグループには予算を付けない | `vram.rs` (新規) |
| サーバー起動で、プロセスの `arbiter()` に `EndpointEvictor` (表の行を、下ろすたびに読み直す) を渡す | `server.rs` |
| 窓 (§4): `POST /v1/windows`・`/renew`・`DELETE`。窓は、アービターの**期限つきのモデルの使用** (`use_model_leased`、`batch` クラス) として持つので、載せたモデルは窓の間は誰も下ろさず、より急ぎの呼び手が別のモデルを待つと、更新の答えが `yield` (`urgent`) になる | `windows.rs`・`window_api.rs` (新規) |
| 需要の表と選び方: `(トークン, モデル)` ごとの件数と古さ。60 秒覚える (呼び手が窓を頼み直すまでの間も順番に数えるため)。選ぶ順は下の「判断」 | `windows.rs` |
| `X-AI-Window` の付いた要求だけが `batch`。窓の行・トークン・同時件数を確かめ (`window_required`・`window_closing`・`window_full`・`window_model_mismatch`)、窓の下の要求はモデルの使用を取らない (窓が持つ)。窓の外の `batch` は `429 window_required` (`Retry-After: 5`) | `completion.rs` |
| R2 の互換 API の LLM の呼び出しも `use_model` を通す (行の枠のあと、呼び出しの間だけ。待つ上限 600 秒、超えたら `503 model_busy`)。公開 API の行は使用を取らない | `completion.rs` |
| 方針に `admin` (既定 `false`)。`GET /admin/arbiter` は管理のトークンだけ (`gpu`・`windows`・`demands`) | `policy.rs`・`window_api.rs` |
| `Serving::new` が、組 (`&'static GpuGroups`) と窓の数を受ける | `completion.rs`・`server.rs` |

## 判断

- **窓は、アービターの使用として持つ。** 窓だけの別の表を作ると、「窓のモデル」と「アービターが下ろしてよいと見るモデル」が食い違う。使用なら、使っている間は下ろせず、急ぎの待ちが来れば `yield_requested` が立つ (A2a で作ったもの) ので、窓の割り込みは新しい仕組み無しに決まる。AI-Router が落ちれば使用は期限で消える。
- **「最低 3 分か需要が尽きるまで」「上限 20 分」の読み方。** 方針の文は 2 通りに読めた。次のとおりにした (方針の §4 にも書いた)。最低の時間のあいだは、どの需要も替えさせない。そのあとは、窓の持ち主が `pending` 0 と言えば終わり (`drained`)、そうでなければ、上限の時間に達して別のモデルが待っているときに終わる (`other_model`)。別のモデルの需要の方が大きいというだけでは、最低の時間のあとも替えない (替えると、2 つの大きな列の間で 3 分ごとに載せ替えが続く)。
- **次に載せる需要の選び方。** (1) 載っているモデルの窓はすぐ出る。(2) 予算に入って下ろさずに載るモデルも、すぐ出る (待っている、下ろさないと載らない需要の後ろには並ばない。下ろすものが無いので、誰も押しのけない)。(3) 下ろさないと載らないモデルは、ほかのモデルの窓が守られている間は待つ。待つ需要の中では、**窓をもらったのが一番古いトークンから**、同じトークンの中では、得点 `ln(1+件数) + ln(1+古さ(分))` の大きい方。トークンの順を得点より先にしたのは、「同じクラスの中ではトークンを順に回す」ため (大きな列を持つトークンが、小さな列のトークンをずっと待たせない)。得点が対数なのは、長い列が古さを、古い 1 件が件数を、一方的に押しつぶさないため。
- **`yield` を言われた窓は、30 秒の猶予で取り上げる。** 呼び手が返さない (落ちた・止まった) と、急ぎの呼び手が窓の期限 (60 秒) まで待つことになるため。猶予のあいだも、走っている要求は終えられる。新しい要求は `429 window_closing` で断る。
- **公開 API の行 (GPU を使わない) にも窓は出す。** `batch` は窓の外では受けない決めなので、窓を出さないと、公開 API の行に `batch` が送れなくなる。使用は取らず、待たずにすぐ出す。
- **窓の同時件数は、トークンの `concurrency.batch` と行の `max_parallel` の小さい方。** 同時件数の数え (`limits`) は、窓の下の要求にもそのまま効くので、トークンの数が先に当たるときは `too_many_running`、行の数が先に当たるときは `window_full` になる。
- **`X-AI-Window` の付いた要求は、クラスを言わなければ `batch`。ほかのクラスを言うと断る (`window_is_batch`)。** 窓は裏の処理のためのものなので、窓を持ちながら急ぎのふりをさせない。
- **管理のトークンは方針の欄 `admin` で表す。** R1 の方針には「管理のトークン」を決める欄が無かった。管理の API を足すので、新しい欄にした (新しい名前のトークンを別に作る道は、トークンの表を 2 つにするので採らない)。
- **窓が壊れたときの答え。** 更新の `404 window_not_found` は「窓が無い (期限切れ・返し済み・別のトークン)」で、呼び手は `yield` と同じに止める。`DELETE` は、無い窓でも 204 (別のトークンの窓かどうかを答えない)。
- **大きさを知らないうちは 1 つずつ。** 最初の 1 回は、どのモデルも大きさが分からないので、載せ替えが起きる。巡回が大きさを見たあと (10 秒以内)、2 回目から一緒に載る。
- **AI サービスの大きさは「そのプロセスが使っている量」。** CUDA のコンテキスト分が入る。予算を少し多めに使うので、安全側。

## 試験

- `cargo test -p ai-router`: 100 件が通る (R3 の前は 76 件)。3 回続けて流して揺れなし。新規 24 件:
  - `windows` 13 件 (`start_paused` の時計): 空いているグループは窓をすぐ出し、モデルを使用として持つ・窓が守られている間 (最低 3 分、そのあとも仕事がある間) は別のトークンのモデルは載らず、`drained` と言われて返したあとに載り、`m1` が下ろされる・最低の時間は仕事が無くても守る・上限の時間で、別のモデルが待つなら `other_model` (待つものがなければ続く)・トークンは、件数に関わらず古い方から順に回る・同じトークンの需要は件数と古さの得点が大きい方から (6 時間待った 3 件が 300 件に勝つ)・チャットが別のモデルを待つと窓が `urgent` と言われ、更新しても猶予を超えて延びず、新しい要求は `Closing`、返すとチャットがモデルを得る・返されない窓は猶予で、更新されない窓は期限で消え、モデルの使用も戻る・予算に入る 2 つは一緒に窓をもらい、何も下ろされず、3 つ目は待つ・窓の同時件数と行・トークンの照合・公開 API の行は使用を取らない・需要は 60 秒で忘れる・同時の 2 つの要求は 1 つの窓。
  - HTTP 6 件 (`completion/tests.rs`): 窓の開く・更新・返す・各エラーのコード・`concurrency.batch` が 0 のトークンと見えないモデル・窓の下の `batch` (束の名前が窓の行に行く・使用はモデル 1 つに窓の 1 件だけ・行が 2 件のとき 3 件目は `window_full`・ほかのトークンと窓なしと窓違いのモデルは断る)・チャットの呼び出しがモデルを使用として持ち、別のモデルの要求が待つ・待つ上限で `503 model_busy`・`/admin/arbiter` の権限と中身。
  - `vram` 4 件 (グループの量の決め方・巡回が予算を渡す・偽の Ollama と偽のサービスから大きさを読み、予算に入る 2 つが一緒に載る・何も言わないサーバーは何も言わない)・`config` 1 件。
  - 変えた既存の試験 2 件: `the_class_is_read_and_lowered_…` と `a_token_over_its_running_requests_…` は、窓の外の `batch` を 429 で断るようになったので、そこを `window_required` と `user_job` に直した。
- `cargo test -p rag-core --lib arbiter` 43 件が通る (新規 7: 一緒に載る・使っていない古いものから下ろす・使用中は下ろさない・常駐は予算から引く・大きさが分からなければ 1 つずつと、覚えた大きさ・予算より大きいモデルは締め出さない・`fits_now`)。`gpu_memory` 4 件 (出力の解析・`NSpid`・道具が無いホストでも失敗しない)・`ollama` 1 件 (`/api/ps` の `size_vram`)。`gpu_group` 3 件は `fs` から移したもの (そのまま通る)。
- `cargo test -p rag-core --lib`: 前から落ちる `converter_sandbox::a_directory_holding_the_converters_own_program_is_not_covered` (mount namespace が無いホスト) 以外が通る。
- `cargo test -p fs --lib`: 1631 件が通り、前から落ちる 3 件 (`a_job_reserves_the_disk_until_its_work_is_over`・`a_child_cannot_read_the_workers_environment`・`pdftotext_and_soffice…`) のほかに `code_sandbox::the_sandbox_reads_its_files_under_a_closed_umask` が一度落ちた (単独では通る。並列の時だけの umask の揺れで、この段とは関係しない)。`arbiter`・`stage_batch`・`provider` を絞って流しても通る。
- `cargo clippy --workspace --all-targets -- -D warnings`: 前からの `subtitle_translate.rs` の `await_holding_lock` 1 件だけ。
- ai-worker (dev のコンテナの venv で `python -P -m unittest discover -s tests`): 136 件のうち、写しに `locks/` を入れなかったための 1 件 (`test_the_generated_lists`) を除いて通る。新規 2 件 (`vram_bytes` が載っているときだけ答える・ドライバの数字からこのプロセス分だけを数える)。
- **実機** (このホストの Ollama の gemma4:e4b と `nvidia-smi`、ビルドした `ai_router serve`、使い捨ての DB): `nvidia-smi` から予算が `12,348,030,976` (12288 MiB − 512 MiB) になる・窓なしの `batch` は `429 window_required`・窓を開いて `X-AI-Window` つきの要求が `X-AI-Class: batch` で通る・窓がモデルを使用 1 で持つ・更新が `ok`・返すと 204・巡回が `/api/ps` から `3,149,597,244` を読んで表の大きさにする・通常の要求のあと使用が 0 に戻る。DB と設定は消した。

## 残したこと・できていないこと

- **ai-worker の `vram_bytes` は、PID 名前空間の中では `null` になる (dev で確かめた)。** `PrivatePIDs` のユニット (と LXD のコンテナ) の中のプロセスは、自分のホストでの番号を知らず、`nvidia-smi` はホストの番号で答えるので、`NSpid` を数えても当たらない。dev (LXD + `PrivatePIDs`) では、載っている yomitoku・face の `vram_bytes` が `null` だった。そのときの AI サービスのモデルは、大きさ不明 = 1 つずつに戻る (動かなくなりはしない)。whisper は、子を起こす前後の差で番号が分かるので、dev でも見られるはず (下の「コミットと dev」)。ai-worker の側は、モデルを載せる所が系統ごとに散らばっていて、前後の差を取る 1 か所が無い。載せる所を 1 つにするか、名前空間の外から測る (ルーターが機械のプロセスの表を見る) のが続きで、**決めて頼む必要がある**。
- 表に載るのは、AI-Router が使用を取ったモデルだけ。Ollama が自分で持っているモデル (`keep_alive` の残り) は、使われるまで表に無い。そのモデルが VRAM を使っていることは予算の計算に入らない (大きさは `/api/ps` で分かるが、行が無い)。同じ機械の RAG-System が載せるモデルも同じ。余白 512 MB はこの食い違いの一部も吸う。
- 窓のモデルの載せ替えは、窓の持ち主の次の更新で知らせる (最長 `lease_seconds` の間隔)。急ぎの待ちが来てから呼び手が気づくまで、更新の間隔 (呼び手が決める、20 秒ごとを想定) の分は遅れる。
- 埋め込み (常駐のモデルとして予算から引く) は R4。表には `declare_model(…, resident)` があり、埋め込みの行を足すときに使う。
- RAG-System 側の呼び手 (インデックスを窓に載せ替える) は C2。いまの AI-Router の窓には、呼び手がまだ無い。
- AI-Router の dev への反映は R7 まで行わない。

## コミットと dev

- `5c700452` (本体)・`52846a41` (whisper の `vram_bytes` の番号の見つけ方)。どちらも main に push 済み。RAG-System のバックエンドの `fs` と `rag-core` を変えたので、dev の release を `52846a41` の `git archive` (他のセッションの書きかけを避けるため clean-src) から作り直した (`fs`・`rag_index_worker`・`whisper_service`)。`rag-backend`・`rag-index-worker`・`rag-whisper` を入れ直し、`/api/fs/system/version` が `52846a41`・`dirty: false`。スキーマは変えていない。AI-Router は dev に入れていない (R7 まで)。
- dev (GPU つきの LXD) で確かめたこと: whisper を `/api/ai/load` で載せると `vram_bytes` が `1967128576` (= 1876 MiB、`nvidia-smi` のホストの番号の行と同じ)、`/api/ai/unload` のあとは `null`。ai-worker は、載っている yomitoku・face の `vram_bytes` が `null` (上の「残したこと」)。ai-worker の Python は作業ツリー (`/opt/rag-system` はホストの作業ツリーの bind) から動くので、再起動した系統から `vram_bytes` の欄が出る。
- 作業ツリーの別の列の書きかけ (`src/ai_chat/*` など) は触っていない。

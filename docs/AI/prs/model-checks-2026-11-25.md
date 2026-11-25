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
| llm-wire: `LlmClient::loaded_window` (読み込まれたモデルの `/props` の窓。足しただけで、既存のものは変えていない。RAG-System にも出る crate) | `llm-wire/src/llm.rs` |
| 文書 | `docs/api/admin-api.md` (§6.1.1)、`docs/ai-router.md` (API の一覧・`router.db` の形) |

## 決めたこと

- **申告でなく、呼んで確かめる。** `/props` のテンプレートに `enable_thinking` の文字があっても、効くとは限らない。送り方 (`thinking_wire`) は種類の候補を全部、オンとオフで試し、オンで考えてオフで考えない最初のものを使う。
- **考えが本文に `<think>` で混じるのも見分ける。** AI-Router は本文から考えを分けないので、混じっていれば画面で注意を出す (llama-server の `--reasoning-format`)。
- **保存した行だけを試す。** 試すとモデルを読み込むので、行のスロットと GPU グループの順番待ちを通す。保存前の行・URL やモデル名を変えたままの行は「保存してから試せます」。
- **保存はモデルごと (種類・URL・モデル名)。** 行の id は付け替えられ、同じモデルの行は同じ結果を使う。鍵は持たない。試した部分だけ上書きする。
- **読む順は「行 → 試した結果 → サーバーの申告」。** 管理者が書いた値が一番強いのは今のまま。試した結果は呼び出しにも効くので、llama.cpp のルーターモードで読み込まれていないモデルにも、最初の呼び出しから Thinking のオン・オフを送れる (model-facts-from-backend-2026-11-22.md で残っていた穴)。
- **画像は 2 色で確かめる。** 赤と青の画像を別々に聞き、両方を正しく、それぞれ 1 色だけ答えたら「読める」。1 つだけなら当てずっぽうでも当たる。色の名前は英語は単語として (「shared」の中の red は数えない)、日本語・中国語 (赤・红・あか、青・蓝・あお など) は含むかで見る。
- **Thinking の問いは、段を踏む問題にする。** 「2+3」のように簡単だと、必要なときだけ考えるモデル (Anthropic の adaptive など) が考えず、「考えない」と誤って保存する。
- **試す呼び出しの `max_tokens` は 4096。** 最初の部分で止めるので使い切りはしない。Anthropic の考えの予算は `max_tokens` 未満に削られ、1024 未満だと API に断られて「断られた」と誤って記録するため。
- **`always` には送り方を保存しない。** どの送り方でも考えを止められなかったので、どれかを選ぶ根拠が無い (選ぶと、出せる深さが変わる)。送り方はサーバーの申告か種類の先頭のまま。
- **窓は、読み込んだあとのサーバーの値。** 窓は短い呼び出しでは確かめられないので、読み込んだ状態で、読み込まれたモデル自身の `/props` を先に読む (`LlmClient::loaded_window`、llm-wire に足した。ルーターモードでは `/props?model=`)。一覧が言う窓 (`meta.n_ctx`・起動引数) より、動いているスロットの値を取る。`/props` の無いサーバーは、呼び出しと同じ読み方の値。Ollama の窓は AI-Router が決めて送る `num_ctx` なので、保存して見せるだけで呼び出しには使わない。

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
- 見直し (同じ日) で直したもの: 画像の判定 (部分一致で「shared」を赤と読む・「红色」を読めない)、簡単すぎる Thinking の問い、Anthropic の予算が `max_tokens` を下回る、`always` に送り方を保存していた、窓が一覧の値を先に読んでいた (模擬の一覧に `meta.n_ctx: 4096` を足し、読み込んだ `/props` の 16384 を取ることを試験で見る)、画面で別の部分を試すと前の結果が消えていた (最後の答えの `checked` を持つ)。
- `e2e/layout.mjs`: 試した結果のある 2 つのモデル (Ollama・Anthropic) を模擬に足し、そのペインをデスクトップ幅と 390px 幅で開いて、横にあふれないことを見た。
- 実物の llama.cpp ルーター・Strata・Anthropic では、まだ試していない。
- 押すたびにモデルを読み込み、試すために読み込んだものは下ろす (3 つ押せば 3 回読み込む)。公開の API の行は押すたびに課金される。Ollama の行には画像の欄が無いので、画像のボタンも無い。保存した結果を消す道は無い (行の欄に書けば、そちらが勝つ)。

## dev (`ai-router-dev`) への配備 (2026-11-25)

利用者の指示 (「じゃあ新しくして」) で配備した。対象は main の `15298e3` と、下の修正。

- 配備の前は、動いていた `ai_router` と管理画面が 15:26 のビルド (`8e2761a`、disable-switches-2026-11-25.md の配備) のままで、今日のそのあとの 4 つのコミットは入っていなかった (`/opt/ai-router` はホストのリポジトリのマウントなので、ソースだけが新しかった)。
- コンテナの中で、`setup/container/60-builds.sh` の dev の手順と同じに (ビルド用の利用者 `ai-dev-build`) `ai_router`・`ai_router_image` と管理画面をビルドし直した。`./ai-router-setup.sh --dev` は使っていない (readable-row-ids-2026-11-24.md の配備と同じ理由)。
- `router.db` を SQLite のバックアップ API でコンテナの `/root/router.db.before-model-checks-2026-11-25` に写した。`ai-router` を止めて `docs/ai-router.md` の 1 文 (`CREATE TABLE model_checks …`) を流し、管理画面を差し替えて起動した。トークン 15・行 27・束 3 はそのまま。**作り直していない。** 起動のログにスキーマの食い違いは無く、`/healthz` は `{"status":"ok","version":"0.7.1"}`。
- 一時の管理トークン (`check-models-20261125`・`check-models-20261125b`) で実物の llama.cpp ルーターのモデルを試し、すぐ取り消した:

| 行 | Thinking | 画像入力 | コンテキスト長 |
| --- | --- | --- | --- |
| `lfm3-vl-2b` (`100.123.138.72:8081`、ルーターモード) | 切り替え可 (送り方 `reasoning_effort`。4 つの送り方どれもオンで考えオフで考えない。7 秒) | 読めた (答え `Red / Blue`。3 秒) | 32,768 |
| `jevk5-4b` (`100.123.138.72:8080`、ルーターモード) | 切り替え可 (送り方 `reasoning_effort`。10 秒) | 読めない (`image input is not supported … mmproj`) | 262,144 |

- **実物で見つけて直した誤り:** llama.cpp は画像を読めないモデル (mmproj が無い) への画像を **HTTP 500** で断る。4xx だけを「断られた」と見ていたので、`jevk5-4b` の画像は `check_failed` になった。500 でも、本文が画像を受け付けないと言う (`mmproj`・`image … not supported` など) ものは「読めない」とした (`refuses_images`)。模擬の llama-server も実物と同じ 500 と文で断るようにし、ルーターだけをビルドし直して再起動したあと、`jevk5-4b` の画像が「読めない」と保存されることを確かめた。再起動のあとも、前に試した結果は `status[].checked` に残っていた。
- 試した結果は dev の `model_checks` に残してある (この 2 つの行は、行の欄が空のところを、試した結果で読む)。Strata・Anthropic の行は試していない。

## dev の全モデルを試した (2026-11-25)

利用者の指示 (「すべてのバックエンド、全てのモデルに対してテストを行って、適切な値を設定して」) で、dev の表の LLM の行 14 本すべてに、Thinking・画像入力・コンテキスト長を試した (一時の管理トークンで 1 本ずつ。トークンは取り消した)。LLM でない行 13 本 (Whisper・OCR・顔・CLIP・TTS・分離・埋め込み・生成系・対話) には、これらの欄が無い。

| 行 | サーバー | Thinking (送り方) | 画像入力 | コンテキスト長 |
| --- | --- | --- | --- | --- |
| `qwen3.8-flash-next` | Strata `:8080` | 切り替え可 (`disabled`) | 読める | **試して分からず → 行に 32,768 を書いた** (下) |
| `gemma4-12b` | llama.cpp `:8100` | 切り替え可 (`reasoning_effort`) | 読める | 32,768 |
| `gemma4-e4b` | llama.cpp `:8100` | 切り替え可 (`reasoning_effort`) | 読める | 32,768 |
| `qwen3.8-27b` | llama.cpp P40 `:8080` | 切り替え可 (`reasoning_effort`) | 読める | 16,384 |
| `gemma-4-e4b-p40` | llama.cpp P40 `:8080` | 切り替え可 (`reasoning_effort`) | 読める | 65,536 |
| `jevk5-4b` | llama.cpp P40 `:8080` | 切り替え可 (`reasoning_effort`) | **読めない** (mmproj 無し) | 262,144 |
| `gemma-4-26b-p40` | llama.cpp P40 `:8080` | 切り替え可 (`reasoning_effort`) | 読める | 65,536 |
| `gemma-4-12b-p40` | llama.cpp P40 `:8080` | 切り替え可 (`reasoning_effort`) | 読める | 131,072 |
| `lfm3-vl-2b-p40` | llama.cpp P40 `:8080` | 切り替え可 (`reasoning_effort`) | 読める | 128,000 |
| `gemma-4-e4b` | llama.cpp `:8081` | 切り替え可 (`reasoning_effort`) | 読める | 16,384 |
| `lfm3-vl-2b` | llama.cpp `:8081` | 切り替え可 (`reasoning_effort`) | 読める | 32,768 |
| `bonsai-2-27b` | llama.cpp `:8110` | 切り替え可 (`reasoning_effort`) | 読める | 65,536 |
| `bonsai-2.5-27b` | llama.cpp `:8110` | 切り替え可 (`reasoning_effort`) | 読める | 163,840 |
| `qwen3.8-flash-next-sync-xs` | Strata `:8088` | 切り替え可 (`disabled`) | 読める | 262,144 |

- llama.cpp の行は、4 つの送り方のどれでもオンで考え、オフで考えなかった。Strata の 2 行は `disabled`・`budget_tokens` のどちらでも切り替わった。考えが本文に `<think>` で混じる行は無かった。
- 1 回の試しは数秒〜2 分 (大きいモデルの読み込みを含む)。
- `gemma4-12b` は 1 回目に `HTTP 500 model name=gemma4-12b failed to load` で失敗した。続けて試すと読み込めたので、そのとき GPU が空いていなかったと見ている (同じサーバーのほかのモデルを試した直後)。
- **行に書いてある値で、試した結果と食い違うものは無かった** (`images: true` の 8 行は全部読めた、Strata の `thinking: toggle` と `sync-xs` の `thinking_wire: budget_tokens` は効いた)。なので行の欄は消していない。空の欄は、これから試した結果で読まれる (`qwen3.8-27b`・`bonsai` 2 行・`lfm3-vl-2b-p40`・`qwen3.8-flash-next` の画像入力、全行の窓、OpenAI 互換の行の Thinking と送り方)。
- **`qwen3.8-flash-next` の窓:** 行のモデル名 `qwen3.8-flash-next-gsq-rco-iq3_xxs` が、Strata `:8080` の一覧の名前 `qwen3.8-flash-next-iq3_xxs` (`meta.n_ctx: 32768`、一覧にはこの 1 つだけ) と違う。呼び出しは通る (Strata が名前を問わず自分のモデルで答える) が、一覧の窓を名前で引けないので、試しても窓が分からない (`check_unsaid`)。一覧の 32,768 を、行の `context_length` に書いた (`PUT /admin/endpoints`、前に `router.db` を `/root/router.db.before-flash-next-context-2026-11-25` に写した。鍵のある行 21・行 27・束はそのまま)。モデル名を一覧の名前に直すかは、利用者に聞く。

## Effort (思考の深さ) も試す (2026-11-25)

利用者:「Thinking の Effort は? /v1/models とかに露出してるとは思うんだけど」。それまで `/v1/models` の `thinking_levels` は、行に手で書いた Strata の 2 行にしか出ていなかった (ほかの 12 行は `null`)。

- `part: "effort"` を足した (`EffortCheck`・`model_checks` の `effort_*` の 4 列)。Thinking で見つかった送り方が運べる深さを 1 つずつ付けて段の多い問いを聞き、考えの断片 (ほぼ 1 トークン) を `EFFORT_CAP` (1,500) まで数える。受け付けた深さのうち、いちばん浅いものの量がいちばん深いものの 6 割未満なら、受け付けた深さを選べる深さにする。行の `thinking_levels` が空なら `/v1/models`・`/v1/capabilities`・呼び出しがこれを使う。
- **上限で打ち切ると分からない場合がある。** 受け付けた深さがどれも上限まで考えたときは「変わらない」でなく「分からない」(`capped`) として、選べる深さは出さない。Strata の深さは予算の帯 (low は 2,048 未満、medium は 8,192 未満) なので、1,500 の打ち切りでは差が見えない。
- dev で 14 行を順に試している途中で、会話が切れて止まった (6 行まで)。`gemma4-e4b` (`:8100`、`--reasoning-effort-budget minimal=256,low=1024,…`) は minimal 255・low 1,023・medium 以上 1,500 で、5 段階とも選べる。`qwen3.8-27b`・`gemma-4-e4b-p40`・`jevk5-4b` (P40) はどの深さも 1,500 で `capped`。`qwen3.8-flash-next` (Strata) も `capped`。`gemma4-12b` はまた読み込みに失敗した。

## 画面を 1 つの「自動取得」にまとめた (2026-11-25)

利用者:「UI がごったごた。モデルに対して 1 つの『自動取得』ボタンを設けて、それを押したらそれに基づいて選択項目が設定されるように。押したらボタンの色を変えて日時に取得済みというようにする。もちろんもう一度押すこともできる。手で何かを変更したら、取得済みではない表示にする」。

- 欄ごとの「実際に試す」と結果の表をやめ、モデルのペインの上に 1 つの枠 (`AutoPanel`) を置いた。押すと Thinking → Effort (考えるモデルで、深さを運ぶ送り方のときだけ) → 画像入力 → コンテキスト長 (Ollama は除く) を順に試し、終わったら見つかった値を Thinking・送り方・選べる Effort・画像入力・コンテキスト長の欄に**書く** (`autoTargets`・`autoPatch`)。表の保存は今までどおり「保存」。
- 欄の値が見つかった値のまま (書いた値、または空欄で見つかった値を読む) なら、ボタンが緑の「取得済み」になり「<日時> に取得済み」と出る。どれかを手で変えると「手で変更あり」になり、その欄は「手入力」と「自動取得の値に戻す」になる (`autoStatus`。保存した試しの結果と行を比べるだけで、別の状態は持たない)。もう一度押せる。
- 書く先は画面の下書きで、試しが終わった時点の表に、その行だけを当てる (`onAutoSet`。試しは数分かかるので、押した時点の表に戻さない)。試している間はペインの欄を触れない。
- 詳しい結果 (送り方ごとのオン・オフ、深さごとの量、画像の答え) は折りたたんだ「結果の詳細」に置いた。
- 試験: `autoSettings.test.ts` (試す部分・書く値・空にする欄・取得済み/手で変更あり/未取得)、`panes.test.tsx` (ボタンが 1 つ、保存前は押せない、緑と日時、手で変えると変わる、空欄は見つかった値を読む)。本物の `ai_router` と、`reasoning_effort` で考える量が変わる模擬の llama-server で、ブラウザから押して確かめた: 押すと欄が「切り替え可・reasoning_effort・対応・32768・minimal〜xhigh」になり、ボタンが緑で「…に取得済み」、Effort を 1 つ外すと「手で変更あり」になった。

## dev の Effort の結果 (2026-11-25、全 14 行)

止まった続き (8 行と `gemma4-12b` の 2 回目) を、新しい画面の配備 (`9a08cca`) のあとに流した。

| サーバー | `--reasoning-effort-budget` | 行 | Effort |
| --- | --- | --- | --- |
| `100.119.12.1:8100` | `minimal=256,low=1024,medium=4096,high=-1` | `gemma4-e4b`・`gemma4-12b` | minimal 255・low 1,023・medium 以上 1,500 (上限)。5 段階とも選べる |
| `100.123.138.72:8080` (P40) | なし | 6 行 | どの深さも 1,500 まで考えた (`capped`)。選べる深さは出さない |
| `100.123.138.72:8081` | なし | 2 行 | 同上 |
| `100.119.12.1:8110` | なし | bonsai 2 行 | 同上 |
| Strata `:8080` | (深さを予算の帯で送る) | `qwen3.8-flash-next` | low 1,501・medium・high とも上限 (`capped`)。行に手で書いた low・medium・high のまま |
| Strata `:8088` | (同上) | `qwen3.8-flash-next-sync-xs` | low 1,039・medium 1,501・high 1,502 (下を参照) |

- 上限 (`--reasoning-effort-budget`) の無い llama-server では、`reasoning_effort` はテンプレートに値として渡るだけで、Gemma・LFM・bonsai のテンプレートは読まないと見ている。サーバーにこの引数を付ければ、もう一度「自動取得」を押して選べる深さが入る (サーバーの起動設定は利用者の側)。
- `gemma4-12b` は 3 回目で読み込めた (それまでの 2 回は `failed to load`)。
- **判定の直し:** `sync-xs` は low が 1,039 で止まり、medium・high は上限まで考えた。深い方が上限で切れているので本当の量はもっと多いのに、「浅いものが深いものの 6 割未満」(1,039 / 1,502 = 69%) を満たさず「変わらない」になっていた。いちばん深いものが上限まで考えたときは、いちばん浅いものが上限の 75% (1,125) 以下で止まっていれば「変わる」とした (`STOPPED_BELOW_CAP`)。直したものを dev に入れ、`sync-xs` を試し直した。

## サーバーが申告する深さを読む (2026-11-25、sskrc/ai-router#20)

利用者が Issue #20 に書いた: Bonsai2 の llama-server (dev の `:8110`) は、各モデルが受け付ける `reasoning_effort` の値を `/v1/models` の `reasoning_efforts` (弱い順、思考を切る `none` を含む) と `reasoning_effort_aliases` (読み替え) で返す。モデルを読み込む前でも返る。深さの指定は system プロンプトに 1 文足すだけで、思考の量を強制しない (なので、思考の量を数える `effort` 試験は Bonsai で `capped` になった)。

dev で見ると、`:8110` (bonsai 2 行) は `["none", "minimal", "low", "medium", "high", "xhigh", "max"]` と読み替え `{"minimal": "low", "high": "xhigh", "max": "xhigh"}`、`:8100` (gemma4 2 行) も `["none", "minimal", "low", "medium", "high"]` (読み替え無し) を返す。P40 (`:8080`・`:8081`) は返さない。

| 何 | どこ |
| --- | --- |
| 一覧の `reasoning_efforts`・`reasoning_effort_aliases` を読む (`ListedEfforts`: `none` の有無、各段が何として読まれるか、テンプレートが区別する段 = 読み替えのキーでない段)。`ModelFacts::efforts` に載せる。`none` があれば `toggle`、送り方は `reasoning_effort` (`/props` のテンプレートより先) | `llm-wire/src/model_list.rs`・`llm.rs` (足しただけ。RAG-System はこれらの型を組み立てていないことを確かめた) |
| 行が選べる深さを持たないとき、申告の段階を選べる深さにする (`abilities_of`)。読む順は 行 → 試した結果 → サーバーの申告 のまま | `llm-wire/src/llm.rs` |
| `effort` の試しは、申告があれば呼ばずにそれを使う (`EffortCheck::declared`。読み込まず、順番も取らない)。各段に `declared`・`read_as` | `router/src/model_checks.rs`・`model_checks/trial.rs` |
| `status[].server` に `thinking_levels`・`thinking_aliases` | `router/src/admin.rs`・`row_facts.rs` (`listed_efforts`) |
| 画面: 選べる Effort は 行 → 自動取得 → サーバーの申告。読み替えられる段に「(= xhigh)」。結果の詳細に「サーバーの申告」と「high → xhigh」 | `apps/ai-router-admin/src/` |

- Issue の 3 つの案: (1) 申告を選べる深さの初期値にする → 行が空なら申告を使う (読み込み前でも)。(2) 読み替えを区別するか外す → **選べる深さからは外し**、画面のチェック欄には「(= xhigh)」と並べる (手で選ぶことはできる)。(3) `none` があれば `toggle` → そうした。
- Issue の「今の AI-Router は `/props` の `chat_template_caps.reasoning_effort_levels` から深さを取る」は、AI-Router のコードには無かった (読んでいない)。
- AI-Router の送り方 `reasoning_effort` はトップレベルの `reasoning_effort` を送るので、Issue の注意 (`"reasoning": {"effort"}` の形は無視される) には当たらない。

## サーバーの今の申告を、保存した深さより先に読む (2026-11-25)

利用者:「サーバーの今の申告優先する」。それまでの読む順 (行 → 試した結果 → サーバーの申告) だと、自動取得で申告を保存したあとにサーバー側の申告 (Bonsai の `models.ini` など) を変えても、もう一度押すまで古い深さが使われた。

- 選べる深さだけ、サーバーが今申告していれば、試した結果より先に申告を読む (`Checks::fill_beside`: 巡回が聞いたサーバーの言葉の横で当てはめ、申告があれば試した深さを当てない)。`/v1/models`・`/v1/capabilities` (`Heard::abilities`)・呼び出しとベンチマーク (`Heard::call_row`) が同じ読み方。行に手で書いた深さが一番強いのは今のまま。申告が無くなれば、試した結果に戻る。
- 画面: 選べる Effort は 行 → サーバーの今の申告 → 自動取得。自動取得は、申告のあるサーバーでは選べる深さを欄に**書かず**空にする (書くと行の値になり、申告の変更に付いていかないため)。空なら「取得済み」のまま。
- 試験: 古い深さを保存したうえで巡回が申告を聞くと、`/v1/models` が申告の段階を出す (`a_server_that_lists_its_depths_is_taken_at_its_word`)、`fill_beside`、`autoTargets`・`autoStatus` (申告があれば空にする、手で書くと「手で変更あり」)。

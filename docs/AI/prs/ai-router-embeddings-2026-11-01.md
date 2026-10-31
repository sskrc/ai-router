# AI-Router の埋め込み (段 R4、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/open/ai-router-2026-11-01.md) の R4。設計は §9 (埋め込み)・§3 の規則 5 (常駐)。調査は [ai-router-current-state-2026-11-01.md](../research/open/ai-router-current-state-2026-11-01.md) の §6。前の段は [ai-router-arbiter-windows-2026-11-01.md](ai-router-arbiter-windows-2026-11-01.md) (R3)。利用者向けの文書は [docs/ai-router.md](../../ai-router.md)。

## 何が起きていたか

埋め込みサーバー (`rag-llama-embedding`、llama-server の `--embedding --parallel 1`) は、エンドポイントの表の外にあり、順番待ちにも入っていなかった。枠が 1 つで、届いた順にしか処理しない。インデックスが 1 回に何千件も送ると、検索の 1 件の問い合わせが、その全部の後ろに並ぶ。09-24 に、インデックス側が 16 件ずつに切って和らげただけで、列の順を決める所は無かった。AI-Router には、埋め込みを出す口もなかった。

このホストで、256 件 (1 件が約 1,000 字) の大きな呼び出しの途中に問い合わせを 1 件、llama-server に直接送ると、10.66 秒かかった。

## 変えたもの

### 一覧とセットアップ

| 何 | どこ |
| --- | --- |
| 系統 `embedding` (`Family::Embedding`) と、動かすプログラム `llama-server` (`Runtime::LlamaServer`)。`embedding` のサービスを一覧に足した (ユニット `rag-llama-embedding`、ポート 6900)。バックエンドと一緒に入るので `install` は無い。そのため既定の表には行が出ず、`installed_ai_services` にも出ない。一覧の試験は、「動かすプログラムがあれば unit・install・port がある」を、llama-server だけ「unit と port で install が無い」にした | `deploy/ai-services.json`・`core/src/ai_services.rs` |
| ポートは一覧の 1 か所。セットアップの `LLAMA_CPP_EMBEDDING_SERVER_PORT` の既定を `$(ai_service_port embedding)` にした (番人の「一覧のポートをセットアップに書かない」を通す。値は 6900 のまま)。ユニットの起動の引数・環境変数・`embedding_native.rs` は変えていない | `setup/host/10-settings.sh`・`docs/settings-reference.toml` |
| `start_app_units` が `$3 != "-"` で「ユニットのある AI サービス」を選んでいたのを、`ai-worker` と `whisper` の runtime で選ぶようにした。そのままだと `embedding` のユニットを、入れる設定が無い (= 入れない) サービスとして `disable --now` していた | `setup/container/95-units.sh` |
| `guard_owner_unit` の `embedding` の特別扱いを消した (一覧がユニットを持つ) | `setup/container/90-loopback-guard.sh` |
| 設定画面・死活: `Family::Embedding` の行は、RAG-System の死活では `/health` で調べる。ダッシュボードのベンチマークは測らない。画面の系統ごとの絵は `Binary` | `src/services/liveness.rs`・`src/benchmarks/heavy.rs`・`serviceIcons.ts`・`settings.generated.ts` |

### `rag-core`

| 何 | どこ |
| --- | --- |
| 埋め込みサーバーを呼ぶ部品。`POST {url}/v1/embeddings` を、L2 正規化 (`embd_normalize: 2`) と float で頼み、`data[]` を `index` の順に直し、件数・次元・有限の数を確かめる。サーバーが文を断った (400・413・422) か、失敗かを分ける。`/health` の死活 (公開 API の行は `GET /models`・`embd_normalize` を送らない)。読みは上限つき | `core/src/embedding_server.rs` (新規)・`core/src/http.rs` (上限つきの読みの一覧) |
| 行の枠の列 `LlmSlots` に、クラスを足した (`acquire_for`: 名前・同時数・利用者・クラス)。クラスが先、同じクラスの中は今までどおり利用者が順に回る。チャットは全部 `Interactive` なので、順は変わらない | `core/src/llm_slots.rs` |
| 常駐のモデル (`declare_model(…, resident)`) の使用は、別のモデルが待っていても、その後ろに並ばない。常駐のモデルは、待っているモデルが要るものを何も持たないため。`forget_resident`: 表から外れた常駐のモデルを、使われていなければ順番待ちからも外す | `core/src/arbiter/models.rs` |
| `embedding` の行が持てる欄は `model` と `max_parallel`。ベンチマークは測らず、`can_unload` は偽。同じグループの別のサービスを許す (`ServiceTraits::needs_group_alone`: 今まで `!can_unload` だった「グループを独りで持つ」を、埋め込みだけ外した) | `core/src/ai_backends.rs`・`core/src/config.rs` |

### AI-Router (`router/`)

| 何 | どこ |
| --- | --- |
| `POST /v1/embeddings`: 方針の `services` に `embedding`・トークン・クラス・窓・同時実行の数 (チャットと同じ)。`model` は行の id か行の `model` の名前。件数の多い要求は 16 件ずつに切って、1 バッチごとに、サーバー (行の URL) の枠を `LlmSlots::acquire_for` で取り直す。ベクトルは `f32` のまま書き、`encoding_format: base64` も返す。応答の `model` は、行の `model`、なければサーバーの言った名前、なければ行の id | `router/src/embeddings.rs` (新規) |
| 常駐: 行を常駐として順番待ちに宣言し、大きさを設定の `[arbiter] embedding_mb` (既定 1024) にする。要求のたびと窓を出すときと、10 秒ごとの巡回が宣言する。表から外れた行は、巡回が順番待ちから外す。巡回は、埋め込みの行に `vram_bytes` を聞かない | `router/src/embeddings.rs`・`router/src/vram.rs`・`router/src/config.rs`・`router/src/window_api.rs` |
| 死活: 埋め込みの行は `/health` で調べる | `router/src/liveness.rs` |
| `service` の種類 `embedding` の行を方針が通す。`capabilities` の行に `model` | `router/src/policy.rs`・`router/src/capabilities.rs` |

## 判断

- **待ち列は `LlmSlots` にクラスを足して共有した。** 「クラスが先、トークンが順に回る」は、チャットの行の枠 (A3) がもう持っている順の規則で、足りないのはクラスだけだった。別の列を書くと、列の規則が 2 つになる。チャットは `Interactive` だけなので、順は変わらない (既存の試験は変えずに通る)。
- **1 バッチごとに枠を取り直す。** 1 つの要求が枠を持ち続けると、割り込みの切れ目が無い。取り直す所が、方針の言う「件の切れ目」。1 つの要求は、同時に 1 バッチだけを列に出す (次のバッチは、前のが終わってから並ぶ)。
- **常駐の使用は待たされない。** 規則 3 のままだと、別のモデルが載るのを待っているあいだ、埋め込み (載っていて、下ろされず、待っているモデルの邪魔もしない) が、そのモデルの後ろに並んでしまう。検索の問い合わせが、チャットのモデルの載せ替えを待つのは誤り。
- **常駐の大きさは設定にした。** llama-server は、自分が使う VRAM を答えない。測る道を 2 つ見て採らなかった。(1) `nvidia-smi` のプロセス別の使用量は、プロセス名前空間 (`PrivatePIDs`・LXD) の中の番号と合わない (R3 の ai-worker と同じ)。(2) 起動の前後の差は、AI-Router が起動するより前から動いているサーバーには取れない。数は設定 `embedding_mb` で、既定は 1024 MiB。このホストで測った値は、BGE-M3 Q8_0 (`-c 8192 -b 8192 -ub 8192`・全層 GPU) で 732〜746 MiB (`nvidia-smi --query-compute-apps`)。少し多めにして安全側にした。CPU で動かすなら 0。サイズが分からない行を常駐にすると、そのグループが 1 つずつ載せる形に戻る (`room_by_size` は全部の行の大きさを要る) ので、サイズなしの宣言はしない。
- **`embedding` は、runtime を足して一覧に載せた。** runtime が無い (別の機械のエンジン) として載せると、ポートを一覧に書けない。ポートを一覧に書く、という方針の言葉に従った。代わりに、セットアップが「runtime があれば入れる設定がある」と見ていた所を 3 か所直した (上の表)。AI ゲートウェイは、埋め込みを素通しにしない (AI-Router が前に立つので)。
- **`dimensions` は断る。** BGE-M3 は次元が 1 つで、切った写しは別のモデルのベクトルとして扱えない。
- **空の文字列は断る。** OpenAI の API と同じ。呼び手が空の本文をどう扱うかは、呼び手が決める。
- **行の `model` を応答に入れる。** サーバーが言うモデルの名前は、読み込んだファイルの名前になることがある (`bge-m3-q8_0.gguf` など)。RAG-System が「インデックスのモデルの名前と照合する」(§9) には、運用者が書いた安定した名前が要る。行に `model` が無いときだけ、サーバーの言った名前を使う。

## 試験

- `cargo test -p ai-router` 115 件が通る (R4 の前は 100 件)。新規 15 件:
  - `embeddings` 12 件: 答えの形と `model` の 3 通り (行の model・サーバーの言った model・行の id)・usage・ヘッダ。base64 が `f32` のバイト列。40 件が 16・16・8 で届き、答えが順どおり。**64 件の `user_job` の要求の途中に来た `interactive` が、次のバッチで走る** (サーバーが見た順が `a0`・`query7`・`a16`・`a32`・`a48`)。同じクラスで、3 件待つトークンと 1 件のトークンが順に回る (`h0`・`b1`・`a1`・`a2`・`a3`)。常駐が宣言され、使用が返り、ほかのモデルが入れ替わっても下ろされない (下ろしたのは `ollama/gemma4` だけ)。サイズが予算から引かれる (1 GB なら 6 + 5.5 GB が並ばず、0 なら並ぶ)。`batch` が窓なしで 429・窓の下では通り、窓の使用だけが数えられる。形の誤り 11 通りのコード・サーバーの 400 (`input_rejected`)・500 (`upstream_error`、サーバーの言葉は出さない)・死活 (`model_down`)。モデル名で行を探し、落ちた行を避ける。`capabilities`。
  - `vram` 2 件: 埋め込みの行の宣言と取り下げ (使用中は残る)・サイズを聞かない。`liveness` 1 件: `/health` の 200 と 503。`config` に `embedding_mb`。
- `cargo test -p rag-core --lib` 516 件が通り、前から落ちる `converter_sandbox::a_directory_holding_the_converters_own_program_is_not_covered` (このホストに mount namespace が無い) だけ落ちる。新規: `embedding_server` 4・`llm_slots` にクラス 1・`arbiter` に常駐が待たされない・取り下げの 2・`ai_backends` に 1・`setup_script` の一覧の試験にポートの出どころ (既定の URL・守りのポート)。
- `cargo test -p fs --lib` 1650 件が通り、前から落ちる 3 件 (`a_job_reserves_the_disk_until_its_work_is_over`・`pdftotext_and_soffice…`・`a_child_cannot_read_the_workers_environment`) だけ落ちる。
- `cargo clippy --workspace --all-targets -- -D warnings`: 前からの `subtitle_translate.rs` の `await_holding_lock` 1 件だけ。
- 画面: `tsc -p tsconfig.app.json --noEmit` 0 件・`Config` の vitest 39 件。生成した型 (`settings.generated.ts`) を作り直した。
- `scripts/check-settings-registry.sh`・`check-doc-links.py` は通る。`./async-setup.sh settings --toml` は `docs/settings-reference.toml` と同じ。
- **実機** (このホストの RTX 2060、`native-stack` の llama-server cuda13.2 と BGE-M3 Q8_0 を、ユニットと同じ引数でポート 6905 に起動し、その前に `ai_router serve`、使い捨ての DB):
  - `capabilities` に `embedding` が `up` で、`model: bge-m3` つきで出る。
  - 40 件の要求が 0.36 秒・1024 次元・L2 ノルム 1.0・usage 920 トークンで、llama-server へ直接送った同じ 40 件と、最小の cos が 1.0。`encoding_format: base64` を `float` と同じ値に戻せる。`model` を `bge-m3` と書いても行が見つかる。
  - **256 件 (約 1,000 字ずつ) の `user_job` の要求の途中に来た問い合わせ 1 件が、AI-Router 経由で 0.43 秒** (大きな要求は 12.80 秒)。llama-server へ直接なら 10.66 秒 (同じ大きな呼び出しが 11.62 秒)。
  - 窓なしの `batch` は `429 window_required`。窓 (`{"work": {"row": "bge"}}`) を取ると `/admin/arbiter` に、埋め込みが `resident: true`・`size: 1073741824`・使用 1 で出て、窓を返すと使用 0。
  - llama-server の使用量は、`nvidia-smi` で 732〜746 MiB。

## 残したこと・できていないこと

- RAG-System の呼び手 (インデックスと検索を `POST /v1/embeddings` に載せ替え、モデルの名前と次元を記録して照合する) は C2。いまの RAG-System は、これまでどおり `LLAMA_CPP_EMBEDDING_SERVER_URL` へ直接話す。ユニットの引数・環境変数・`embedding_native.rs` は変えていない。
- RAG-System の設定画面の「サービス」の選択肢に、`embedding` が出る (一覧から作るため。ラベルは翻訳が無いので `embedding` のまま)。行を足しても RAG-System は使わず、死活の表示だけが変わる。翻訳 (`translation.json`) は、F5 が書き換え中のため触らなかった。
- 埋め込みのモデルは、グループに 1 つとして数える (鍵が `(グループ, embedding, "")` のため)。同じグループに埋め込みサーバーを 2 つ置くと 1 つとして数える。
- 順番待ちの画面 (`/admin/arbiter`) では、埋め込みの `model` が空の名前で出る (whisper と同じ。鍵に Ollama のようなモデル名が無い)。
- 公開 API の行 (OpenAI の埋め込み) は、呼び出しの形を試験で確かめただけで、本物には当てていない。
- ai-worker の Python の試験は、このホストの venv が無いので流していない。一覧で ai-worker の runtime の行は変えていない (モードとポートは同じ)。
- AI-Router の dev への反映は R7 まで行わない。

## コミットと dev

- `c4a8270b` (本体)。main に push 済み。`fs` と `rag-core` を変えたので、dev の release を `c4a8270b` の `git archive` (他のセッションの書きかけを避けるため、別名の `clean-src-r4`) から作り直した (`cargo build --release --locked -p fs -p rag-core --bins`、`ai-router` は作っていない)。`rag-backend`・`rag-index-worker`・`rag-whisper` を入れ直し、`/api/fs/system/version` が `c4a8270b`・`dirty: false`、`rag-llama-embedding` を含む 4 つが `active`。スキーマは変えていない。AI-Router は dev に入れていない (R7 まで)。
- dev の `rag-llama-embedding` (ユニットの引数・ポートは変えていない) は、この段の前後で同じに動く。

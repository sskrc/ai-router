# 埋め込みの常駐の調査

> 2026-11-15: この調査から出た修正 (方針 [embedding-not-resident-2026-11-15.md](../../plan/done/embedding-not-resident-2026-11-15.md) の E1〜E7) は全部入ったので、`done/` に移した。

利用者の依頼 (原文): 「AI-Router において embedding が常駐として扱われているがあまり良くないのでやめてほしい。ほかのものと同列に」。
この文書は**事実だけ**で、直し方は [方針](../../plan/done/embedding-not-resident-2026-11-15.md) に書く。2026-11-15。
読んだコードは `~/Desktop/ai-router` の `main` (HEAD `98c5f4d`)。未追跡の `docs/NewBackends/` は読んでいない。呼ぶ側は `~/Desktop/RAG-System-2` と `~/Desktop/ai-chat` を**読むだけ**。実機は `lxc exec ai-router-dev` で**読むだけ** (サービスの停止・再起動・起動はしていない)。

## 1. 埋め込みが「常駐」として現れる所 (全部)

「常駐」は 2 つの層に分かれる。(a) 順番待ちの表 (arbiter) の中の約束 (下ろさない・予算から引く・待たせない)。(b) 実際のプロセス (`ai-embedding.service` が `llama-server` を起動時から動かし続ける)。

### 1.1 arbiter の表 (`apps/backend-rs/core/src/arbiter/models.rs`)

| 場所 | 中身 |
| --- | --- |
| 先頭の規則 5 (24〜27 行) | 「常駐のモデル (埋め込みサーバー) は下ろさない。規則 4 の数に入れない。大きさはグループの予算から引く。使うのは何も持たないので待たない」 |
| `ModelSnapshot.resident` (88 行) | 管理画面に出す欄。`Row.resident` (112 行) の写し |
| `ModelGroup::yield_requested` (202〜206 行) | 常駐のモデルの使いには「譲れ」を言わない (`!resident && …`) |
| `ModelGroup::step` (210〜216 行) | 規則 3 (自分より前に並ぶ別モデルの待ちがあれば待つ) を、常駐のモデルには**適用しない**。コメント: 「検索の埋め込みがモデルの載せ替えを待たないため」 |
| `room_for` (246〜247 行) | 規則 2 (使っていないモデルを下ろす候補) から常駐を除く |
| `room_by_size` (271 行) | `kept` (常駐の大きさの合計) を予算から先に引く。引いた残りより大きいモデルは「予算に入らない」として 1 つずつの扱いに落とす |
| `declare` (536〜552 行)・`forget_resident` (555〜566 行) | `resident: bool` を表の行に書く。表から外れた行の常駐は、使いが無いときだけ消す |
| `GpuGroups::declare_model` (698 行)・`forget_resident` (706 行) | 公開の口 |
| 試験 | `a_resident_model_stays_and_does_not_count` (944)・`a_resident_model_does_not_queue_behind_a_waiting_model` (965)・`a_resident_model_can_be_forgotten_when_it_is_idle` (992)・`a_resident_model_is_taken_from_the_budget` (1147)・`batch_work_is_asked_to_yield_to_a_more_urgent_model` の中の常駐の枝 (911〜921) |

arbiter の中に、**アイドルの時計で下ろす仕組みは無い**。下ろすのは、別のモデルが部屋を要求したとき (規則 4) だけ。

### 1.2 設定 (`apps/backend-rs/router/src/config.rs`)

- `[arbiter] embedding_mb` (125〜130 行・既定 1024 は 146〜148 行・`embedding_bytes()` 154 行・`Default` 178 行)。コメント: 「サーバーが言わないので、常駐として、予算からこれだけ引く。CPU のサーバーなら 0。表のどの埋め込みの行もこの大きさだと見なす」。`#[serde(deny_unknown_fields)]` なので、欄を消した版に古いファイルを読ませると起動しない。
- 試験 `config.rs` 516〜518、`setup_files.rs` 33・39・98、`core/src/setup_script.rs` 736 は `embedding_mb = 0` を使う。
- 文書の見本 `docs/ai-router.md` 101 行。`ai-router-deploy.toml.example`・`ai-router-dev.toml` には書かれていない。

### 1.3 `/v1/embeddings` の道 (`router/src/embeddings.rs`)

- 先頭の文書 (15〜20 行): 「モデルは常駐。使い (`use_model`) は待たない。画面に使い手を出すためだけにある」「`batch` は窓の下。窓はすぐ出る」
- `declare_resident` (112〜122 行): 表の埋め込みの行 (GPU を使う行。公開 API の行は除く) を `declare_model(key, true, Some(bytes))` で常駐にする。**要求のたびに言い直す** (行を足した直後、巡回より早く守るため)。呼び出しは 213 行。
- バッチごとの `use_key_in` (226〜231 行): 枠 (サーバーの 1 スロットの順番、`engines.acquire_for`) を取ったあとに、窓の下でなければモデルの使いも取る。待ちの上限は `serving.model_wait` (`completion.rs` の `MODEL_WAIT` = 600 秒)。
- `router/src/window_api.rs` 105〜106 行: 埋め込みの行で窓を開くときも `declare_resident` (大きさは `serving.embedding_bytes`)。
- `router/src/completion.rs` 152〜153・191 行 (`Serving.embedding_bytes`)・`router/src/server.rs` 33 行 (設定から入れる)。

### 1.4 大きさの巡回 (`router/src/vram.rs`)

- 先頭の文書 (28〜31 行): 「埋め込みのサーバーは大きさを言わない。常駐として、ファイルの `embedding_mb` を使う」
- `Residents` (100〜116 行): 巡回のたびに表の埋め込みの行を `declare_resident` し、表から消えた行は `forget_resident`。呼び出しは 173・186 行。
- `measure` (143〜145 行): 埋め込みの行は**大きさを聞かない** (`continue`)。ほかの AI サービスには `/api/ai/status` の `vram_bytes` を、Ollama には `/api/ps` の `size_vram` を聞く。
- 試験 `the_embedding_rows_are_resident_and_leave_with_their_rows` (319)・`an_embedding_server_is_not_asked_for_its_size` (349)。

### 1.5 行の性質 (`core/src/ai_backends.rs`・`contract`)

- `ServiceTraits::can_unload` (205〜208 行): `Family::Embedding` は**偽** (Yue2Turbo と並べ、「埋め込みサーバーも載せたまま」)。
- `needs_group_alone` (124〜130 行): `!unloads(row) && family != Embedding`。**埋め込みだけが例外**で、下ろせないのに同じグループに他のモデルを置ける (大きさを予算から引くため)。`config.rs` 441〜443 行の `GroupOfItsOwn` の検査がこれを使う。
- `gpu_group::unload_service` (`core/src/gpu_group.rs` 105 行): `traits.unloads(row)` が偽なら何も送らずに返る。つまり埋め込みの行には、下ろす命令の道が**ある**が、**送られない**。
- `contract/src/ai_services.rs` 49〜51 行: `Family::Embedding` の文書「1 つのモデル、常駐。arbiter は下ろさない」。
- 試験 `an_embedding_row_is_a_resident_one_that_shares_its_group` (`ai_backends.rs` 436 行)。

### 1.6 死活と「up」(`router/src/liveness.rs`・`capabilities.rs`)

- 埋め込みの行の探り (`liveness.rs` 362〜366 行): `EmbeddingServer::probe` = llama-server の `GET /health` (モデルを読んでいる間は 503)。公開 API の行は `GET models`。200 なら `Reach::Up`。`loaded` は埋め込みの行では**入らない** (`ai_service_state` を通るが、`/health` の答えに `loaded` が無い)。
- `/v1/capabilities` の行の `state` は `Health.state` の写し (`capabilities.rs` 37 行)。埋め込みの行は `model` を出す (63 行)。`loaded` は出ない。
- `liveness.rs` の `Health.resident` (48 行) は **Ollama の `/api/ps` に載るモデル名の一覧**で、埋め込みの常駐とは**別の話** (名前が同じだけ)。
- 今の「up」は「サーバーが答える」で、プロセスは常に動いているので、「モデルが載っている」と同じ意味になっている。

### 1.7 管理画面と型

- `apps/ai-router-admin/src/screens/arbiter/ArbiterScreen.tsx` 47〜49 行: `model.resident` なら「常駐」のチップ、そうでなければ「使用中」か「アイドル Ns」。
- 訳 `locales/ja.json`・`en.json` の `admin.arbiter.resident` (214 行)。`locales.test.ts` は鍵の一致を見る。
- `apps/ai-types/src/arbiter.generated.ts` 13 行 (`ModelSnapshot` から生成)。`ai-router-sdk-ts`・`chat-ui`・`example-minimal-chat` に `resident` は無い。
- 管理画面の設定の画面に `embedding_mb` の欄は無い (ファイルの設定だけ)。

### 1.8 セットアップと配備

- `deploy/ai-services.json` の `embedding` の行 (`runtime: llama-server`・`unit: ai-embedding`・`port: 6900`・`install` 無し)。`$comment` に「ユニット ai-embedding はバックエンドと一緒に入り、設定は無く、既定の表にも載らない」。
- `setup/container/95-units.sh` 61〜80 行の `ai-embedding.service`: `ExecStart=llama-native-launcher --host … --port 6900 --embedding --pooling cls --no-ui --parallel 1 -m <bge-m3-q8_0.gguf> -c 8192 -b 8192 -ub 8192 -t 4 --threads-batch 4 -ngl 999`・`ExecStartPre=+ nft …`・`ExecStartPost` が `/v1/models` を最大 300 秒、1 秒おきに待つ・`Restart=always`・`WantedBy=multi-user.target`。**ユニットは起動時に上がり、自分で止まらない**。
- `setup/lib/ai-services.sh` の `app_units` (98 行)=`ai-convert.socket ai-embedding ai-router`。`ai_router_default_endpoints` (104〜135 行) は `install` の無い `embedding` だけを**常に**表に入れ、`model: bge-m3` と `api_key` (`AI_ROUTER_EMBEDDING_KEY`) を付ける。
- `setup/container/92-ai-router.sh` 209 行: `ai-router.service` は `After=ai-embedding.service`。242〜248 行: 最初の表に鍵を渡す。
- `setup/container/40-env-files.sh` 72〜93 行: `embedding.env` (`LLAMA_API_KEY` = `LLAMA_CPP_EMBEDDING_SERVER_API_KEY`・`AI_EMBEDDING_NATIVE_*`)。`setup/host/10-settings.sh` 85〜104 行が設定の表 (モデル・スレッド 4・コンテキスト 8192・バッチ 8192・ubatch 8192・GPU 層 999・鍵の自動生成 `!secret:36`)。`docs/setup.md` 145 行: 「自動で作る秘密は 1 つで、埋め込みサーバーの鍵」。
- `setup/container/90-loopback-guard.sh` 155 行: `owner-embedding.nft` (`system.slice/ai-embedding.service` のユニットの待ち受けだけがポート 6900 を持てる)。
- `core/src/bin/llama-native-launcher.rs`: 使える `llama-server` (CUDA→Vulkan→CPU の順で試す) を選んで `exec` する。

### 1.9 文書

| 文書 | 行 | 中身 |
| --- | --- | --- |
| `docs/ai-router.md` | 21 | 「モデルは常駐」 |
| 同 | 98〜101 | `[arbiter] embedding_mb = 1024 # 埋め込みサーバーが、そのグループの VRAM から取る量` |
| 同 | 187〜191 | 埋め込みの行 (`http://127.0.0.1:6900`・持てる欄は `model`・`max_parallel`・鍵) |
| 同 | 521〜564 (特に 547・564) | 「常駐」の段落 (下ろされず予算から引かれる・`embedding_mb`・「このホストで約 740 MiB」・CPU なら 0・「窓はすぐ出ます」・「常駐のモデルは待たされません」) と、「VRAM の予算」の節の最後の箇条書き |
| 同 | 969〜970 | インデックスは窓の下・16 件ずつ。検索は `interactive` |
| `docs/ai-features.md` | 16〜18・27・121・185 | 「常駐の埋め込み」「常駐の埋め込みサーバー (`ai-embedding.service`)」。185 行の「サーバーが失敗したときだけ `llama-embedding` の CLI で作り直します」は、**コードに使う所が無い** (`llama-embedding` を呼ぶのは `native_binaries.rs` の候補の探索と試験だけ。`AI_EMBEDDING_NATIVE_BIN` の設定は残っている) |
| `docs/ai-service-protocols.md` | 54〜 | 「状態・読み込み・下ろす」の節は「ai-worker・whisper と同じ」と書き、埋め込みを含まない |
| `docs/setup.md` | 83・145 | ユニットの表・秘密 |

## 2. ほかのサービスは「使うときだけ載せて下ろす」を今どう実現しているか

arbiter の表は「何が載っているか」を持ち、**載せるのは使う側のプロセス**、**下ろすのは `EndpointEvictor` (持ち主として 1 つ)**。下ろす道は行の系統で分かれる (`gpu_group::evict_model`・`unload_service`)。アイドルで下ろすのは**サービスごとの自前の時計**で、arbiter はそれを知らない。

| サービス | 載せる | 下ろす (arbiter が部屋を空けるとき) | アイドルで下ろす | 大きさの出どころ | 死活の `up` |
| --- | --- | --- | --- | --- | --- |
| ai-worker の 5 つ (yomitoku・face・clip・kokoro・separator) | 最初の要求で遅延 (`/api/ai/load` で前もっても) | `POST /api/ai/unload` | **自前のリーパー**: 30 秒ごとに見て、既定 120 秒使われないモデルを下ろす (`AI_WORKER_MODEL_IDLE_TIMEOUT`)。さらに完全にアイドルが 600 秒続くとプロセスごと再起動 (`AI_WORKER_IDLE_RESTART_SECONDS`)。`main.py` `_model_reaper_loop` | サービスが自分で言う: `/api/ai/status` の `vram_bytes` (モデルを載せる要求の前後で `nvidia-smi --query-compute-apps` の一覧を比べ、増えた 1 つのプロセスを自分とする。`ai_worker_common.VramMeter`) | 答えれば `Up`。`loaded` は別の欄 (載っていなくても `Up`) |
| ai-worker の CLIP のうち文の側 | 同上 | 同上 (**常に勝つ**) | **例外**: 検索の問い合わせを 1 度でも符号化したら (`text_encoded`)、アイドルでは下ろさない。コメント: 「冷たい読み込みを、結果を待つ利用者の前に置かないため」(`clip_worker.py` 249〜262 行)。arbiter の `unload` は勝つ | 同上 | 同上 |
| whisper (Rust の `whisper_service`) | 最初の要求で `whisper-server` の子を遅延起動 | `POST /api/ai/unload` = 子を kill (「プロセスの終わりがメモリの返りの確かな保証」) | **無い**。「下ろす命令が来るまで居続ける」(`whisper_service/mod.rs` 10・202 行) | サービスが自分で言う: 子を起こす前後の `compute_pids` の差から子を知り、`gpu_memory::process_memory` (`mod.rs` 63〜100 行) | 同上 |
| Ollama (LLM の行) | 最初の要求で Ollama が載せる | `keep_alive: 0` を送り、`/api/ps` から消えるのを待つ (`llm-wire/src/ollama.rs` `unload_and_wait`) | **Ollama 本体の `keep_alive`**。AI-Router は要求に `keep_alive` を付けず、セットアップも `OLLAMA_KEEP_ALIVE` を設定しない (`setup/` に無い)。つまり Ollama の既定 (Ollama の知識で、このリポジトリでは読んでいない) | 巡回が `/api/ps` の `size_vram` を読む (`vram.rs` `measure`) | 答えれば `Up`。載っているかは別 (`Health.resident` に Ollama の名前の一覧) |
| llama.cpp の router mode の行 (`openai` の行に `router_mode: true`、L1 で追加) | 最初の要求の自動ロード (`--models-autoload` 既定) | `POST <根>/models/unload` を送り、`GET /models` の `status.value` が載っていない状態になるのを 1 秒おきに最大 30 回見る (`llm-wire/src/openai_compat.rs`) | `--sleep-idle-seconds` (旗は b10087 の `--help` に**ある**。この機械の実機で確認: 後述) | **聞かない** (L1 は大きさを足していない)。ほかの `openai` 行と同じく大きさ不明 = 1 つずつ | `Up` |
| tts-wrapper・triposr・hyperflow (別の機械) | エンジンが決める | 系統ごとの道 (`POST /unload`・`/api/offload`) | エンジンの運用者の自由 | triposr だけ `/status` の `vram_reserved_mb`。ほかは不明 = 1 つずつ | `Up` |
| **埋め込み (ai-embedding)** | **起動時に載せ、止まらない** | **道はあるが送らない** (`unloads` が偽)。arbiter は表の行を消さず、サーバーは載ったまま | **無い** (llama-server の `--sleep-idle-seconds` も付けていない) | **設定の定数** `embedding_mb` (既定 1024。実測は約 740 MiB)。巡回は聞かない | `Up` (プロセスが居れば。モデルは常に載っている) |

事実として、埋め込みが違う点は次の 5 つ。

1. 起動時に載せ、arbiter が下ろさず (規則 5)、アイドルでも下ろさない。ほかのサービスは、arbiter の圧力かサービス自前のアイドルのどちらかで必ず下りる (whisper は圧力だけ)。
2. 大きさが**実測でなく設定の定数**。ほかは自己申告か `/api/ps`。
3. グループの予算から**先に引かれる** (規則 5)。ほかのモデルは予算の中で入るか下ろされるかを競う。
4. 規則 3 (別モデルの待ちの後ろに並ぶ) を**飛び越える**。ほかは並ぶ。
5. `needs_group_alone` の例外として、下ろせないのに他のモデルと同じグループにいる。

arbiter の表は、サービス自前のアイドルの下ろしを**知らない**: 行は「載っている」のまま残り、`measure` は `loaded: false` の行を読み飛ばすだけで消さない (`vram.rs` 157〜159 行)。下ろしてよいモデルの大きさが予算に残り続け、次の要求が部屋を要るときの `evict` は、すでに空のものへの空振りになる。ai-worker で今起きていることで、埋め込みにアイドルを足せば同じになる。

## 3. 埋め込みを使う側の事実

### 3.1 AI-Router の中での呼び出しの形

- 枠: 埋め込みのサーバーは `--parallel 1` (`ai-embedding` のユニット)。AI-Router は手前に行の URL ごとの待ち列 (`engines.acquire_for`) を置き、要求を 16 件 (`BATCH`) ずつに切って 1 バッチごとに枠を取り直す。`interactive` は走っているバッチの終わりに割り込む。
- `X-AI-Priority: batch` は窓 (`X-AI-Window`) が要り、無ければ `429 window_required`。窓は `POST /v1/windows {"work": {"row": "<行の id>"}}` で頼む (`window_api.rs` の `resolve_row`)。窓はモデルの使いを 60 秒の貸しで持つ (`use_model_leased`・batch の組)。最短 3 分 (`min_hold`)・別モデルが待てば最長 20 分 (`max_hold`)。
- 今は常駐なので、窓の取得も、1 バッチごとの使いも**待たない** (`Duration::ZERO` で必ず通る)。
- 要求に `model` を載せて送ることはしない (`embedding_server.rs` 119 行: `{"input", "encoding_format"}` と `embd_normalize: 2` だけ)。サーバーは 1 つのモデルを持つ前提。
- 1 回の呼びの上限 `CALL_TIMEOUT` 300 秒 (`embedding_server.rs`)。呼ぶ側の `RouterClient::embed` は `WORK_TIMEOUT` 600 秒 (`router/client/src/client.rs` 18 行)。

### 3.2 RAG-System (`~/Desktop/RAG-System-2/apps/backend-rs/src`)

- **インデックス**: `services/index_router.rs` の `embed` に、窓の下の `CallOptions` (`batch`) で 16 件ずつ。窓は 20 秒おきに更新、`yield` が来れば手を止める。窓が出なければ待つ (`WindowWork`)。
- **検索の問い合わせ**: `embed_queries` (`index_router.rs` 225〜240 行) が `LeaseClass::Interactive` で、**検索 1 回につき 1 要求** (変種を全部まとめて) 送る (`search/rag.rs` 278 行・835 行)。失敗 (`Unavailable`・`Changed`・`Failed`) のときは検索を**字句だけ**で答える。今の呼びの時間切れは 600 秒なので、数秒の冷たい起動は遅れになるだけで失敗にはならない。
- 記録 (`rag_embedding_record`): ベクトルを作った**モデルの名前と次元**だけを記録し、量子化の違い (Q8_0 と F16) は見ない。呼び方は `capabilities` の行の `model` と `/v1/embeddings` の `model` 名 (行の `model`) と次元。
- `/v1/capabilities` の埋め込みの行の `state` が `down` のとき、呼ばない (`EmbeddingRow::of`)。`up` の中身 (モデルが載っているか) は見ない。
- **ai-chat** (`~/Desktop/ai-chat`): `apps/` に埋め込みの呼び出しは**無い** (`grep` で `embedding`・`/v1/embeddings` の使い手が見つからない。見つかるのは chat-ui の文字列だけ)。影響は無い。

### 3.3 呼ぶ側の見分け

呼ぶ側 (RAG-System) が AI-Router について知っているのは、URL・トークン・`capabilities` の行・`/v1/embeddings` の名前と答えの形だけ。`/v1/engines` の埋め込みの項目は無い (`clip` だけ)。`ModelSnapshot` (管理画面の `/admin/arbiter`) は呼び手には出ない。

## 4. BGE-M3 (Q8_0) の大きさと読み込みの時間 (この機械の dev の実測)

読むだけの実測 (`ai-router-dev`・RTX 2060 12 GB・`journalctl -u ai-embedding`・`nvidia-smi`・`systemctl status`)。

- **ファイル**: `bge-m3-q8_0.gguf` = 634,553,760 バイト (605 MiB)。
- **GPU の量**: `nvidia-smi --query-compute-apps` で、llama-server のプロセスが **736 MiB**。その時点の GPU の使用量の合計は 740〜896 MiB で、ほかのサービス (clip・face・yomitoku など) はアイドルで下りていて、**今 GPU に載っているのはほぼ埋め込みだけ**。設定の既定 `embedding_mb = 1024` より 288 MiB 大きく見積もっている。
- **メモリ (CPU)**: ユニットの `Memory: 1G (peak: 1.6G)`。モデルは GPU に載るが、プロセスの RSS も約 1 GB。
- **起動の内訳** (今の呼び出しの前の起動、`2026-11-15 06:39:57` 〜 `06:40:02`):

  | 時刻 | 出来事 |
  | --- | --- |
  | 06:39:57.86 | ユニットの起動 (`ExecStartPre` の nft を含む) |
  | 06:39:59.32 | `llama-native-launcher` が使う `llama-server` を決めた (**起動から 1.46 秒**: 候補ごとの起動の試験) |
  | 06:39:59.54 | `loading model` (llama-server の `load_model`) |
  | 06:40:01.37 | `model loaded` (**読み込みの 1.83 秒**。CUDA の初期化を含む。ファイルはページキャッシュに載っていた) |
  | 06:40:01.38 | listening |
  | 06:40:02.02 | `ExecStartPost` の 1 秒おきの確認が通り、ユニットが `Started` (**起動から 4.2 秒**。確認の刻みの 1 秒が最大 +1 秒) |

  `llama-server` の読み込みだけなら**約 2.0 秒** (プロセスの起動 0.1 秒 + 1.83 秒)。
- **冷たいディスクから**: `dd iflag=direct` でファイルを読むと 1.18 秒 (540 MB/s)。ページキャッシュに無いときは読み込みがそれだけ延びる見込み (**ここは見込みで、キャッシュを捨てて測り直してはいない**。ほかのセッションに影響するため)。
- **温まっているときの 1 要求**: 短い文 (38〜47 トークン) の 1 件が、ログの時刻の差で約 **11 ms** (`slot release` の間)。冷たい起動の 2〜3 秒は、これの 200 倍ほど。
- **使われ方** (今日の dev、06:40 〜 15:30 の 9 時間): 要求の処理は 16 回で、時刻を秒で丸めると**7 秒分**。120 秒以上あいた隙間が 6 回・600 秒以上が 5 回・30 分以上が 5 回・1 時間以上が 5 回 (つまりほぼ全部が 1 時間以上の空き)。dev は使われ方が少ないので、本番の目安にはならないが、「載せたまま」が 9 時間のうち 99.9% は何も計算していない。

## 5. 読んだが確かめていないこと・読めなかったこと

- **llama.cpp の router mode が埋め込みのモデルを子にできるか**: 同梱の b10087 の `llama-server --help` には、`--models-dir`・`--models-preset`・`--models-max` (既定 4)・`--models-autoload`・`--sleep-idle-seconds` (既定 -1 = 無効) があり (この機械の実機で確認)、`--embedding`・`--pooling {none,mean,cls,last,rank}`・`--parallel` もある。**`--models-memory-margin` は無い** (新しい版の旗で、b10087 には入っていない)。router mode の中で `--embedding --pooling cls` のモデルを動かせるか・`/v1/embeddings` が本文の `model` で振り分けられるか・子の GPU の量が分かるかは、**起動して試していないので不明**。
- 同梱の `llama-server` は 1 つのモデルを 1 つのサーバーで持つ形のときに、`--sleep-idle-seconds` が埋め込みのモデルにも効くか、スリープで GPU の量が戻るか (CUDA のコンテキストの分が残るか) も試していない。
- Ollama で BGE-M3 を動かしたときの量・読み込みの時間・ベクトルの差 (Ollama の既定は F16 で、今の Q8_0 とは量子化が違う) は試していない。Ollama はこの dev に入っているが (`ollama.service` が動いている)、埋め込みのモデルは入れていない。
- `ai-embedding` を AI-Router が起動・停止する道 (systemd の D-Bus)。`ai-router.service` は root・`ReadOnlyPaths=/run`・`CapabilityBoundingSet` に `CAP_SYS_ADMIN` を含み、`RestrictAddressFamilies` に `AF_UNIX` を含む (`systemctl show` で確認)。実際に `systemctl start` が通るかは試していない。
- 一度 router を再起動すると、arbiter の `sizes` (見た大きさ) は**メモリだけ**で消える (DB に持たない)。再起動後は、どのモデルも最初に載るまで大きさ不明で、1 つずつの扱いになる。今は埋め込みだけが設定の定数で、再起動の直後から大きさが分かっている。
- `setup/container/92-ai-router.sh` 193〜195 行のコメント (「router は AI サービスの cgroup を外から読んで量を測る」) は、`vram.rs` の今の実装 (サービスの自己申告) と合っていない。この調査の対象外。
- ai-chat のうち `apps/chat-ui/examples/out/` の生成物は読んでいない。

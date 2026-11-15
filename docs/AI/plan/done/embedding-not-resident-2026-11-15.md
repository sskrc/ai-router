# 埋め込みを常駐にせず、ほかのモデルと同列にする方針

> 2026-11-15: 進捗表の E1〜E7 が全部 ✅ になったので、`done/` に移した。E7 の dev の実機の確かめ (再起動直後の最初の埋め込みが待たずに載ること・`model-sizes.json` が書かれること・WARN が消えること) は、まだしていない (記録 [embedding-not-resident-e7-2026-11-15.md](../../prs/embedding-not-resident-e7-2026-11-15.md))。

利用者の依頼 (原文): 「AI-Router において embedding が常駐として扱われているがあまり良くないのでやめてほしい。ほかのものと同列に」。
事実は [調査](../../research/done/embedding-not-resident-2026-11-15.md) (**根拠はその節番号で指す**)。判断はこの文書。2026-11-15。実装はまだ。

## 0. 決めたことの要約

| 項目 | 決め |
| --- | --- |
| 「同列」の意味 | ほかのモデルと**同じ規則**にする (§1 の 6 つ)。埋め込みだけの規則 (規則 5・`embedding_mb`・`resident`) は**全部消す** |
| 実現の道 | **(D3) whisper と同じ形のサービスにする**: `ai-embedding` を、`llama-server` を子として遅延起動・kill で下ろす Rust のサービス (`embedding_service`) に替える。`/v1/embeddings` はそのまま通し、`/api/ai/{status,load,unload}` の取り決めを足す (§3) |
| 比べた案 | (A) llama-server の router mode・(B) Ollama・(C) ユニットを起こして止める・(D1) `--sleep-idle-seconds` だけ・(D2) ai-worker に埋め込む。**どれも採らない** (§2) |
| アイドル | サービスが自分で下ろす。既定 **600 秒** (`AI_EMBEDDING_MODEL_IDLE_TIMEOUT`)。arbiter の圧力 (別のモデルが部屋を要る) でもすぐ下りる (§4.3) |
| 大きさ | **実測** (サービスが `vram_bytes` を自己申告)。設定の定数 `embedding_mb` は消す。CPU で動かす行は**別のグループ**に置く (§4.4) |
| 冷たい起動 | 検索 (`interactive`) の**最初の 1 件**に約 2 秒 (温かいキャッシュ)・約 3 秒 (冷たいディスクの見込み) が乗る。**先読みの API は足さない**。緩和は、アイドルの長さと arbiter の LRU だけ (§5) |
| 呼ぶ側 | **呼び方は変わらない** (URL・トークン・`/v1/embeddings`・`capabilities`)。変わるのは、最初の 1 件の遅れと、窓が即出ない場合があること (§6)。Release は不要 |
| 段 | E1〜E6 (§7)。★ は E2・E3a・E4 |

## 1. 「同列」の意味

ほかのモデル (ai-worker の 5 つ・whisper・Ollama・llama.cpp の router mode) が従っている規則を、埋め込みにも**同じコード**で当てる。

| # | 規則 | 今の埋め込み (調査 §1・§2) | 直したあと |
| --- | --- | --- | --- |
| R1 | 使うときに載せる (最初の要求で遅延) | 起動時に載る | サービスが最初の `/v1/embeddings` か `/api/ai/load` で載せる |
| R2 | アイドルで下ろす | 下ろさない | サービスの時計で下ろす (§4.3) |
| R3 | 圧力で追い出される (別のモデルが部屋を要るとき、`EndpointEvictor` が下ろす) | 規則 5 で下ろさない・`unloads` が偽で命令も送らない | `POST /api/ai/unload` が送られる。規則 5 は消える |
| R4 | 大きさは実測 (自己申告か `/api/ps`) | 設定の定数 | `/api/ai/status` の `vram_bytes` を `measure` が読む |
| R5 | グループの予算の中で順番を待つ (規則 3・4) | 予算から先に引かれ、規則 3 を飛び越える | ほかのモデルと同じ待ち。`needs_group_alone` の例外も消える |
| R6 | 裏の仕事は窓の下 | 窓は常に即出る | 窓も部屋を要る (`use_model_leased`・最短 3 分・最長 20 分) |

## 2. 実現の道を比べる

比べる点: **完成品の質** (実装の大きさは理由にしない: メモリ `judge-by-end-state-quality`)・冷たい起動・規則の一様さ・呼ぶ側・ベクトルの同一性・運用。

| 案 | 中身 | 規則の一様さ | 冷たい起動 | ベクトル | 主な欠点 |
| --- | --- | --- | --- | --- | --- |
| **D3 (採る)** whisper 型のサービス | `embedding_service` が `llama-server` を子で遅延起動。unload = 子を kill。status の `vram_bytes` を自己申告 | **最も一様**: `/api/ai/*` の取り決め (`ai-service-protocols.md` 54 行) をそのまま使う。`unload_service`・`measure`・`liveness` の既存の枝に乗り、**埋め込みだけの枝が全部消える** | 子の起動 + 読み込み約 2.0 秒 (実測 §4。ランチャーの 1.46 秒の試験は起動のたびにしない) | **同じ** (同じ GGUF・同じエンジン・同じ引数。`model` は行の `bge-m3` のまま) | 1 つの Rust のサービスが増える (whisper の先例があり、共通部を切り出して使い回す: E1) |
| A. llama-server の router mode | `ai-embedding` を router mode にし、埋め込みを 1 つのモデルとして `POST /models/unload` (L1) で下ろす | 中。LLM の行と同じ道だが、**埋め込みの系統に `router_mode` の欄を足し**、大きさを聞く道が**無い** (llama-server は自己申告しない。`measure` に埋め込み専用の枝が残る) | 子の起動 + 読み込み約 2 秒 (router mode の子も同じプロセス起動) | 同じ | **router mode が `--embedding --pooling cls` の子と `/v1/embeddings` の振り分けを持つか未確認** (調査 §5)。要求に `model` を載せる必要。大きさの実測は、AI-Router が読み込みを自分で起こして `nvidia-smi` の差を取る新しい仕掛けになる |
| B. Ollama に移す | 行を Ollama の URL に向け、`keep_alive`・`/api/ps` を使う | 高 (LLM と同じ道) | Ollama のランナー起動 + 読み込み (未計測) | **変わる** (Ollama の BGE-M3 は F16。記録は名前と次元だけなので「互換」に見えるが、混ざった索引になる。別の名前にすれば全再インデックス) | Ollama は任意の導入 (`INSTALL_OLLAMA`)。埋め込みが Ollama に縛られる。`num_ctx` の既定で入力が切れる (8192 は Modelfile で決める)。Ollama 自身の入れ替え (`OLLAMA_MAX_LOADED_MODELS`) が arbiter の後ろで動く。`embd_normalize` を送れない |
| C. ユニットを起こして止める | AI-Router が `systemctl start/stop ai-embedding` | 低 (ユニットの状態とモデルの状態が二重。「落ちている」と「下りている」が区別できない) | **約 4.2 秒** (ユニットの起動の実測。確認の刻みと ランチャーの試験を含む) | 同じ | root の網の入り口に systemd の制御を持たせる。別の機械の行・ユニットを持たない運用 (公開 API・別ノード) に効かない |
| D1. `--sleep-idle-seconds` だけ | 単体の llama-server をスリープさせる | 低 | 未計測 | 同じ | **圧力で下ろせない** (arbiter から下ろす命令が無い)。R3 を満たさない |
| D2. ai-worker に埋め込む | Python のモデルにする | 高 | torch の読み込み (重い) | **変わる** (F16・別の実装) | 埋め込みの取り決めは `/v1/embeddings` で、ai-worker の `/api/ai/*` と別。巨大な venv を埋め込みのために引く |

### 2.1 D3 を採る理由

1. **規則を足すのでなく、例外を消す**。D3 は、埋め込みを whisper と同じ「下ろせるサービス」にする。arbiter の規則 5・`resident`・`declare_model`・`forget_resident`・`Residents`・`declare_resident`・`embedding_bytes`・`embedding_mb`・`needs_group_alone` の例外・`can_unload` の例外・`measure` の `continue`・`liveness` の埋め込みだけの枝 (調査 §1) が、**全部要らなくなる**。A と B は、どれかの枝が埋め込みだけのまま残る (A: 大きさ、B: Ollama 専用の行)。
2. **ベクトルが変わらない** (同じ GGUF・同じエンジン)。RAG-System の索引を作り直さなくてよい (調査 §3.2: 記録は名前と次元)。B は変わる。
3. **確かめ済みの道**。子の遅延起動・kill・空きポートと持ち主の検査・`nvidia-smi` の差から大きさを知る道は、whisper サービスにある (調査 §2)。A は実機で router mode の埋め込みを試していない。
4. **C と D1 は規則を満たさない** (C は下りたことと落ちたことが区別できない。D1 は圧力で下ろせない)。

### 2.2 D3 の代償 (隠さない)

- 子のプロセスが 1 つ増える (サービス → `llama-server`)。1 要求あたりの経路が 1 段 (loopback) 増える。**測っていない**。温まった 1 要求は約 11 ms (調査 §4) なので、数 ms の上乗せでも相対では見える。E6 で測る。
- 新しいサービスの安全 (認証なしの待ち受け・子のポート・同じユーザーの他のプロセス)。whisper と同じ作法 (空きポートを選び、持ち主を検査) に揃え、★を付ける (E2)。
- 規則 5 を消すので、**検索の埋め込みが、別モデルの待ちの後ろに並ぶ**ようになる (§5.3)。

## 3. 設計

### 3.1 サービス

- 新しい実行ファイル `embedding_service` (`apps/backend-rs/core/src/bin/`)。`ai-embedding.service` はこれを動かす (`llama-native-launcher` は使わない。**バイナリの選び方** (CUDA → Vulkan → CPU・起動の試験) はサービスの起動時に 1 回だけ行い、子の起動ごとにはしない)。
- 待ち受けは今のとおり `127.0.0.1:6900` (表の行の URL・ループバックの番人の対象ポートは変えない)。
- 話すもの:
  - `POST /v1/embeddings`: 本文をそのまま子 (`127.0.0.1:<空きポート>`) へ通す。子が居なければ起こして待つ。
  - `GET /api/ai/status`: `{"status":"ok","loaded":bool,"busy":bool,"vram_bytes":int|null,"model":"..."}`。**これでモデルを載せない**。
  - `POST /api/ai/load`・`POST /api/ai/unload`: 取り決めのとおり。unload は進行中の要求が終わるのを待ってから子を kill する (whisper と同じ)。
  - `GET /api/ai/about`: エンジン・モデル・ライセンス (BGE-M3 は MIT。**入れる前に調べる**: E2 の確認項目)。
- 子の引数は今の ExecStart のまま (`--embedding --pooling cls --parallel 1 -c 8192 -b 8192 -ub 8192 -ngl 999 -t 4`)。設定名 (`AI_EMBEDDING_NATIVE_*`) も変えない。
- 1 スロットの制約 (メモリ `embedding-server-single-slot`) は**そのまま**: `--parallel 1` と、AI-Router 手前の枠・16 件ずつ (`embeddings.rs`) が順番を持つ。`max_parallel` の行の欄も同じ。

### 3.2 共通部 (E1)

whisper サービスの「子プロセスの寿命」(遅延起動・空きポートと持ち主の検査・kill・`compute_pids` の差から子を知る・`process_memory`・進行中の要求との排他) を `core/src/child_service/` に切り出し、whisper と embedding が使う。**whisper の挙動は変えない** (whisper にアイドルの下ろしは足さない: 依頼の外。共通部はアイドルの時計を受けられる形にするが、whisper は渡さない)。

### 3.3 取り決めの試験

`docs/ai-service-lifecycle.json` (ai-worker と whisper が同じ例で確かめている) を、埋め込みの試験も使う (3 つ目の実装)。例を変えれば 3 つが落ちる。

## 4. 規則ごとの決め

### 4.1 arbiter (`core/src/arbiter/models.rs`)

- 規則 5 と、その枝 (`resident` の欄・`yield_requested` の `!resident`・`step` の規則 3 の例外・`room_for`/`room_by_size` の `kept`・`declare`・`forget_resident`・`declare_model`) を消す。`ModelSnapshot.resident` を消す (管理画面の型が変わる: E3c)。
- 試験: 規則 5 の 5 つ (調査 §1.1) を消し、**同じ場面を「ほかのモデルと同じ」に書き直す**: 埋め込みの行も (1) 別のモデルに下ろされる (2) 別モデルの待ちの後ろに並ぶ (3) 予算の中で一緒に載る (4) 使っていて下ろせないときは待つ。
- **表の整合**: サービスのアイドルの下ろしを arbiter が知らない問題 (調査 §2 の最後) を、埋め込みで悪化させないため、`vram::measure` が `loaded: false` を見た行のうち、**状態を読んだ時刻より前に最後に使われ、今使いが無いもの**だけを表から外す (大きさは `sizes` に残す)。ai-worker にも効く (今ある欠陥)。読んだあとに載った行を消さないため、時刻の比較が要る (★ の中身)。

### 4.2 行の性質 (`ai_backends.rs`・`config.rs`・`contract`)

- `Family::Embedding`: `can_unload` を**真**にする。`needs_group_alone` の `!= Embedding` を消す。`GroupOfItsOwn` の検査はそのまま効く。
- 公開 API の行 (OpenAI の `embeddings`) は GPU を使わず (`takes_gpu` が偽)、表に載らず、下ろさない。**変えない**。
- ローカルの行は、**AI-Router の `embedding_service` を指す**ものとする。ほかの `/v1/embeddings` を話すローカルのサーバー (素の `llama-server --embedding`・Ollama・TEI) は、下ろす命令を持たず、`POST /api/ai/unload` に 404 を返すので、**対応しない**と文書に書く。互換のためにだけ `router_mode` 風の行ごとの欄は足さない (§8)。

### 4.3 アイドル

- 時計は**サービスのもの** (ai-worker と同じ。arbiter は時計を持たない)。`embedding_service` が 30 秒ごとに見て、進行中の要求が無く、最後の要求から `AI_EMBEDDING_MODEL_IDLE_TIMEOUT` (既定 **600 秒**・0 以下で下ろさない) たったら子を kill する。
- 既定を ai-worker の 120 秒でなく 600 秒にする理由: 埋め込みは**検索の最初の 1 件を待っている利用者の前で**読み込みが起きる唯一のモデルだから (CLIP の文の側が同じ理由で「1 度符号化したらアイドルでは下ろさない」例外を持つ: 調査 §2)。圧力による下ろし (R3) は時計と別に常に効くので、長くしても部屋は塞がない。dev の使われ方 (9 時間で 7 秒分、調査 §4) では 600 秒でも大半の時間は下りている。
- CLIP の例外は**そのまま**にする (依頼の外。揃えるなら別の方針)。
- 設定は `setup/host/10-settings.sh` の 1 行 (書き先 `l`=embedding.env)。管理画面の設定には出さない (ai-worker の同名の設定と同じ)。

### 4.4 大きさと CPU

- `measure` の埋め込みの `continue` を消し、ほかの AI サービスと同じに `/api/ai/status` の `vram_bytes` (`loaded` のときだけ) を読む。実測 736 MiB (調査 §4)。
- 大きさが分かる前 (router の再起動の直後・最初の読み込みの前) は、規則 4 の「大きさ不明は 1 つずつ」に落ちる。**ほかのモデルと同じ**。最初の読み込みのとき、使用中のモデルがあれば短く待つ (検索の埋め込みが 1 回、chat の 1 呼び出しの終わりを待つことがありうる)。**見た大きさを DB に残して再起動をまたぐ**ことは、全モデルに効く別の改善なので、ここでは行わない (§8)。
- **CPU で動かす埋め込み** (`-ngl 0`): GPU を使わないので `vram_bytes` は無い。この行は**自分だけのグループ**に置く (行の `group`)。グループは「デバイスの単位」なので、CPU のサービスは CPU のグループに置くのが規則どおりで、`embedding_mb = 0` の代わりになる。この置き方を文書に書く (E5)。

### 4.5 死活と `capabilities`

- ローカルの埋め込みの行の探りは、`GET /health` (llama-server) をやめ、ほかの AI サービスと同じ `GET /api/ai/status` (`AiService::probe`) にする。**`up` = サービスが答える**。モデルが載っているかは `loaded` (別の欄、管理画面の arbiter の画面に出る) で、「下りている」は `up`。
- 公開 API の行は今のとおり `GET models` (`EmbeddingServer::probe` の `hosted` の枝だけが残る)。
- `/v1/capabilities` の形は**変わらない** (`state` は `up`/`down`/`unknown`。`loaded` は出さない)。

### 4.6 窓と順番

- `window_api.rs` の `declare_resident` を消す。埋め込みの行の窓も、部屋が無ければ `204` (20 秒待ってやり直す) になる。索引の窓は、載せ替えの競争に ほかのモデルと同じに入る。
- `embeddings.rs`: 窓の下でないときの `use_key_in` はそのまま (今は必ず通るが、今度は待つことがある)。`declare_resident`・`serving.embedding_bytes` は消える。
- `interactive` は、クラスの順 (規則 3) でほかのモデルの待ちの前に並ぶ。**同じクラスの別モデルの待ちが先に居れば、その後ろ**。

### 4.7 設定・管理画面・セットアップ

- `[arbiter] embedding_mb` を**消す**。`deny_unknown_fields` なので、欄の入った古いファイルでは起動しない (誰にも配布していないので、互換のコードは書かない。`AI_ROUTER_EXTRA_TOML` に書いていた運用者の手元だけ直す)。
- 管理画面: arbiter の画面の「常駐」のチップを消し、訳 (ja/en)・`ai-types` の再生成。
- `ai-embedding.service`: `ExecStart` を `embedding_service` に。ExecStartPre の nft・`Restart=always`・サンドボックスはそのまま (子が同じユニットの cgroup に居る)。`ExecStartPost` の `/v1/models` の 300 秒待ちは、**サービスの待ち受けの `status`** に替える (子はまだ居ない)。
- 鍵: whisper と同じく、サービスは鍵を照合せず、ループバックの番人 (nft) が持ち主を決める。**`LLAMA_CPP_EMBEDDING_SERVER_API_KEY` (自動で作る唯一の秘密)・`embedding.env` の `LLAMA_API_KEY`・`AI_ROUTER_EMBEDDING_KEY`・既定の表の `api_key` を廃止する**。行の `api_key` の欄は残す (別のノードをゲートウェイ越しに指す行のため)。子の `llama-server` の `--api-key` は付けない (子の待ち受けは、サービスと同じユニットだけが持てるよう、番人の対象にする)。この廃止の中身は E4 の ★ (§9 の質問 2)。

## 5. 冷たい起動の遅れ

### 5.1 実測 (調査 §4)

| 区間 | 時間 |
| --- | --- |
| 子の起動 + 読み込み (ページキャッシュあり) | 約 **2.0 秒** (プロセス 0.1 + `load_model` 1.83) |
| 同 (冷たいディスク) | 約 **3.2 秒**の見込み (ファイルを 540 MB/s で読むと 1.18 秒。**測り直してはいない**) |
| 参考: ユニットの起動全体 (案 C) | 4.2 秒 (ランチャーの試験 1.46 秒・確認の刻み 1 秒を含む) |
| 温まった 1 要求 | 約 11 ms |

### 5.2 どこに出るか

- **検索の最初の 1 件** (`interactive`)。RAG-System は 1 回の検索につき 1 要求、呼びの時間切れは 600 秒、失敗でなければ字句に落ちない (調査 §3.2)。**遅れるだけで壊れない**。
- インデックス (`batch`) は窓を取ってから走るので、読み込みは最初の 1 バッチに乗るだけ。

### 5.3 緩和 (採るもの)

1. **アイドルを 600 秒にする** (§4.3)。検索は続けて来ることが多く、2 回目以降は温かい。
2. **arbiter の LRU** (今ある規則 4): 部屋が要るとき、最後に使われたのが古いものから下ろす。検索が少し前に使った埋め込みは、アイドルの長い別のモデルより後に下りる。
3. **`interactive` の順**: 検索の埋め込みは、クラスの順でバッチの待ちより先。

### 5.4 採らないもの

- **先読みの API** (`POST /v1/warm` など): 呼ぶ側の呼び方が増え、「呼び方は変わらない」を破る。検索の画面が開いたとき温めるのは RAG-System 側の判断で、AI-Router が先に作らない。
- **「`interactive` が最近使った埋め込みは、バッチの載せ替えで下ろさない」規則**: ほかのモデルにも効く一般の規則になり、arbiter が増える。LRU で足りるかを E6 の実測で見て、足りなければ足す (その場合は別の文書)。
- **長いアイドル (1800 秒以上)**: 0.74 GB と RSS 約 1 GB を、使われない時間のほとんど (dev では 99.9%) 載せ続けることになり、依頼の趣旨 (載せっぱなしをやめる) に反する。

### 5.5 残る代償

- 大きいモデルが**使用中**で、埋め込みが予算に入らない組み合わせのとき、検索の埋め込みは、その呼び出しの終わりまで待つ (`MODEL_WAIT` 600 秒まで。超えれば `503 model_busy` で、RAG-System は字句だけで答える)。12 GB の GPU で、埋め込み 0.74 GB と、chat の LLM (数 GB) と、写真の CLIP などは普通は一緒に入るので、起きるのは大きいモデルのときだけ。今は規則 5 がこれを避けていた。**これが「同列」の代償**で、同じ待ちはほかのどのモデルも受けている。

## 6. 読者 (呼ぶ側と運用者)

| 読者 | 変わるか | 内容 |
| --- | --- | --- |
| RAG-System (`~/Desktop/RAG-System-2`) | **呼び方は変わらない** | URL・トークン・`POST /v1/embeddings`・`capabilities` の形・窓の呼び方は同じ。変わるのは (1) アイドルのあとの最初の検索が約 2〜3 秒遅い (2) 窓が、部屋が無いとき `204` で返ることがある (今は常に出る。RAG-System は 20 秒待って頼み直す作りで、そのまま動く) (3) `up` の中身が「サービスが答える」で、モデルが載っているとは限らない (RAG-System は `up` のモデルの有無を見ていない) |
| ai-chat (`~/Desktop/ai-chat`) | 変わらない | 埋め込みを呼んでいない |
| `ai-router-client`・`ai-types` を取り込む側 | 変わらない | `ModelSnapshot.resident` が消えるが、呼ぶ側のコードで使う所は無い (調査 §1.7)。**Release は不要** |
| 運用者 | **変わる** | `[arbiter] embedding_mb` が使えなくなる・埋め込みの鍵の設定が消える・CPU で動かすなら行を別のグループに置く・`AI_EMBEDDING_MODEL_IDLE_TIMEOUT` が増える・ローカルのほかの埋め込みサーバーは使えなくなる |
| 管理画面 | 「常駐」が消え、埋め込みも「使用中 / アイドル Ns」と、arbiter の表に出入りする | |

## 7. 段

1 つの段は、1 つの子が 1〜2 時間で終えられる大きさ。★ = レビュー役を付ける。検証は `cargo test --workspace`・clippy・`pnpm … typecheck/test`・`check-doc-links.py`・`check-code-doc-refs.py`。重いコマンドは `flock` と `systemd-run --user --scope -p MemoryMax=9G` で、**ビルドは直列**。

| 段 | 内容 | 触るファイル | 依存 | ★ | 検証 |
| --- | --- | --- | --- | --- | --- |
| **E1** | **共通部の切り出し** (§3.2): whisper サービスの子の寿命を `core/src/child_service/` へ。whisper の挙動は変えない | `core/src/whisper_service/{mod,runtime}.rs`・新 `core/src/child_service/` | なし | — | whisper の既存の試験が**そのまま**通る (期待値を書き換えない)・取り決めの例 (`ai-service-lifecycle.json`) の試験が通る |
| **E2** | **`embedding_service`** (§3.1): 実行ファイル・`/v1/embeddings` の通し・`/api/ai/*`・アイドル (§4.3)・子の引数・バイナリの選び方 (ランチャーの移し)・`about`・BGE-M3 のライセンスの確認 | 新 `core/src/bin/embedding_service.rs`・`core/src/embedding_service/`・`core/src/bin/llama-native-launcher.rs` (廃止)・`core/src/native_binaries.rs`・`docs/ai-service-lifecycle.json` の試験 | E1 | ★ (子の空きポートと持ち主の検査・認証なしの待ち受け・unload と進行中の要求の競合・子の死に・同じユーザーの他のプロセスが子のポートを取る) | 偽の `llama-server` (axum) で、遅延起動・unload で子が消える・unload が進行中を待つ・アイドルで消える (時計を止めた試験)・子が死んだら次の要求で起こす・status が `loaded`/`vram_bytes` を言う・**取り決めの例**。変異 (kill をしない・持ち主の検査を外す) で落ちること |
| **E3a** | **arbiter** (§4.1): 規則 5 と `resident` の撤去・試験の書き直し・`measure` が `loaded: false` の行を外す (時刻つき) | `core/src/arbiter/models.rs`・`router/src/vram.rs` | なし (E1 と並べてよい) | ★ (規則 3 の例外を消す。検索の順が変わらないことと、載っている行を誤って消さないこと) | 規則 5 の試験を「同じ規則」に書き直したものが通る・**変異** (時刻の比較を外す → 載ったばかりの行が消える試験が落ちる・規則 3 の例外を戻す → 並ぶ試験が落ちる) |
| **E3b** | **ルーターの配線** (§4.2・§4.5・§4.6・§4.7 の設定): `can_unload`・`needs_group_alone`・`measure`・`liveness` の探り・`embeddings.rs`/`window_api.rs`/`completion.rs`/`server.rs` の `declare_resident`・`embedding_bytes`・`Residents`・`config.rs` の `embedding_mb`・`contract` の文書 | `core/src/ai_backends.rs`・`core/src/config.rs`・`core/src/gpu_group.rs`・`router/src/{embeddings,window_api,completion,server,vram,liveness,config,setup_files}.rs`・`core/src/setup_script.rs`・`contract/src/ai_services.rs` | E3a・E2 (本物のサービスは要らない。取り決めを話す偽でよい) | — | `embeddings/tests.rs` の `the_embedding_model_is_resident_and_is_never_unloaded` と `the_embedding_models_size_is_kept_out_of_the_budget` を「下ろされる・予算の中」に書き直し・`the_embedding_rows_are_resident_*`・`an_embedding_server_is_not_asked_for_its_size` を「聞く」に・`an_embedding_row_is_a_resident_*` を「下ろせる・グループは分け合える・CPU の行は別のグループ」に・窓が部屋の無いとき `204` になる試験 |
| **E3c** | **管理画面・型**: 「常駐」のチップと訳の削除・`ai-types` の再生成 | `apps/ai-router-admin/src/screens/arbiter/ArbiterScreen.tsx`・`locales/{ja,en}.json`・`apps/ai-types/src/arbiter.generated.ts` | E3a | — | `pnpm … typecheck`・`locales.test.ts`・ts-rs の生成の差が `resident` の 1 つだけ |
| **E4** | **セットアップ** (§4.7): `ai-embedding.service` の `ExecStart`・`ExecStartPost`・`embedding.env` (鍵の廃止・アイドルの設定)・`10-settings.sh` の設定の表・ループバックの番人 (子のポート)・`ai_router_default_endpoints` (`api_key` を付けない)・`92-ai-router.sh` の最初の表・`ai-services.json` (`runtime`・`$comment`)・`llama-native-launcher` の廃止・`docs/setup.md` | `setup/container/{95-units,40-env-files,90-loopback-guard,92-ai-router}.sh`・`setup/host/{10-settings,20-config}.sh`・`setup/lib/ai-services.sh`・`deploy/ai-services.json`・`docs/setup.md` | E2 | ★ (認証を持たない待ち受けを番人だけで守る・鍵の秘密の廃止で残る古い値・子のポートの持ち主) | 設定の試験 (`core/src/setup_script.rs` の描画の試験・`setup_files.rs`) が通る・`bash -n`・番人の nft が、サービスのユニット以外の待ち受けを断ること (E6 で実機) |
| **E5** | **文書** | `docs/ai-router.md` (21・98〜101・187〜191・521〜564・969〜970)・`docs/ai-features.md` (16〜18・27・121・185。**185 行の `llama-embedding` の CLI の話は実装が無いので消す**)・`docs/ai-service-protocols.md` (54 行を埋め込みにも)・`docs/connect-apps.md`・`deploy/ai-services.json` の `$comment`・`docs/setup.md` | E3b・E4 | — | `check-doc-links.py`・`check-code-doc-refs.py`・コード中のコメントのファイル名参照 |
| **E6** | **dev での実機** (読むだけでなく、ここで初めて dev を作り直す): ai-router-dev のビルドと配備 (`ai-router-dev-rebuild-2026-11-09.md` の手順)・冷たい起動の実測 (アイドルのあとの `interactive` 1 件)・混在の場面 (chat の LLM と検索)・`nvidia-smi` が空になること・番人・経路の上乗せの測定 | (コードは変えない。`docs/AI/prs/` に記録) | E3b・E3c・E4 | — | §5.1 の数字の取り直し・`/admin/arbiter` で載る/下りる・LRU で足りるか (足りなければ §5.4 の規則を別の文書で) |

並列: E1 → E2 → E4 の鎖と、E3a → E3c の鎖は独立 (E3a と E1 は同時に始められる)。E3b は E3a と E2 の後。E5 は最後の前。E6 は最後。

## 8. 採らないもの・リスク

- **A (router mode) を採らない**: 実機で router mode が埋め込みの子を持てるか未確認で、大きさの実測の仕掛けを新しく作る必要があり、埋め込みだけの枝が残る。**ただし D3 が崩れたときの戻り先**として残す (E2 の ★ で子の管理に重い問題が見つかった場合)。
- **ローカルのほかの `/v1/embeddings` サーバー**: 対応しない (§4.2)。表の行から見分ける方法 (`router_mode` 風の欄) は足さない: 下ろせるかどうかを行ごとの言葉にする仕組みは、LLM の `router_mode` のように「サーバーが別の取り決めを話す」とき意味があり、ここでは取り決め (`/api/ai/*`) が系統の定義。
- **見た大きさの永続化**: 再起動の直後は、どのモデルも最初の読み込みまで大きさ不明 (1 つずつ)。全モデルに効く別の話なので、ここでは行わない。分けて覚えておく。→ E6 の実機が、再起動の直後の最初の検索が使用中のチャットの終わりを待つのを見つけたので、**E7 で行った** (`model-sizes.json`。見積りとして読み戻し、サーバーの言う大きさが必ず勝つ)。
- **whisper のアイドルの下ろし**: 依頼の外。共通部 (E1) が受けられる形にしておくので、足すのは設定 1 つ。
- **リスク**: (1) 子の kill 中に進行中の要求が切れる (unload は待つ設計で、E2 の ★ で見る) (2) 子の読み込みが GPU の空きの無さで失敗する (arbiter が部屋を見積もるが、別のアプリが先に取ることはある。要求は `502 upstream_error`・RAG-System は字句にする) (3) サービス経由の上乗せ (E6 で測る) (4) 管理画面の arbiter の画面で、埋め込みが頻繁に出入りして見える (正しい姿)。

## 9. 利用者に聞くこと

どれも、答えが無ければ**推奨**で進める。

1. **ローカルのほかの埋め込みサーバー (素の `llama-server --embedding`・Ollama・TEI) を、行として使えなくしてよいか。** 推奨: はい (今は `ai-embedding` だけが想定で、ほかを使う手順は文書にも無い。公開 API の行は残る)。
2. **埋め込みサーバーの鍵 (自動で作る唯一の秘密) を廃止し、whisper と同じくループバックの番人だけで守ってよいか。** 推奨: はい (whisper・ai-worker が既に同じで、秘密が 1 つ減る。守りは E4 の ★ で見る)。
3. **アイドルの既定を 600 秒にしてよいか。** 推奨: 600 秒 (検索の最初の 1 件の遅れを減らしつつ、dev のように使われない時間は下ろす。実測のあとに変えられる)。

## 10. 進捗表

(✅ は、1 件直して検証が通ってから付ける。まだ付けない。)

| 段 | 内容 | 状態 |
| --- | --- | --- |
| E1 | 共通部の切り出し (whisper の子の寿命) |  ✅ 2026-11-15 (`a93fb84`) |
| E2 | `embedding_service` ★ |  ✅ 2026-11-15 (`0f40982`・レビューでの直し `25077ec`) |
| E3a | arbiter の規則 5 の撤去と表の整合 ★ |  ✅ 2026-11-15 (`6c7534a`・レビューでの直し `f32c3a1`) |
| E3b | ルーターの配線・設定の `embedding_mb` の撤去 |  ✅ 2026-11-15 (`6c7534a`・`f32c3a1`) |
| E3c | 管理画面・型 |  ✅ 2026-11-15 (`d2a49c4`) |
| E4 | セットアップ (ユニット・鍵の廃止・番人) ★ |  ✅ 2026-11-15 (`5a2a448`。実機の番の確認は E6) |
| E5 | 文書 |  ✅ 2026-11-15 (`3af3b36`) |
| E6 | dev での実機と実測 |  ✅ 2026-11-15 (記録 `embedding-not-resident-e6-2026-11-15.md`。冷たい起動 2.2〜2.4 秒 (温かいディスク)・温まった 1 要求 4.6〜6.5 ms・守りは別ユーザーを実際に断る・孤児なし・whisper は以前どおり・ベクトルは古い build とビットまで同じ。**残り 2 件は E7**: ルーターの再起動の直後の最初の検索の待ち・WARN の音) |
| E7 | 見た大きさを再起動をまたいで持つ (`model-sizes.json`)・後ろの候補のプローブ失敗の WARN を debug に | ✅ 2026-11-15 (`4722936`。記録 `embedding-not-resident-e7-2026-11-15.md`。dev の実機は未: 再起動直後の最初の埋め込みが待たずに載ること・`model-sizes.json` が書かれること・WARN が消えること) |

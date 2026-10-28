# AI バックエンドの認証・ファイルの受け取り方・中の待ち行列 (2026-10-28)

利用者の問い (10-28):

- 「AI Internal Token」という仕様は一般的か。OpenAI の API のように、AI バックエンド側が鍵を持ち、設定画面の行ごとに鍵を書く (空なら認証なし) ほうが自然ではないか。
- 1 つの AI バックエンドを、複数の RAG-System やほかのサービスから使うことがある。AI バックエンドがファイルを直接読むことはないか。
- AI バックエンドの中に、簡単な待ち行列があるという理解で正しいか。

ここにはコードで確かめた事実だけを置く。直し方は [ai-backend-api-keys-2026-10-28.md](../../plan/done/ai-backend-api-keys-2026-10-28.md) (plan) に書く。

**10-28 に §1〜§3 から出た修正は全部入った** ([prs/ai-backend-api-keys-2026-10-28.md](../../prs/ai-backend-api-keys-2026-10-28.md))。§4 の後半 (1 つの AI バックエンドを複数の RAG-System で使うときに起きること) は判断が残るので、[ai-backend-api-keys-remaining-2026-10-28.md](../open/ai-backend-api-keys-remaining-2026-10-28.md) に分けた。

パスは repo の根からの相対。行番号は 2026-10-28 (23e88553) の時点のもの。

## 1. 今の認証: クラスタで 1 本の共有トークン

- 鍵は `FS_AI_INTERNAL_API_TOKEN` の 1 本だけ。メインノードのセットアップが作る (`setup/host/10-settings.sh:289`、`!secret:36`)。AI ノードは自分では作らず、メインの `*.secrets.env` から手で写す。値が無ければ止まる (`setup/host/20-config.sh:129-136`、`setup/host/30-secrets.sh:89-91`、`10-settings.sh:367-377`)。
  - 鍵を作るのが呼ぶ側 (メイン) で、受ける側 (AI ノード) は写すだけ。OpenAI の API・llama-server の `--api-key`・vLLM の `--api-key` では、受ける側が鍵を持ち、呼ぶ側が接続先ごとに設定する。向きが逆になっている。
- **送る側。** バックエンドとインデックスワーカーの HTTP クライアント `Clients::ai` が、すべての要求に `X-Internal-Token` を既定のヘッダとして付ける (`apps/backend-rs/core/src/http.rs:29-40,52-58,123-129,165-188`)。表の行が Ollama でも yomitoku でも whisper でも、どのノードの行でも、送るのは同じ値。
- **受ける側。** 3 か所で照合する。
  - AI ゲートウェイの Caddy (`setup/container/80-caddy.sh:48`)。
  - ai-worker の全ルート (`apps/ai-worker/main.py:85-91`)。
  - whisper サービスの全ルート (`apps/backend-rs/core/src/whisper_service/mod.rs:47-65`)。
  - ai-worker と whisper は、値が無ければ全部 503 を返す。Ollama は照合しない (ゲートウェイの後ろでだけ守られる)。
- **鍵の仕組みは 2 つある。**
  - `openai` と `anthropic` の行には、設定画面の行ごとの「API キー」欄がある (`apps/backend-rs/core/src/config.rs:33-40,271-281`)。
  - それ以外の系統は鍵を取らない (`apps/backend-rs/core/src/ai_backends.rs:164` `takes_key: false`、`normalize_ai_endpoints` が捨てる `config.rs:305`)。
  - 2 つが混ざらないよう、LLM の行は系統で `Clients::ai` と `Clients::external` を使い分けている (`core/src/llm.rs:198-262`)。
- **AI ノードどうしが互いを呼べる。** 全部の AI ノードが同じ値を持つので、1 台が乗っ取られると、その値でほかの AI ノード (と、ゲートウェイを開けたメインノード) の AI サービスを呼べる。
- **画面の注意書きがトークンを前提にしている。** 行の URL が公開のアドレスのとき「内部トークンが送られる」と出す (`apps/frontend-web/src/components/Config/AiBackends/ConnectionFields.tsx:16-17,41-46`)。
- **設定の説明が古い。** `10-settings.sh:289` に「バックエンド側では /api/v1/worker/ai/worker-config だけに通り」とある。このルートは 10-17 に消した (`docs/AI/prs/architecture-review-ai-node-settings-2026-10-17.md`)。今は、バックエンドのどのルートもこのトークンを受けない。
- **トークンが無いときの扱いが散っている。**
  - 死活の巡回は、トークンが無いと AI サービスの行を全部「無効」にする (`apps/backend-rs/src/services/liveness.rs:326-327`)。
  - ベンチマークも、OCR・顔・CLIP の項目をトークンの有無で切る (`apps/backend-rs/src/benchmarks/mod.rs:369-430`)。
- インデックスワーカーは、表の行を `GET /api/v1/worker/config` で読む (`apps/backend-rs/src/workers/rag_index_worker/config.rs:106-125`)。このルートは鍵を伏せないので、`openai` の行の鍵はもうワーカーに届いている。伏せるのはセットアップの画面だけ (`apps/backend-rs/core/src/settings.rs:255-283,529-548`)。伏せ方 (`redacted` と `or_configured`) は、`api_key` を持つ行ならどの系統でも同じに扱う。

## 2. 同じ機械の AI サービスを守っているもの

- nftables のループバックの番 (`setup/container/90-loopback-guard.sh`)。
  - Ollama のポートは、つないでよい uid を root・rag-index・caddy・ollama に絞っている (`:286-295`)。
  - whisper の表 (`:297-303`) は、whisper の cgroup にある**ほかの**ポート (whisper-server の子) だけを絞る。whisper 自身のポート (8604) は除いている。
  - ai-worker の 5 つのポート (8601〜8603・8605・8606) に、接続元の制限は無い。
  - 「持ち主の表」(`owner-<名前>.nft`、`:53-79`) が見るのは、誰が**待ち受けるか**だけ。
- つまり同じ機械では、whisper と ai-worker を守っているのはトークンだけ。乗っ取られたパーサ (変換用の利用者)・MCP サーバー・Ollama の runner は、トークンを持たないので通らない。持っているのは、rag-ai の利用者で動くプロセス (ai-worker と whisper 自身) と、root・rag-index。
- 待ち受けのアドレスは設定で変えられる。
  - `AI_WORKER_HOST` (`10-settings.sh:159`) と `WHISPER_SERVICE_HOST` (`:179`)。既定は 127.0.0.1。
  - ゲートウェイは `AI_WORKER_HOST` を上流に使い、whisper は 127.0.0.1 に決め打ちしている (`setup/lib/ai-services.sh:79-97`)。
  - 0.0.0.0 にすると、サービスはゲートウェイを通らずに外から届く。そのとき守っているのも、サービス自身のトークンの照合だけ。
- 埋め込みサーバー (llama-server、`rag-llama-embedding`) は表の行ではない。
  - 鍵は `LLAMA_CPP_EMBEDDING_SERVER_API_KEY` (`10-settings.sh:193`)。
  - バックエンドが `Authorization: Bearer` で付ける (`apps/backend-rs/src/common/embedding_native.rs:261-289`)。
  - 受ける側が鍵を持ち、呼ぶ側が Bearer で送る形で、もう OpenAI と同じになっている。バックエンドのあるノードにしか置かない (`setup/lib/ai-services.sh:66-71`)。

## 3. AI サービスはファイルを直接読むか

読まない。どのサービスも、中身を要求の本文で受け取る。パスを受け取って読む入口は無い。

| サービス | 入口 | 受け取るもの |
| --- | --- | --- |
| yomitoku | `POST /api/ai/ocr` | multipart の `image`。自分の一時ファイルに書いてから OCR する (`apps/ai-worker/main.py:183-232`) |
| face | `POST /api/ai/faces` | multipart の `images` (`main.py:235-248`) |
| clip | `POST /api/ai/embed`・`/api/ai/encode-text` | multipart の `images`、JSON の `texts` (`main.py:251-316`) |
| kokoro | `POST /api/ai/speech` | JSON の `text` (`main.py:338-355`) |
| separator | `POST /api/ai/separate` | multipart の `audio` (WAV)。ジョブの出力は自分の作業場所に作り、`GET .../outputs/{n}` で返す (`main.py:373-436`) |
| whisper | `POST /api/ai/transcribe` | multipart の `file`。`$RAG_DATA_DIR/tmp/whisper` に書いてから読む (`core/src/whisper_service/mod.rs:122-191`) |
| Ollama | `/api/chat` など | 画像は JSON の base64 |

- サービスが自分のディスクから読むのは、自分のモデル (`AI_MODEL_DIR`・HF のキャッシュ・`WHISPER_MODEL`)、自分の一時ファイル、`deploy/ai-services.json` (自分の待ち受けのポート) だけ。
- パスを取る関数が 1 つだけ残っている。`apps/ai-worker/photo_input.py:100` の `load_image(path)` で、どこからも呼ばれていない。
- 「中身を本文で受ける」ことを見張る試験は無い。今そうなっているのは、AR-108 (10-18) で base64 の JSON を multipart に揃えたときの結果。

## 4. AI サービスの中の待ち行列

**半分正しい。** 呼び出しを 1 件ずつに並べるロックはある。ただし、上限・優先度・取り消し・永続化を持つ待ち行列ではない。待ち行列として働いているものは、RAG-System のバックエンドの側にある。

AI サービスの中にあるもの:

- **ai-worker (yomitoku・face・clip・kokoro)。**
  - プロセスごとに `asyncio.Lock` を 1 つ持つ (`apps/ai-worker/main.py:580-582`)。推論・load・unload は、これを取ってから動く。待つ要求は、届いた順にロックの前で待つ。
  - 待つ数に上限は無い。優先度も無く、待ちの長さは外から見えない。
  - 1 回の要求で、`MAX_INFERENCE_BATCH` (既定 16) ずつに分けて推論する (`main.py:69-82,169-177`)。
  - clip の `encode-text` (検索の問い合わせ) だけは、このロックを通らない。画像の大きなバッチの後ろで待たせないため (`main.py:300-304`)。GPU の上では、モデル自身のロックで 1 回ずつになる。
- **whisper。**
  - `tokio::sync::Mutex` のセッションが推論のロックを兼ね、届いた順に 1 件ずつ動く (`core/src/whisper_service/mod.rs:28-37,193-195`)。
  - `status` と `load` はロックを待たない。`busy` を返す (`:67-104`)。
- **separator (音源分離)。**
  - 待たせずに断る。走っているジョブがあれば、新しい要求は `busy` (409) になる (`main.py:392-393`、`apps/ai-worker/separator_worker.py:214-229`)。
  - ジョブはメモリの表に最大 16 件、終わってから 15 分残す (`separator_worker.py:40-41`)。ジョブの id は 24 桁のランダムな 16 進。
- **Ollama。**
  - Ollama 自身の待ち行列を持つ (`OLLAMA_NUM_PARALLEL`・`OLLAMA_MAX_QUEUE`。既定では 512 件を超えると 503)。セットアップはどちらも設定していない。

RAG-System の側にあるもの (AI サービスの外):

- 耐久のタスクキュー。SQLite で claim・lease・ack を持つ。
- GPU グループの順番待ち (`common::arbiter`)。グループごとに排他の保持は 1 つで、`Interactive` > `UserJob` > `Batch` の順に、同じクラスは届いた順に出す。
- グループを切り替えるとき、そのグループの AI サービスに `POST /api/ai/unload` (Ollama は `keep_alive: 0`) を送ってモデルを下ろす (`apps/backend-rs/src/common/gpu_group.rs`)。

1 つの AI バックエンドを複数の RAG-System で使うときに起きることは、[ai-backend-api-keys-remaining-2026-10-28.md](../open/ai-backend-api-keys-remaining-2026-10-28.md) に分けた。

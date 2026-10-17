# LLM の行を呼ぶ口を common::llm の 1 つにした (段 L3、2026-10-18)

方針: [architecture-review-2026-10-16.md](../plan/open/architecture-review-2026-10-16.md) の段 L3 (AR-58)。前の段: `architecture-review-ollama-2026-10-18.md`。

LLM の行は 2 つの系統で動く。Ollama のネイティブ API と、OpenAI 互換の `/chat/completions` (llama-server・OpenAI・Gemini と Anthropic の互換層) である。「エージェントのループは系統に依存しない」という作りは `chat_once` の中でだけ成り立ち、外では次の場所が系統を見分けていた。

- チャットの状態の表示と死活の調べ
- 読み込み中の表示
- インデックスのキャプション (画像を受けるか・説明・アンロード・外部 API への送信の警告)
- グループを空ける処理と管理画面のサービスの一覧
- 起動時の計測とスケジューラ
- 設定の行の正規化

系統を 1 つ足すには 15 か所前後を直す必要があった。行の値にも偏りがあった。

- Ollama の行は temperature と context_length を持てず、剥がされていた。
  - 温度は 3 か所に 0.2 の直書きがあった。
  - 文脈の長さは env `AI_OLLAMA_NUM_CTX` が全部の行に共通だった。
- 「接続先は外か」の判定が 2 つあり、結果が違った。
  - `looks_remote`: https だけを外とし、`172.` で始まれば内とする。
  - `row_reach`: IP を解釈し、`.ts.net` も扱う。

## 変えたこと

### `common::llm`

系統を見分けるのはこのファイルだけにした。系統は非公開の列挙型 (`Wire`) で持ち、外からは match できない。

- `LlmProvider` (`ollama`・`openai`) もここに移した。行の `service` から系統を引き (`of`)、系統ごとの決まりもここで答える。
  - 空のときのグループ (`default_group`)
  - 鍵を受けるか (`takes_api_key`)
- `LlmServer`: エンドポイントの行 (モデルによらない)。
  - `probe`: 死活。Ollama は `/api/version`、OpenAI 互換は鍵つきの `GET /models` で、401 は「落ちた」ではなく「鍵が違う」と分かる。
  - `reachable`: 応答があるか。
  - `release`: グループの GPU を空ける。Ollama は全部のモデルを降ろして確かめる。OpenAI 互換は何もしない。
- `LlmClient`: モデルの行。
  - `facts`: 画像を受けるか・文脈の長さ。Ollama は `/api/show` で、無いモデルは pull してから答える。llama-server は `/props` で答える。
  - `chat`: エージェントの 1 歩。ストリームの断片を `ReplySink` に渡し、止められたらそこで終える。
  - `describe_image`: 画像の説明。チャットとインデックスのキャプションが使う。
  - `residency`: 読み込み中か。
  - `unload`: アンロード。
  - `measure`: 計測。
- `ModelCatalog`: サーバーが言ったことを 1 分持つ (`/api/show` と `/props`)。無い Ollama のモデルを誰が pull するかも持つ。
  - チャット: `Pulls` (進捗の表)。
  - 索引ワーカー: `BackendPull` (バックエンドに頼む)。
- 答えの型 (`AssistantReply`・`ContextUsage`・`ToolCall`) もここに置いた。チャットの写しは消した。
- 番人の試験 `families_are_told_apart_here_only`: 本番のコードで、このファイルの外に次のものを書くと落ちる。
  - `LlmProvider::Ollama` と `LlmProvider::OpenAi`
  - `== "ollama"` や `"openai" =>` のような系統の文字列の比較

### 行の値

- temperature と context_length は、どの系統の LLM の行も持つ。LLM でない行からは消す。
  - temperature: 無ければ 0.2、空文字なら送らない。
  - context_length: Ollama にはこの長さを `num_ctx` として頼む。無ければ、モデル自身の長さを `AI_OLLAMA_NUM_CTX_MIN`〜`MAX` に収めた長さ。チャットもキャプションも計測も同じ長さで頼むので、チャットの後のキャプションでモデルが読み直されない。
- env `AI_OLLAMA_NUM_CTX` は消した (行が持つ)。
- 管理画面の行の編集でも、温度と文脈の長さをどの LLM の行にも出す。鍵は `openai` の行だけ。
- `LlmModel.service` は `provider` と同じ値の写しなので消した。チャットの切り替えの一覧の `service` 欄も消した (フロントは読んでいなかった)。

### 「外か」の判定

`row_reach` の 1 つにした (`looks_remote` を消した)。

- バッチがチャットに譲るか (`GroupTurn::is_local`)
- キャプションのバッチの外部 API への警告
- 計測するか: ホスト型 API の行は計測しない。llama-server など、別のノードの OpenAI 互換の行は計測するようになった。

### 呼び手

- チャット:
  - `ai_chat/ollama.rs` と `ai_chat/openai.rs` を消し、`provider.rs` が `LlmClient` を呼ぶ。
    - `chat_once` は行のクライアントと、イベントの送り先 1 つを受ける。
    - 読み込み中の表示は、系統によらない 1 本のループにした (`residency`・pull の進捗)。
  - 状態の画面は、チャットの行のサーバーを `probe` で調べる。誰も読んでいなかった上の階層の `ollama`・`openai` の欄は消した。
  - Ollama の画像の説明はこれまで pull せずに頼んでいた。今は無いモデルを pull してから頼み、空の答えは誤りとして返す。
- 索引ワーカー:
  - キャプションのファイルを `captions.rs` にし、`process_caption_batch` は行のクライアントを使う (説明・GPU を空ける・到達確認・外部 API の警告)。
  - 到達確認は `endpoint_reachable` の 1 つ (LLM のサーバーか AI サービスか)。
  - バックエンドに頼む道は `POST /api/v1/worker/llm/ready` にした。受けるのはエンドポイントの表にある行のモデルだけで、表に無いモデルは 400 で断る。前は Ollama の URL だけを見て、どのモデルの pull も受けていた。
- グループを空ける処理 (`gpu_group::unload_group_endpoints`): LLM の行は `release`、ほかは AI サービスのアンロード。
  - 引数を `LlmHttp` (AI のクライアントと外部のクライアント) にした。
  - RAG のワーカーは、トークンの無い support のクライアントで空けていた。今は AI のクライアントで空ける。
- 管理画面のサービスの一覧: LLM の行は `Probe::Llm(LlmServer)` の 1 つ。
- 起動時の計測: どの系統の行も `measure` で測る。Ollama は `eval_count / eval_duration`、llama-server は `timings.predicted_per_second`。
- 試験の名簿 (`common/http.rs`) を今のファイルに合わせた。`common/ollama.rs`・`common/ai_service_client.rs`・`common/llm.rs` を、答えを上限まで読むかの走査に加えた。
- 写真のワーカーに残っていた、L1 で消した「古い ai-worker なら 1 枚ずつ」のコメントを消した。

## 確かめたこと

- 全体の試験 (Rust 1559 件、フロント 1815 件)・clippy・tsc が通った。足したり移したりした試験は次のとおり。
  - Ollama の行は温度と `num_ctx` を送る。
    - 行の context_length はそのまま頼む。
    - 無ければモデルの長さを範囲に収める (4096 → 8192、131072 → 32768、言わなければ 32768)。
    - 温度が空なら送らない。
  - OpenAI 互換の行は温度を送り、`/props` の無いサーバーでは行の context_length を窓として数える。
  - ストリームの断片は `ReplySink` に届く (考えと答えとツール呼び出し)。
  - 終わらない答えは上限で切る (SD-23)。止めればそこで終える (PA-194)。
  - `/api/show` の後に消えたモデルは 1 回だけ pull し直す。前は 1 分前の `show` の答えで済ませ、pull し直していなかった。
  - Ollama の行も温度と文脈の長さを持ち、LLM でない行は持たない。
  - 計測は無いモデルを pull してから測る。
  - LLM の系統は `service` だけで決まり、LLM でない行にサーバーは無い。
- dev に入れて確かめた。
  - 索引ワーカーの準備の道: 表の行のモデル (gemma4:e4b) は 204、表に無いモデルは 400。
  - 状態の画面: チャットの行は `operational`・版 0.34.2。
  - サービスの一覧: ローカルの Ollama は `operational`。落ちている別ノードの Ollama と llama-server は `down`。
  - 起動時の計測:
    - ローカルの Ollama は 50.6 tokens/s。
    - 別ノードの行 (Ollama・llama-server 2 本・Qwen) は、つながらない誤りで終わった (その機械は落ちている)。
  - チャットの 1 ターン: 状態が `model_loading`・`inference` と進み、「こんにちは」が返った。文脈は 7589 / 32768 トークン (gemma4:e4b の 131072 を上限に収めた)。
  - 画像 `l3-moon.png` を置いた。キャプションは gemma4:e4b の `describe_image` で 266 文字。
- ホスト型 API の行 (キャプションの警告、計測しないこと) と、llama-server の `/props`・`/health` は、dev では動かしていない。試験の偽のサーバーで確かめた。

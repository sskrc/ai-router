# AI バックエンドの鍵を「受ける側が持ち、行ごとに書く」形にする (2026-10-28)

調査は [ai-backend-api-keys-2026-10-28.md](../../research/done/ai-backend-api-keys-2026-10-28.md)。修正の記録は [prs/ai-backend-api-keys-2026-10-28.md](../../prs/ai-backend-api-keys-2026-10-28.md)。

利用者の指示 (10-28):

- OpenAI の API と同じように、AI バックエンド側が鍵を持つ。
- 設定画面では、エンドポイントの表の行ごとに API キーを書く。空なら認証なしで呼ぶ。
- これを、すべてのバックエンドで同じにする。
- 1 つの AI バックエンドを、複数の RAG-System やほかのサービスから使うことがある。AI バックエンドはファイルを直接読まない。

## 決めたこと

- **鍵は行の持ち物にする。** どの系統の行も `api_key` を持てる。行の鍵は、その行の URL にしか送らない。
  - `openai` は `Authorization: Bearer`、`anthropic` は `x-api-key`。これは今までどおり。
  - それ以外 (Ollama・yomitoku・face・clip・whisper・kokoro・separator・image-gen・music-gen) は `Authorization: Bearer <鍵>` で送る。
  - 鍵が空なら、認証のヘッダを何も付けない。
  - クラスタで 1 本の `FS_AI_INTERNAL_API_TOKEN` は消す。どの HTTP クライアントも、AI 用の既定のヘッダを持たなくなる。
- **鍵を照べるのはゲートウェイ 1 か所だけにする。** 同じ機械からの接続は nftables で絞る。
  - Ollama は鍵を照合できない。だから、ネットワーク越しに守る場所はどのみちゲートウェイになる。
  - サービスごとに照合を持つと、Caddy・Python・Rust の 3 つの実装になる。
  - 09-06 の方針「開放ポートは 1 つ、トークンの処理はゲートウェイで」とも合う。
- **AI サービスはループバックでだけ待ち受ける。** `AI_WORKER_HOST` と `WHISPER_SERVICE_HOST` を消す。鍵の照合を外すので、ゲートウェイを通らない入口は作れないようにする。
- **同じ機械の AI サービスのポートには、root・rag-index・caddy だけがつなげる。**
  - 今は Ollama だけがこうなっている。
  - whisper と ai-worker のポートを守っていたのはトークンだけ (調査 §2)。トークンを外すので、Ollama と同じ規則に揃える。
  - ai-worker と whisper 自身の利用者 (rag-ai) は外す。どのサービスも、ほかの AI サービスを呼ばない。今は rag-ai もトークンを持っているので、今より狭くなる。
- **ゲートウェイの鍵は複数持てる。** `AI_GATEWAY_API_KEYS` はカンマ区切りにする。
  - 複数の RAG-System やほかのサービスから使うとき、呼び出し元ごとに鍵を分けておけば、1 つだけ取り消せる。
  - 鍵の文字は RFC 6750 の b64token (`A-Z a-z 0-9 - . _ ~ + /` と末尾の `=`) に限る。Caddy の照合で `*` がワイルドカードになるのを防ぎ、Caddyfile の引用符を壊さないため。
- **ゲートウェイの鍵は、無ければセットアップが作る。** ゲートウェイはネットワークに開くポートなので、「鍵なし」を既定にしない。
  - 作った鍵は、そのノードの `*.secrets.env` に置き、セットアップの最後に置き場所を表示する。
  - 管理者は、その値をメインノードの設定画面の行に貼る。受ける側が鍵を作り、呼ぶ側に貼る。OpenAI と同じ向きになる。
- **ゲートウェイは `Authorization` を上流に渡さない。** サービスは鍵を必要としない。
- **AI サービスは、要求の本文だけを読む。** 呼び出し元のファイルシステムを前提にしない。今のコードはもうそうなっている (調査 §3)。
  - この規則は `docs/ai-service-protocols.md` に書く。ほかのサービスから使うときの約束になる。
  - どこからも呼ばれていない `photo_input.load_image(path)` は消す。
- 埋め込みサーバー (`LLAMA_CPP_EMBEDDING_SERVER_API_KEY`) は変えない。受ける側が鍵を持ち、呼ぶ側が Bearer で送る形で、もうこの方針と同じになっている。表の行ではなく、バックエンドのあるノードにしか置かない。
- 移行のコードは書かない。古い env に `FS_AI_INTERNAL_API_TOKEN` が残っていても読まない。セットアップの表に無い名前を TOML に書くと、セットアップが止まる (今の規則のまま)。

## 進捗

| 段 | 内容 | 状態 |
| --- | --- | --- |
| 1a | 全系統の行が `api_key` を取る (`ai_backends::traits` の `fields`、`takes_key` を消す)。行が送る鍵は `AiEndpoint::api_key_to_send` 1 つ (`openai`/`anthropic` だけ env の予備) | ✅ |
| 1b | AI サービスへの呼び出しを行から作る (`AiService::for_row`・Ollama・whisper の文字起こし・下ろす指示・写真のインデックス)。鍵があれば `Authorization: Bearer` | ✅ |
| 1c | `FS_AI_INTERNAL_API_TOKEN` を消す (`Clients`・`AppContext`・死活・ベンチマーク・インデックスワーカー)。番人の試験を「行の鍵はその行の URL にだけ行く」に置き換える | ✅ |
| 2a | ai-worker: 照合を消す・127.0.0.1 で待つ・`load_image(path)` を消す | ✅ |
| 2b | whisper: 照合を消す・127.0.0.1 で待つ | ✅ |
| 3a | ゲートウェイ: `AI_GATEWAY_API_KEYS` で `Authorization: Bearer` を照合し、上流には渡さない。無ければ作る | ✅ |
| 3b | ループバックの番: AI サービスのポートは root・rag-index・caddy だけ | ✅ |
| 3c | セットアップから `FS_AI_INTERNAL_API_TOKEN`・`AI_WORKER_HOST`・`WHISPER_SERVICE_HOST` を消す。AI ノードの秘密は `AI_GATEWAY_API_KEYS`。最後の表示に鍵の置き場所と行の例 | ✅ |
| 4a | 設定画面: 全行に鍵の欄。「空なら送らない」の説明。公開アドレスの注意 (トークンの前提) を消す | ✅ |
| 5a | 文書: setup.md・architecture.md・ai-service-protocols.md (認証と本文の規則)・rag-deploy.toml.example・settings-reference.toml | ✅ |
| 6a | 試験: cargo (rag-core と fs の関係する試験)・pytest・vitest・セットアップの検査 | ✅ |
| 6b | dev で確かめる: 鍵なしのローカルの行で OCR・whisper・Ollama が動く。ゲートウェイが鍵なし・違う鍵を断り、正しい鍵で通す。ほかの uid からローカルの AI のポートにつながらない | ✅ |

## この方針に入れないもの

調査 §4 の「複数の RAG-System で 1 つの AI バックエンドを使うときに起きること」は、ここでは変えない。

- RAG-System をまたいだ優先度。
- 別の RAG-System の unload でモデルが下りること。
- 音源分離が全体で同時に 1 件であること。

どれも鍵とは別の判断になる。AI バックエンドの中に優先度つきの待ち行列を持たせるか、unload を呼び出し元ごとに数えるかを、利用者に聞いてから決める。残りは [ai-backend-api-keys-remaining-2026-10-28.md](../../research/done/ai-backend-api-keys-remaining-2026-10-28.md) (research)。

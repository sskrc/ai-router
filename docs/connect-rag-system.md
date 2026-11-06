# RAG-System からつなぐ

RAG-System ([sskrc/RAG-System-2](https://github.com/sskrc/RAG-System-2)) は AI の動作を一切行いません。AI の機能 (チャット・埋め込み・OCR・顔・画像埋め込み・文字起こし・読み上げ・音源の分離・高解像度化・画像と音楽の生成) は、すべてこの AI-Router が行い、RAG-System は **URL とトークン**だけを持って呼びます。AI-Router は RAG-System のコンテナには入りません (別のコンテナ、別の機械でもよい)。

つなぐのに要るのは、次の 3 つです。

| 値 | 何か | どこで決まるか |
| --- | --- | --- |
| URL | AI-Router の公開 URL | この AI-Router の `AI_ROUTER_PUBLIC_URL` (既定 `http://<PUBLIC_BIND_ADDRESS>:28090`) |
| 呼び出し用のトークン (`rag-system`) | RAG-System のサーバーが AI-Router を呼ぶ | セットアップが作る (`AI_ROUTER_RAG_TOKENS = true`) |
| インデックス用のトークン (`rag-index`) | RAG-System のインデックスのワーカーが呼ぶ。インデックスが呼ぶモデルだけを使える短い範囲 | 同上 |

## トークンを取り出す

トークンは秘密です。AI-Router のコンテナの `/etc/ai-router/tokens/` に、root の 0600 で置いてあります (データベースにはハッシュだけがある)。セットアップの完了の表示には出しません。取り出すのは、AI-Router を入れたホストで、次のコマンドです。

```bash
# RAG-System の設定にそのまま書ける 3 行 (端末か、自分で決めた 0600 のファイルへ)
./ai-router-setup.sh tokens --env [--dev]
#   AI_ROUTER_URL=http://127.0.0.1:28090
#   AI_ROUTER_TOKEN=air_...             (rag-system)
#   AI_ROUTER_WORKER_TOKEN=air_...      (rag-index)

# 1 つだけ
./ai-router-setup.sh tokens rag-system
./ai-router-setup.sh tokens rag-index
```

ファイルに書くなら、先に 0600 で作っておきます (`install -m 0600 /dev/null rag-ai-router.env && ./ai-router-setup.sh tokens --env > rag-ai-router.env`)。コマンドの履歴・ログ・git に残さないでください。

## RAG-System に渡す

RAG-System の設定 (TOML) に、上の 3 つを書いて、RAG-System のセットアップを流し直します (キーの名前は RAG-System の文書が正です。2026-11-07 の時点では次の名前)。

```toml
AI_ROUTER_URL = "http://127.0.0.1:28090"
AI_ROUTER_TOKEN = "air_..."
AI_ROUTER_WORKER_TOKEN = "air_..."
# AI-Router が別の機械の平文 http のときだけ (トークンと内容が暗号化されずに流れる。信頼できる LAN だけ)
# AI_ROUTER_ALLOW_PLAINTEXT = true
```

- **同じ機械**に両方を置くときは、AI-Router の URL に、ホストの `PUBLIC_BIND_ADDRESS:AI_ROUTER_PORT` を使います (LXD の proxy が AI-Router のコンテナへ届ける)。コンテナの中の 127.0.0.1 ではありません (別のコンテナだから)
- **別の機械**から使うなら、TLS を終端するプロキシを AI-Router のホストの前に置き、`AI_ROUTER_PUBLIC_URL` をその `https://` の URL にします ([docs/setup.md](setup.md)「TLS で公開する」)

## つながったことを確かめる

```bash
curl -fsS <URL>/healthz                                                       # 開いている
curl -fsS -H "Authorization: Bearer <rag-system のトークン>" <URL>/v1/capabilities   # このトークンで使えるもの
```

`/v1/capabilities` が、このトークンで使えるモデル・サービス・ツールを答えます。RAG-System はこれを読んで、AI の機能を答えのとおりに出します。AI-Router が止まっている間は、RAG-System の AI の機能は出ず、ほかの機能は動き続けます。

## トークンの範囲

セットアップが作る 2 つのトークンの方針は [setup/lib/ai-services.sh](../setup/lib/ai-services.sh) の `ai_router_app_policy` と `ai_router_index_policy` にあります。

- `rag-system`: 全部の種類のサービス (llm・embedding・whisper・ocr・faces・clip・tts・separation・upscale・image-gen・music)、緊急度の高い順の枠 (背景の仕事は枠を取る)、ファイルの置き場 (AI-Router の置き場全体の半分まで)、AI-Router 自身のツール (agent・media・web・generate・code。ファイルと写真のツールは RAG-System のもの)。確認を飛ばす (`approval_mode: full`) のは、RAG-System のチャットの設定が決める
- `rag-index`: インデックスが呼ぶものだけ (llm・embedding・whisper・ocr・faces・clip)。AI-Router のツールもファイルの置き場も、確認を飛ばすこともできない
- どちらも管理者ではありません。管理 (トークンの発行・エンドポイントの表・束) は管理トークンで行います

方針を変えるときは、`ai_router_app_policy` / `ai_router_index_policy` を書き換えて `./ai-router-setup.sh apply-config` を流すと、既存のトークン (秘密はそのまま) に当て直します。

## 作り直す・無くしたとき

- トークンを無くした・漏れた: コンテナの中で `ai_router token revoke rag-system` (`rag-index`) してから `./ai-router-setup.sh` を流し直すと、作り直します。RAG-System の設定を新しいトークンに書き換えてください
- AI-Router のコンテナを作り直した (`AI_DATA_DIR` を使っていない): データベースが消えるので、トークンも作り直しです
- RAG-System だけを作り直した: AI-Router は何もしなくてよい。トークンも同じものを使えます

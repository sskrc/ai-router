# アプリをつなぐ

AI-Router は、AI の機能 (LLM (チャットサーバーも呼び手の 1 つ)・埋め込み・OCR・顔・画像埋め込み・文字起こし・読み上げ・音源の分離・高解像度化・画像と音楽の生成・動画と 3D のメッシュの生成) を、**URL とトークン**だけで呼べる形で出します。つなぐアプリは、AI-Router のコンテナには入りません (別のコンテナ、別の機械でもよい)。アプリごとのつなぎ方 (どの設定のキーに書くか) は、アプリの側の文書が正です。ここには、AI-Router の側のことを書きます。

つなぐのに要るのは、次の 2 つです。

| 値 | 何か | どこで決まるか |
| --- | --- | --- |
| URL | AI-Router の公開 URL | この AI-Router の `AI_ROUTER_PUBLIC_URL` (既定 `http://<PUBLIC_BIND_ADDRESS>:28090`) |
| トークン | アプリごとの鍵と、そのアプリに許す範囲 (方針) | セットアップが作る (`AI_ROUTER_APP_TOKENS`)、またはコンテナの中で `ai_router token create` で作る |

## トークンを作る

トークンの名前は運用者が付けます。方針は **型**から選びます。

| 型 | 使い道 | 範囲 |
| --- | --- | --- |
| `app` | アプリのサーバーが、自分の仕事で AI-Router を呼ぶ | 全部の種類のサービス (llm・embedding・whisper・ocr・faces・clip・tts・separation・background-removal・upscale・image-gen・video-gen・mesh-gen・dialogue・music・search)、緊急度の高い順の枠 (背景の仕事は枠を取る)、ファイルの置き場 (AI-Router の置き場全体の半分まで) |
| `index` | アプリの背景のワーカー (インデックスなど) が呼ぶ。信頼の低いプロセスに渡す短い範囲 | モデル・埋め込み・OCR・顔・CLIP・文字起こしだけ。ファイルの置き場は持てない |

どちらも管理者ではありません。管理 (トークンの発行・エンドポイントの表・束) は管理トークンで行います。方針は [setup/lib/ai-services.sh](../setup/lib/ai-services.sh) の `ai_router_app_policy` と `ai_router_index_policy` にあります。

**音声対話** (`GET /v1/dialogue`、WebSocket。別の機械の `haru-server` の行が要る。[backends/haru-server.md](backends/haru-server.md)): `app` の型の方針は `dialogue` を許します (`index` は許しません。**すでに作ったトークンの方針は `apply-config` で当て直すまで変わりません**)。呼ぶ側は Rust の `ai-router-client` の `RouterClient::dialogue` が、呼び手の `reqwest::Client` で upgrade して張ります。メッセージの形・上限・エラーは [api/reference.md](api/reference.md#316-音声対話-get-v1dialogue)。

**動画と 3D のメッシュ** (`POST /v1/jobs` の `kind: "video"`・`"mesh"`。別の機械のエンジン `hyperflow`・`triposr`・`trellis2` の行が要る。[docs/ai-router.md](ai-router.md#別の機械のエンジン-tts-wrappertriposrtrellis2hyperflow)): `app` の型の方針は `video-gen`・`mesh-gen` を許します (`index` は許しません)。トークンの方針にこの 2 つが無ければ、その種類のジョブは `403 service_not_allowed` で、`GET /v1/capabilities` の `services` にも出ません。**すでに作ったトークンの方針は、型の方針を書き換えても変わりません**。`./ai-router-setup.sh apply-config` を流して当て直します (秘密はそのまま。下の「方針を変える・作り直す・無くしたとき」)。自分で作ったトークンは、方針の `services` に `video-gen`・`mesh-gen` を足して `ai_router token set-policy` で当て直します ([docs/ai-router.md](ai-router.md#token-set-policy))。呼び手が古い `ai-router-client` (v0.4.0 以前) のままだと、この 2 つが入った `capabilities` を読めません。先に呼び手を替えてください ([README の「v0.5.0 の変更」](../README.md#v050-の変更-v040-から))。

### セットアップに作らせる

設定ファイルの `[router]` に `AI_ROUTER_APP_TOKENS` を書きます (`<名前>:<型>` をカンマで区切る)。書いたら、`./ai-router-setup.sh` か `./ai-router-setup.sh apply-config` を流します。

```toml
[router]
AI_ROUTER_APP_TOKENS = "my-app:app,my-app-index:index"
```

トークンは AI-Router のコンテナの `/etc/ai-router/tokens/<名前>` に、root の 0600 で置かれます (データベースにはハッシュだけがある)。セットアップの完了の表示には出しません。取り出すのは、AI-Router を入れたホストで、次のコマンドです。

```bash
./ai-router-setup.sh tokens [--dev]            # 名前と型の一覧
./ai-router-setup.sh tokens my-app [--dev]     # 1 つだけ (端末か、自分で決めた 0600 のファイルへ)
```

ファイルに書くなら、先に 0600 で作っておきます (`install -m 0600 /dev/null my-app.token && ./ai-router-setup.sh tokens my-app > my-app.token`)。コマンドの履歴・ログ・git に残さないでください。

### 自分で作る

`AI_ROUTER_APP_TOKENS` を使わず、コンテナの中で作ってもかまいません。方針は JSON のファイルで渡します ([docs/ai-router.md](ai-router.md) の方針の表)。

```bash
lxc exec -T <コンテナ> -- ai_router token create --name <名前> --policy <方針のファイル>
```

## アプリに渡す

アプリの設定に、URL とトークンを書いて、アプリを流し直します。

- **同じ機械**に両方を置くときは、AI-Router の URL に、ホストの `PUBLIC_BIND_ADDRESS:AI_ROUTER_PORT` を使います (LXD の proxy が AI-Router のコンテナへ届ける)。コンテナの中の 127.0.0.1 ではありません (別のコンテナだから)
- **別の機械**から使うなら、TLS を終端するプロキシを AI-Router のホストの前に置き、`AI_ROUTER_PUBLIC_URL` をその `https://` の URL にします ([docs/setup.md](setup.md)「TLS で公開する」)
- 平文の http で別の機械から呼ぶと、トークンと内容が暗号化されずに流れます。信頼できる LAN だけにしてください

## つながったことを確かめる

```bash
curl -fsS <URL>/healthz                                                  # 開いている
curl -fsS -H "Authorization: Bearer <トークン>" <URL>/v1/capabilities     # このトークンで使えるもの
```

`/v1/capabilities` が、このトークンで使えるモデル・サービス (と、その死活・上限) を答えます。アプリはこれを読んで、AI の機能を答えのとおりに出せます。AI-Router が止まっている間は、アプリの AI の機能が使えないだけで、ほかの機能は動き続けます。

## エージェントの CLI をつなぐ

Claude Code などのエージェントの CLI は、アプリの設定ではなく、環境変数で AI-Router に向けます。`ANTHROPIC_BASE_URL` に AI-Router の URL、`ANTHROPIC_AUTH_TOKEN` にアプリのトークン、`ANTHROPIC_MODEL` と `ANTHROPIC_SMALL_FAST_MODEL` に `GET /v1/models` の `id` を書きます。CLI の WebSearch は、AI-Router のサーバー側の `web_search` が受けます。その条件 (トークンの方針の `services` に `search`、ツールを呼べる行、SearXNG) と、確かめたこと・確かめていないこと、Open Design の位置づけは、[docs/ai-router.md の「エージェントの CLI を向ける」](ai-router.md#エージェントの-cli-を向ける)にあります。

**確かめた範囲** (2026-11-08、dev、Claude Code 2.1.319・Ollama の `qwen3:1.7b` の行): Claude Code は、最初の要求の `messages` に `role: "system"` のメッセージを入れます。AI-Router はこれを受け (段 W7。前は `400 invalid_message` で断っていた)、中継なしで、ファイルを読む道具を使う会話と、WebSearch を使う会話が、答えまで続きました。既定の betas のままでは、この小さなモデルは WebSearch を呼びませんでした (`CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS=1` では呼んだ)。ほかのモデルの行・ほかの CLI は確かめていません。

## つなぐアプリの例

[RAG-System](https://github.com/sskrc/RAG-System-2) (ファイル共有と、その中身の検索・AI チャット) は、このつなぎ方の例です。設定のキー・トークンの置き場・画面は、RAG-System の文書が正です (つなぐ側の文書は、つなぐ側のリポジトリが持ちます)。AI-Router の側から見ると、次の形です。

- トークンは 2 つ作ります。サーバー用に型 `app`、インデックスを作る背景のワーカー (ファイルを読む、信頼の低いプロセス) 用に型 `index` です (`AI_ROUTER_APP_TOKENS = "<名前>:app,<名前>:index"`)。2 つは別のもので、ワーカーにはアプリのトークンを渡しません。
- `GET /v1/capabilities` を読んで、AI の機能を答えのとおりに出します。
- インデックスのワーカーは、キャプション・OCR・文字起こし・顔・画像のベクトル・埋め込みを、窓 (`batch`) の下で頼みます。検索の問い合わせの埋め込みは `interactive` です。埋め込みのモデルは、ほかのモデルと同じに使うときだけ載るので、アイドル (600 秒) のあとの最初の 1 件は数秒遅れます。呼び手の時間切れは数秒より長く取り、埋め込みの窓が `204` なら頼み直してください ([ai-router.md](ai-router.md#埋め込みを常駐から外したこと-呼び手への影響))。
- ファイルのジョブ (高解像度化・音源の分離・読み上げ・画像と音楽の生成・動画と 3D のメッシュ) はジョブの API で頼みます。チャット (ターンのループ・呼び手のツール) は AI-Router の仕事ではなく、RAG-System (`sskrc/RAG-System-2`) が持ちます。RAG-System のサーバーが、自分の AI-Router のトークンで LLM を呼びます。

呼び手の側の作り方 (何をどのクラスで頼むか・届かないときの扱い) は、[docs/ai-router.md の「アプリからつなぐ」](ai-router.md#アプリからつなぐ-ai-router-client) にあります。

## 方針を変える・作り直す・無くしたとき

- 方針を変える: `ai_router_app_policy` / `ai_router_index_policy` を書き換えて `./ai-router-setup.sh apply-config` を流すと、`AI_ROUTER_APP_TOKENS` のトークンに (秘密はそのまま) 当て直します
- トークンを無くした・漏れた: コンテナの中で `ai_router token revoke <名前>` してから `./ai-router-setup.sh` を流し直すと、作り直します。アプリの設定を新しいトークンに書き換えてください
- AI-Router のコンテナを作り直した (`AI_DATA_DIR` を使っていない): データベースが消えるので、トークンも作り直しです
- アプリだけを作り直した: AI-Router は何もしなくてよい。トークンも同じものを使えます

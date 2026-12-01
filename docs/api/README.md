# AI-Router API 文書

AI-Router が呼び手 (アプリ・RAG-System・AI エージェント) に提供する API とサービスの文書の目次です。管理画面の「文書」から読めるように (`GET /admin/docs`、段 R3)、1 ファイルが 1 ページに当たる単位で書いています。

読む人: 人・AI エージェント (どちらも)。

## どれを読むか

| 読みたいこと | 文書 | 読む人 |
| --- | --- | --- |
| まず呼んでみる (認証 → モデル一覧 → チャット → 画像・音声・ジョブ → エラー) | [quickstart-for-agents.md](quickstart-for-agents.md) | エージェント・人 |
| 全ルートの表・要求の欄・応答・エラー code・上限 | [reference.md](reference.md) | エージェント・人 |
| 語の意味 (行・束・窓・クラス・方針 …) と、管理画面での呼び名の対応 | [glossary.md](glossary.md) | 人・エージェント |
| 管理 API (`/admin/*`): トークン・エンドポイントの表・束・GPU の状況、これから入るモデル一覧の取得・アンロード・ベンチマーク・文書 | [admin-api.md](admin-api.md) | 運用者・管理を自動化するエージェント |

## AI-Router が提供するもの (一覧)

AI-Router は、LLM と AI サービスの振り分け・GPU の割り振り・ジョブ・Web 検索を、URL とアクセストークンだけで呼べる形で出すサーバーです。エージェント (チャットのハーネス・ターン API・短いトークン・組み込みツール・MCP) は持ちません。チャットは RAG-System (`sskrc/RAG-System-2`) のものです。

| 提供するもの | 道 | 使うトークンの系統 |
| --- | --- | --- |
| LLM (OpenAI 互換・Anthropic 互換。ストリーム・ツールの呼び出し・画像・思考) | `POST /v1/chat/completions`・`POST /v1/messages`・`GET /v1/models` | `llm` |
| 埋め込み | `POST /v1/embeddings` | `embedding` |
| 文字起こし・読み上げ | `POST /v1/audio/transcriptions`・`POST /v1/audio/speech` | `whisper`・`tts` |
| 画像の生成 | `POST /v1/images/generations` | `image-gen` |
| 画像の読み取り (OCR・顔・画像のベクトル) | `POST /v1/ocr`・`/v1/faces`・`/v1/clip/image`・`/v1/clip/text` | `ocr`・`faces`・`clip` |
| 画像の背景を消す (BiRefNet) | `POST /v1/images/background-removal` (答えは PNG) | `background-removal` |
| Web 検索 | `POST /v1/search` (と、Anthropic の形のサーバー側の `web_search`) | `search` |
| 長い仕事 (音源の分離・音楽とカバー・高解像度化・動画・3D メッシュ) | `POST /v1/jobs` (入力は本文、進み具合と出力は同じ接続の応答) | `separation`・`music`・`upscale`・`video-gen`・`mesh-gen` と、方針の `jobs` |
| 裏の処理の許可 (窓) | `/v1/windows` | (`concurrency.batch`) |
| 使えるものの答え | `GET /v1/capabilities`・`GET /v1/engines` | — |
| 管理 | `/admin/*` | 管理トークン |

共通のもの: 認証 (`Authorization: Bearer air_…`)・トークンの方針・クラス (`X-AI-Priority`)・GPU の順番待ち・エラー code。

## 読み方の注意

- 文書の中の相対リンクは、リポジトリの `docs/` の中の位置です。管理画面でコピーして貼るときは、リンク先にある内容に頼らなくても呼べるように、必要なことを本文に書いています (深い仕様だけ [ai-router.md](../ai-router.md) へのリンクにしています)。
- 値 (上限・既定) は実装の既定です。運用者が設定で変えていることがあります。トークンごとの値は `GET /v1/capabilities` の `token` が答えます。
- 呼び手が使う `ai-router-client` (Rust のクライアント) と、アプリからのつなぎ方は [ai-router.md の「アプリからつなぐ」](../ai-router.md#アプリからつなぐ-ai-router-client) と [connect-apps.md](../connect-apps.md)。インストールは [setup.md](../setup.md)。
- 各バックエンド種類が背後の API に求める仕様 (自分でバックエンドを作る人向け) は [ai-service-protocols.md](../ai-service-protocols.md) です。

## 関連する文書

| 文書 | 中身 |
| --- | --- |
| [ai-router.md](../ai-router.md) | AI-Router の実装の全体: 設定・死活・順番待ち・窓の選び方・サーバー側の `web_search`・途中の `system` ・別の機械のエンジン |
| [ai-features.md](../ai-features.md) | AI 機能の全体と、エンドポイントの行の欄 |
| [connect-apps.md](../connect-apps.md) | トークンの型 (`app`・`index`) とアプリへの渡し方 |
| [setup.md](../setup.md) | インストーラ |
| [ai-service-protocols.md](../ai-service-protocols.md) | バックエンドが AI-Router に対して話す約束 |

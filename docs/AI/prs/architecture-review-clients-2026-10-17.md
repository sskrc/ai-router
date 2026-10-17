# HTTP クライアントを宛先の種類ごとの Clients にし、トークンをクライアントに任せた (段 H10、2026-10-17)

方針: [architecture-review-2026-10-16.md](../plan/open/architecture-review-2026-10-16.md) の段 H10 (AR-34)。前の段: `architecture-review-chat-state-2026-10-17.md`。

本番のコードには、クライアントを作る所が 15 か所あった (static のクライアントが 4 つ、呼ぶ所ごとの builder、`Client::new`)。リダイレクトを止めていたのは一部だけだった。`X-Internal-Token` は既定のヘッダに載せる作りなのに、要求ごとに手で付ける所が 22 あり、多くは同じトークンを二重に付けていた。トークンを引数で渡す関数もあり、チャットは `&None` を渡していた。ヘッダの名前は 25 か所に文字列で書かれ、定数は使われていなかった。

## 変えたこと

### `common::http::Clients`

- 宛先の種類ごとに 1 つ。処理ごとにトークンを渡して 1 回作る (`Clients::new`・`from_env`)。どれもリダイレクトに従わない。タイムアウトは要求ごとに付ける。
  - `ai`: AI サービス (Ollama・yomitoku・face・clip・whisper)。AI のトークンを全部の要求に載せる。
  - `backend`: 自分のバックエンド (インデックスのワーカーから)。全権のトークンを載せる。
  - `support`: AI サービスでないもの (SearXNG・Qdrant・埋め込みのサーバー)。トークンなし (SD-45)。
  - `office`: Collabora の内部の経路。`FS_COLLABORA_ACCEPT_INVALID_CERTS=1` のときだけ証明書を確かめない。
  - `external`: 第三者 (Google・ジオコーダ・LLM の API と OpenAI 互換のサーバー)。トークンなし。
  - `identity`: ID プロバイダ (OIDC)。ライブラリがクライアントをそのまま使うので、要求の全体を 10 秒で区切る。
- Google Drive のマウントは別のスレッドで動くブロッキングのクライアントで、`common::http::drive_client` が作る。
- ヘッダの名前は `INTERNAL_TOKEN_HEADER` の 1 つ。受け取る側 (`api::util`・whisper のサービス) もこれで読む。

### 使う側

- `AppContext.clients` が `ai_client`・`support_client` に代わった。
- 手でトークンを付けていた所を全部やめた: 起動時のベンチマーク・チャットの状態・サービスの死活・clip・写真のインデックスのワーカー・GPU のグループの退避 (`unload_service`・`unload_group_endpoints` はトークンの引数をなくした)・whisper のサービスへの送信・メディアの順番待ちの借り受け (`RemoteGate`)。「トークンが無ければ無効」の判定はそのまま。
- static のクライアントを消した: OIDC (`clients.identity`)・地名 (`clients.external`。User-Agent と 5 秒は要求ごと)・埋め込みのサーバー (`clients.support`、引数で渡す)・OpenAI 互換 (`clients.external`。チャットでは `openai_*` の関数がチャットの文脈を受ける)。
- Collabora の状態と cool.html の中継は `clients.office`。Google の OAuth のコードの交換は `PendingSignIns` が持つ `clients.external` (セットアップのサーバーは自分の `Clients` から渡す)。RAG の照合のワーカーの Qdrant への問い合わせは `clients.support`。
- インデックスのワーカーは `RuntimeConfig` が `Clients` を持つ。`BackendClient` はトークンでなくクライアントを受ける (自分のバックエンドには `backend`、yomitoku には `ai`)。`QdrantClient` と埋め込みは `support`、whisper の子プロセスへの問い合わせは `ai`、OpenAI 互換は `AiServices.external`。トークンを引数で渡していた所 (`service_reachable` など) は引数をなくした。
- whisper のサービスは、自分が起こす whisper-server への問い合わせに、トークンの無い AI クライアントを使う。

### 番人の試験

- `clients_are_made_here_and_the_token_header_is_named_here` (common/http.rs): 本番のコードで、common/http.rs の外にクライアントの組み立て (`Client::builder()`・`Client::new()`、ブロッキング版も) とヘッダの名前の文字列があると落ちる。
- `the_ai_client_is_used_for_ai_services_only` は `clients.ai` を見る形にし、AI クライアントを使うファイルの表を今の 14 ファイルにした。
- インデックスのワーカーの `only_run_takes_the_client_with_the_full_token`: 全権のトークンのクライアント (`clients.backend`) を取るのは `run` の 2 か所 (API のクライアントとメディアの順番待ち) だけ。

## 確かめたこと

- 全体の試験 (Rust 1521 件)・clippy・バイナリの check が通った。
  - 宛先の種類ごとに何が送られるかを、自前のサーバーで確かめる試験: `ai` は AI のトークン、`backend` は全権のトークン、ほかの 4 つは何も載せない。
- dev に入れて確かめた。
  - サービスの死活: コア・Office・Qdrant・埋め込み・Ollama・whisper・yomitoku・face・clip・OpenAI 互換の 1 行が operational (down の 2 行は、コンテナから届かない Tailscale の先で、変更の前からのもの)。
  - チャットの状態で AI ワーカーが operational、Ollama が使える。Office の状態と cool.html の中継が 200。
  - 写真の検索 (clip の問いのベクトル)、チャットのターンが最後まで流れる。
  - Google の OAuth のコールバックがトークンの交換まで進む。
  - インデックスのワーカー: メディアの順番待ちを借りる設定ができ、写真 (キャプション・OCR・埋め込み・登録) と文書 (分割・埋め込み・登録) が最後まで進んだ。置いたファイルは消した。
- 本物の Google Drive では確かめていない (資格情報がない)。Drive のクライアントはリダイレクトに従わなくなった。

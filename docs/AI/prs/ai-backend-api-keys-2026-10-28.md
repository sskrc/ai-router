# AI バックエンドの鍵を「受ける側が持ち、行ごとに書く」形にした (2026-10-28)

調査は [ai-backend-api-keys-2026-10-28.md](../research/done/ai-backend-api-keys-2026-10-28.md)、方針は [ai-backend-api-keys-2026-10-28.md](../plan/done/ai-backend-api-keys-2026-10-28.md)。
残り (1 つの AI バックエンドを複数の RAG-System で使うときの判断) は [ai-backend-api-keys-remaining-2026-10-28.md](../research/open/ai-backend-api-keys-remaining-2026-10-28.md)。

クラスタで 1 本の `FS_AI_INTERNAL_API_TOKEN` (`X-Internal-Token`) を消した。
代わりに、OpenAI の API と同じ形にした。受ける側 (AI ノードのゲートウェイ) が鍵を持ち、呼ぶ側はエンドポイント表の行ごとに鍵を書く。

## 変えたこと

### バックエンド (Rust)

- **どの行も `api_key` を持つ。** 鍵は系統ごとの項目 (`RowField::ApiKey`・`ServiceTraits::takes_key`) から外し、service・URL・group と同じ「どの行にもある欄」にした。`normalize_ai_endpoints` は、どの系統の行の鍵も残す。
- **行が送る鍵は `AiEndpoint::api_key_to_send` 1 つ** (旧 `bearer_token`)。行の鍵を使い、`openai` と `anthropic` の行だけは空なら env (`OPENAI_API_KEY`・`ANTHROPIC_API_KEY`) を使う。
- **鍵はその行の URL にだけ行く。**
  - `common::http::with_api_key` が `Authorization: Bearer` を付け、`common::http::RowServer` (URL・クライアント・鍵) が全部の要求をそこで作る。
  - `AiService` (`AiService::for_row`) と `Ollama` は `RowServer` の上に立つ。`openai_compat::request` も同じ helper を使う。
  - Anthropic は今までどおり `x-api-key`。
- **`Clients::ai` は既定のヘッダを持たない。** `Clients::new` の引数は、自分のバックエンド用の全権のトークンだけになった。
  - `AppContext::ai_internal_token` を消した。
  - 死活の巡回とベンチマークが「トークンが無いと無効」としていた判定も消した。
- **行から作るように直した呼び出し口:**
  - ベンチマーク (OCR・顔・CLIP・whisper の設定は `AiService` を持つ。重いサービスの項目は行を持つ)。
  - 死活の巡回 (`Probe::AiService` は行の鍵を持つ)。
  - インデックスワーカーの OCR と文字起こし (`process_*_batch` は行の `AiService` を受ける)。
  - 写真のインデックス (`PhotoIndexAiClient::for_row`)。
  - チャットの音声・動画。
  - 読み上げ・分離・生成・吹き替え。
  - GPU グループを空ける `unload_service`。
  - `transcribe_via_whisper_service` (`AiService` を受ける)。
- **whisper サービスは照合をやめ、127.0.0.1 でだけ待ち受ける** (`WHISPER_SERVICE_HOST` を消した)。
- **番人の試験を置き換えた。**
  - 「AI のトークンは AI サービスにだけ」を、「資格情報を持つクライアントはバックエンド用だけ。行の鍵はその行の要求にだけ」(`only_the_backend_client_carries_a_credential_and_a_key_is_its_rows`) に置き換えた。
  - AI のクライアントを使うファイルの一覧は、有界読みの試験が使うので残した (`the_files_that_use_the_ai_client_are_listed`)。

### AI サービス (Python)

- **ai-worker は照合をやめた。** `require_internal_token` と全ルートの `X-Internal-Token` の引数を消し、127.0.0.1 でだけ待ち受ける (`AI_WORKER_HOST` を消した)。
- 分離のエンジンの子に環境を渡すとき、トークンを抜く処理が要らなくなった。
- どこからも呼ばれていなかった `photo_input.load_image(path)` を消した。サービスは要求の本文だけを読む。

### セットアップ

- **`AI_GATEWAY_API_KEYS` (カンマ区切り)。**
  - ゲートウェイを開くノードの秘密で、無ければそのノードで作る (`!secret:36`)。AI ノードはこれ 1 つだけを持つ。ゲートウェイを開かないフルノードは持たない (`role_secret_names`)。
  - 形は `ai_gateway_api_keys` が確かめる。b64token の文字だけを通し、空なら止める。
- **Caddy のゲートウェイ。**
  - `@unauthorized not { header Authorization "Bearer <鍵>" ... }` で鍵を確かめ、合わなければ 401 にする。鍵が複数なら、同じ欄の `header` を並べる (どれかに合えば通る)。
  - `header_up -Authorization` で、鍵を上流に渡さない。
- **ループバックの番。** ai-worker のモードと Whisper サービスのポート (8601〜8606) に繋げるのは、root・rag-index・caddy だけにした (`ai_local_service_ports`)。サービス自身の rag-ai は外した。
- `FS_AI_INTERNAL_API_TOKEN`・`AI_WORKER_HOST`・`WHISPER_SERVICE_HOST` を、設定の表・env ファイル・止める検査・最後の表示・許可リストから消した。
- AI ノードの最後の表示は、鍵の置き場所と `Authorization: Bearer` の curl の例になった。

### 設定画面

- 鍵の欄を全部の行に出す。説明は系統で 3 つに分けた。
  - 既定: `Authorization: Bearer`、空なら送らない。
  - `openai`: 空なら `OPENAI_API_KEY`。
  - `anthropic`: `x-api-key`、空なら `ANTHROPIC_API_KEY`。
- 公開のアドレスに向けた行への注意 (「内部トークンが送られる」) を消した。どの行も他人の鍵を運ばない。
- サービスを替えても鍵は落とさない。鍵は URL のもの。

### 文書

- `docs/setup.md`・`docs/architecture.md`・`docs/ai-service-protocols.md` (認証と「本文だけを読む」約束)・`rag-deploy.toml.example`・`docs/settings-reference.toml` (作り直した)。

## 実装中に見つけて直したこと

- **apply-config が Kokoro と分離を再起動していなかった。** `config_reader` は `ai-worker.env` の読み手を系統 (`family == ai-worker`) で選んでいた。tts と separation の系統のモードも同じファイルを読むので、動きの元 (`runtime == ai-worker`) で選ぶようにした。dev で、この 2 つだけが古いコードのまま 403 を返していて見つかった。
- **ゲートウェイを開かないノードで、設定の書き出しが止まった。** `write_settings_env` が、ノードの役割で持たない秘密 (未設定) を `set -u` の下で読んでいた。未設定は空として書く。
- **`src/services/clip.rs` が、AI のクライアントを使うファイルの一覧に無かった。** 一覧に足した。
- **バックエンドのポートに繋げる利用者から rag-ai を外した。** 理由だった「AI のトークンで通る 1 本のルート」(worker-config) は 10-17 に消えていて、今回 AI サービスは鍵も持たなくなった。

## 確かめたこと

- **cargo test --workspace --lib**
  - rag-core は 329 件が全部通った。
  - fs は 1,528 件が通り、1 件が落ちた。落ちたのは `api::shares::public_upload_revalidation_tests` のどれかで、回ごとに違う試験が落ちる。単独なら 6 件すべて通る (負荷で揺れる試験)。
- **cargo clippy --workspace --all-targets**: 今回の変更からの警告は 0 件 (`ani_cursor.rs`・`subtitle_translate.rs` の 2 件は前からある)。
- **ai-worker の unittest**: 129 件すべて通った。
- **フロント**
  - tsc は通った。ESLint (`Config/AiBackends`) は 0 件。
  - vitest は 2,105 件のうち 2,103 件が通った。
  - 落ちた 2 件のうち `modalDialogs` は負荷の下での時間切れで、単独なら通る。もう 1 件の `styleConventions` は `PersonDetailView.tsx` で、3c0b7aba (10-27) から落ちている。今回の変更とは関係しない。
- **セットアップ**
  - `scripts/check-settings-registry.sh` は全部 OK。
  - フルノード (ゲートウェイあり・なし) と AI ノードの render が通った。
  - shellcheck は、ホストにも dev にも入っていないので流していない。`bash -n` は通った。
- **dev (rag-system-dev)。** バイナリを作り直し、`apply-config --dev rag-dev.toml` で当て直してから次を見た。
  - env ファイルに `FS_AI_INTERNAL_API_TOKEN` が無い。
  - AI サービスの 6 つのポートは、どれも 127.0.0.1 で待ち受ける。root と caddy からは鍵なしで 200 になる。rag-ai と nobody は接続の段で断られる (curl の exit 7)。
  - バックエンドの死活の巡回で、鍵なしのローカルの行が全部 up になった (Ollama・whisper・yomitoku・face・clip・kokoro・separator)。
  - レンダーしたゲートウェイの部分で、Caddy を caddy の利用者として一時的に立て、本物のサービスの前に置いた。
    - 鍵なしと違う鍵は 401、正しい鍵は 200 だった。2 つ目の鍵も通った。前方一致だけの鍵 (`key`、`key-one2`) は 401 だった。
    - 上流には `Authorization` が届かない。
  - 表に一時的な行を 2 つ足し、死活の巡回の結果を見た。正しい鍵の行 (kokoro) は up、違う鍵の行 (separator) は `HTTP 401` で down になった。見たあと行は消し、ほかの行の鍵が残っていることも確かめた。

## 次のセットアップで確かめること・運用者がすること

- **AI ノードの設定から `FS_AI_INTERNAL_API_TOKEN` を消す。** 表に無い名前なので、残っているとセットアップが止まる。代わりに、AI ノードで作られた `AI_GATEWAY_API_KEYS` の値を、メインノードの設定画面の行の「API キー」に書く。
- ホストの `*.secrets.env` に残った `FS_AI_INTERNAL_API_TOKEN` の行は、読まれるだけで、どこにも書かれない (害は無い)。
- dev はゲートウェイを開いていない (`AI_GATEWAY_ENABLED` は入れるものの設定で、apply-config では変えられない)。本物の AI ノードの入れ直しで、ゲートウェイの Caddyfile がそのまま読まれることは、まだ見ていない。

## あとで直した文書 (同じ日)

上の「文書」で直し漏れていた箇所が、古いトークンの説明のまま残っていた。古い名前を `git grep` で探し直して直した。

- `docs/ai-features.md`
  - 表の `api_key` の列 (「`openai` と `anthropic` の行だけ」→ どの行も)。
  - ゲートウェイの登録 (`X-Internal-Token` 必須 → 鍵を行の `api_key` に書く)。
  - AI のクライアントの段落 (「常に `X-Internal-Token` を付ける」→ 行の鍵をその行にだけ)。
  - ai-worker の節 (「内部トークンで保護」→ 鍵を見ず、127.0.0.1 と nftables)。
  - OpenAI 互換の節の「内部トークンはその行に送らない」を消した。
- `docs/architecture.md`
  - 図の ai-worker の注記を直した。
  - 「サービス間の呼び出しは `X-Internal-Token`」を「ワーカーからバックエンドへの呼び出し」に絞った。
- `docs/setup.md`: Caddy の行の「トークン検証」を「`AI_GATEWAY_API_KEYS` の鍵の検証」にした。
- インデックスワーカー (`rag_index_worker/mod.rs`) のコメント。キャプションの Ollama がゲートウェイを通れるのは、行ごとの `LlmServer` が行の鍵を持つから。
- 方針 `chat-features-remaining-2026-10-24.md` の項目 6 (公開のアドレスの行に内部トークンが付く → 警告)。前提が無くなり、警告も消したことを書き足した。

残っている `X-Internal-Token` は、どれもワーカーとバックエンドの間の `FS_INTERNAL_API_TOKEN` の話で、正しい。

## 気づいたこと (直していない)

- 無認証の dev では、管理者の `GET /api/fs/config` がエンドポイント表の行の鍵をそのまま返す。設定画面が鍵の欄に値を入れるため。伏せているのはセットアップの画面だけ。これまでは openai と anthropic の行だけだったが、今後はどの行も鍵を持ちうる。

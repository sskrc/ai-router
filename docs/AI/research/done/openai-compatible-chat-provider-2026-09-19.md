# チャット / キャプション LLM を Ollama 以外 (OpenAI 互換 API) に切り替えられるか — 依存の棚卸し (2026-09-19)

調査だけ。どう足すかの判断は [plan/done/openai-compatible-chat-provider-2026-09-19.md](../../plan/done/openai-compatible-chat-provider-2026-09-19.md)、実装は [prs/openai-compatible-chat-provider-2026-09-20.md](../../prs/openai-compatible-chat-provider-2026-09-20.md) (2026-09-20 に全段完了)。

## 調べたこと

きっかけは 2 つ。(1) llama.cpp 系の独自アーキテクチャ (Ternary Bonsai 2 など) は Ollama では動かず、
`llama-server` を自分で立てるしかない。(2) 同じ口で ChatGPT / Gemini / Claude のクラウドモデルも使いたい。
「インストールには含めず、外部の OpenAI 互換 API へ**切り替える**」形で足せるかを、
コード側の Ollama 依存を全件数えて確かめた。外部 API 側の仕様は 2026-09-19 に一次ソース (公式ドキュメント) で確認した。

## 1. Ollama を呼んでいる場所 (全件)

バックエンド (Rust) に Ollama クライアントが **2 組**ある。チャット側
[`ai_chat/ollama.rs`](../../../../apps/backend-rs/src/ai_chat/ollama.rs) (573 行) と
インデックス側 [`rag_index_worker/ollama.rs`](../../../../apps/backend-rs/src/workers/rag_index_worker/ollama.rs) (728 行)
で、`show` / `pull` / `ensure_*_available` / ビジョン判定はほぼ同じ実装の複製。

| Ollama エンドポイント | 何に使うか | 呼び元 |
| --- | --- | --- |
| `POST /api/chat` (NDJSON ストリーム、`tools`) | エージェントループの 1 ステップ | [`ollama_chat_once`](../../../../apps/backend-rs/src/ai_chat/ollama.rs#L338) ← [`runtime.rs:120`](../../../../apps/backend-rs/src/ai_chat/runtime.rs#L120) |
| `POST /api/chat` (非ストリーム、メッセージに `images`) | チャット添付画像・`inspect_file` の画像解析 | [`attachments.rs:163`](../../../../apps/backend-rs/src/ai_chat/attachments.rs#L163) ← attachments.rs:71 / 116、[`fs_helpers.rs:970`](../../../../apps/backend-rs/src/ai_chat/fs_helpers.rs#L970) |
| `POST /api/chat` (非ストリーム、`images`) | 索引時の画像キャプション・動画フレームキャプション | [`analyze_image_with_ollama`](../../../../apps/backend-rs/src/workers/rag_index_worker/ollama.rs#L314) ← ollama.rs:396、[`video.rs:188`](../../../../apps/backend-rs/src/workers/rag_index_worker/video.rs#L188) |
| `POST /api/chat` (`think: false`、応答の `eval_count` / `eval_duration`) | 起動ベンチマークの tokens/sec | [`run_ollama_benchmark`](../../../../apps/backend-rs/src/ai_chat/startup_benchmarks.rs#L878) |
| `POST /api/chat` (`messages: []`, `keep_alive: 0`) | モデルの即時アンロード | [`unload_ollama_model`](../../../../apps/backend-rs/src/workers/rag_index_worker/ollama.rs#L514)、[`photo_index_worker.rs:1222`](../../../../apps/backend-rs/src/workers/photo_index_worker.rs#L1222) |
| `POST /api/show` | モデルの存在確認・`context_length`・ビジョン対応判定 | [`ensure_ollama_model_available`](../../../../apps/backend-rs/src/ai_chat/ollama.rs#L231) (60 秒キャッシュ)、[`resolve_num_ctx`](../../../../apps/backend-rs/src/ai_chat/ollama.rs#L61)、[`ollama_show_response_supports_images`](../../../../apps/backend-rs/src/ai_chat/ollama.rs#L72)、インデックス側の同名関数 |
| `POST /api/pull` | 無いモデルを自動 pull (30 分タイムアウト) | [`ollama_pull_model`](../../../../apps/backend-rs/src/ai_chat/ollama.rs#L183) と同名のインデックス側 |
| `GET /api/ps` | 常駐モデル一覧: チャットの `model_loading` → `inference` 表示、アンロード完了待ち、隣接サービスの追い出し | [`spawn_model_status_poller`](../../../../apps/backend-rs/src/ai_chat/runtime.rs#L942)、[`loaded_ollama_models`](../../../../apps/backend-rs/src/workers/rag_index_worker/ollama.rs#L530)、[`unload_all_ollama_models`](../../../../apps/backend-rs/src/workers/rag_index_worker/ollama.rs#L561)、photo_index_worker.rs:1225 |
| `GET /api/version` | 死活監視 | [`probe_ollama`](../../../../apps/backend-rs/src/ai_chat/status_payload.rs#L7) (`/ai/status`)、[`service_health.rs:219`](../../../../apps/backend-rs/src/api/service_health.rs#L219) (`/system/services`)、[`service_reachable`](../../../../apps/backend-rs/src/workers/rag_index_worker/mod.rs#L358) |

フロントエンドは Ollama を直接呼ばない。バックエンドの応答の中の `ollama` キーと文字列 `'ollama'` に依存している (§7)。

### 1.1 Ollama 固有のワイヤ形式

**リクエスト側**

- `options.temperature` / `options.num_ctx` (OpenAI 形式に `num_ctx` は無い。llama-server は起動時 `-c` で固定)
- `keep_alive` (アンロード制御)、`think` (ベンチマークのみ)
- メッセージの `images: [base64]`。**`role: "user"` だけでなく `role: "tool"` にも付けている**
  ([`tool_result_message`](../../../../apps/backend-rs/src/ai_chat/prompt.rs#L203))。OpenAI 形式は tool メッセージに画像を持てない
- `assistant` 履歴の `tool_calls[].function.arguments` を**オブジェクト**で入れている
  ([`assistant_message_from_reply`](../../../../apps/backend-rs/src/ai_chat/prompt.rs#L50))。OpenAI 形式は JSON **文字列**

**レスポンス側**

- `message.content` / `message.thinking` / `message.tool_calls[].function.arguments` (オブジェクト) / `done`
- `eval_count` / `eval_duration` (ベンチマーク)

**既に OpenAI 形式と同じもの**

- ツール定義 [`native_tool_schema`](../../../../apps/backend-rs/src/ai_chat/schema.rs#L394) は `{"type":"function","function":{name,description,parameters}}`
- tool メッセージ [`tool_message`](../../../../apps/backend-rs/src/ai_chat/prompt.rs#L77) は `tool_call_id` を持つ (`tool_name` / `name` も併記)
- [`parse_tool_call`](../../../../apps/backend-rs/src/ai_chat/ollama.rs#L504) は `arguments` がオブジェクトでも文字列でも受ける

つまりエージェントループの**会話部分は 9 割 OpenAI 形**で、Ollama 固有なのはモデル管理 (show / pull / ps / keep_alive) と
`num_ctx`、`thinking` の置き場、画像の置き場、ベンチの指標。

## 2. 「プロバイダ」スイッチは既にあるが死んでいる

`ai_chat_provider` / `ai_caption_provider` は設定チェーンの全段に通っている —
[`common/config.rs:162`](../../../../apps/backend-rs/src/common/config.rs#L162) (env `AI_CHAT_PROVIDER` / `AI_CAPTION_PROVIDER`)、
[`app_config.rs:28`](../../../../apps/backend-rs/src/common/app_config.rs#L28)、`config_store.rs:119`、`api/config.rs:279`、
`bootstrap/setup.rs:349`、`main.rs:272`、`async-setup.sh:308-309` (`cb` 列)、`docs/settings-reference.toml:456`。
だが**値で分岐しているコードは 0 件**。`grep -rn ai_chat_provider` は保存と往復だけで、
[`status_payload.rs:386`](../../../../apps/backend-rs/src/ai_chat/status_payload.rs#L386) は `"provider": "ollama"` を決め打ちで返す。
値は `"ollama"` 以外を入れても何も起きない。

## 3. エンドポイント表は閉集合で、グループは「GPU 1 枚」の意味を持つ

[`AI_ENDPOINT_SERVICES = ["ollama","whisper","yomitoku","face","clip"]`](../../../../apps/backend-rs/src/common/config.rs#L14)。
[`parse_ai_endpoints`](../../../../apps/backend-rs/src/common/config.rs#L24) は表に無い `service` の行を**黙って捨てる**。
フロント側にも同じ定数がある ([`types/config.ts:31`](../../../../apps/frontend-web/src/types/config.ts#L31))。

チャットは常に**先頭の ollama 行** ([`chat_ollama_endpoint`](../../../../apps/backend-rs/src/common/config.rs#L123))。
この関数はチャット本体のほか、GPU 優先権のグループ決定 ([`chat_gpu_group`](../../../../apps/backend-rs/src/ai_chat/runtime.rs#L813)、
[`tasks.rs:510`](../../../../apps/backend-rs/src/api/tasks.rs#L510))、インデックス側の既定 URL
([`rag_index_worker/config.rs:107`](../../../../apps/backend-rs/src/workers/rag_index_worker/config.rs#L107)) にも使われている。

グループの意味論 (`docs/ai-features.md` §排他):

- 同じグループの行は同時に走らない。バッチ開始時にスロットを取り、**隣の行へ unload を送ってから**自分のモデルを載せる
  ([`unload_group_endpoints`](../../../../apps/backend-rs/src/workers/rag_index_worker/ollama.rs#L448))
- チャットは開始時にグループの優先権を立て、バッチはアイテム境界で止まって全部 unload する
  ([`pause_for_interactive_gpu`](../../../../apps/backend-rs/src/workers/rag_index_worker/ollama.rs#L480))
- チャットは `queue_wait` を出しながらバッチが譲るのを待つ ([`wait_for_gpu_slots`](../../../../apps/backend-rs/src/ai_chat/runtime.rs#L921))

GPU を使わない外部 API をこの表に**そのまま**入れたときに起きること (方針で扱う):

- `gpu1` に入れると、チャットのたびにローカルのバッチが止まり unload される。外部 API はその GPU を使っていないので無意味
- [`spawn_model_status_poller`](../../../../apps/backend-rs/src/ai_chat/runtime.rs#L942) は `GET /api/ps` を **0.5 秒間隔で最大 240 回**叩いて
  `model_loading` を出し続ける。外部 API に `/api/ps` は無いので常に「未ロード」扱いになり、最初のトークンが来るまで
  120 秒間クラウド API を叩き続ける (表示はトークン到着で上書きされるので見た目は崩れない)
- `unload_all_ollama_models` は `/api/ps` が空になるまで 30 回待つ。`/api/ps` が 404 なら `loaded` は空と解釈されて即抜ける (偶然無害)

## 4. 埋め込みは既に OpenAI 互換で動いている

[`run_llama_embedding_server`](../../../../apps/backend-rs/src/common/embedding_native.rs#L275) は常駐 `llama-server` の
`POST {url}/v1/embeddings` に `{input, encoding_format: "float", embd_normalize: 2}` を送る (`embd_normalize` は llama.cpp 拡張)。
応答パーサ [`parse_json_embedding_vectors`](../../../../apps/backend-rs/src/common/embedding_native.rs#L26) は
OpenAI 形 (`data[].embedding`)、Ollama 形 (`embeddings`)、単数形 (`embedding`) の 3 つを受ける。
サーバが無ければ `llama-embedding` バイナリを直接起動する。専用クライアント
([`llama_embedding_http_client`](../../../../apps/backend-rs/src/common/embedding_native.rs#L194)) で、内部トークンは付けない。

したがって「OpenAI 互換」はこのリポジトリにとって新しい話ではなく、チャットとキャプションだけが Ollama ネイティブに残っている。
なお埋め込みモデルの差し替え (クラウド埋め込み等) は Qdrant のコレクション (次元 `AI_VECTOR_SIZE`=1024、bge-m3) の作り直しを伴うので、
チャットの切り替えとは別の話。

## 5. 共有 HTTP クライアントは `X-Internal-Token` を常に付ける

[`common/http.rs:56`](../../../../apps/backend-rs/src/common/http.rs#L56) `ai_client_builder` は内部トークンを**既定ヘッダ**にする。
`state.ai_client` はチャット・ベンチ・監視の全部の Ollama 呼び出しに使われ、インデックス側は `embedding_client` を
「Ollama クライアント兼用」にしている ([`rag_index_worker/mod.rs:657`](../../../../apps/backend-rs/src/workers/rag_index_worker/mod.rs#L657))。

この設計は「Ollama が AI ゲートウェイの後ろにいても同じコードで動く」ためのものだが、同じクライアントで
`api.openai.com` を叩くと **`FS_AI_INTERNAL_API_TOKEN` が外部に送られる**。この値は未設定時
`FS_INTERNAL_API_TOKEN` (任意 uid を名乗れる万能鍵、remaining.md 12) にフォールバックする
([`ai_internal_api_token_from_env`](../../../../apps/backend-rs/src/common/http.rs#L39))。

## 6. 秘密 (API キー) の置き場所の先例

- `oidc_client_secret` は設定 DB (`config_store`) に入り、管理者専用の `GET /config`
  ([`api/config.rs:170`](../../../../apps/backend-rs/src/api/config.rs#L170)) でだけ返る。
  無認証の shell 設定 ([`PublicShellConfigResponse`](../../../../apps/backend-rs/src/api/config.rs#L146)) には入らない。
  フロントは `type="password"` (`UnifiedConfigForm.tsx:1172`)
- `ai_endpoints` (JSON 文字列) も `PublicShellConfigResponse` には**含まれない** = 管理者専用
- env 経由の秘密は `*.secrets.env` (`git-update.sh` が `*.env` の追加を拒否する)。`rag-deploy.toml` の `[env]` は表に無い名前を自由に置ける
- 設定レジストリ検査 `scripts/check-settings-registry.sh` は「コードが読むのに表に無い env」「env 名を実行時に組み立てる呼び出し」を落とす。
  例外は `scripts/settings-registry-allow.txt` に理由付きで書く

## 7. フロントの Ollama 決め打ち

| 場所 | 内容 |
| --- | --- |
| [`Dashboard.tsx:294-298`](../../../../apps/frontend-web/src/components/Dashboard/Dashboard.tsx#L294) / 443-491 / 727-733 / 828-832 | `/ai/status` の `ollama` キーを読んで「Ollama」カードを出す。`/system/services` 側は表駆動なので新サービスは自動で並ぶ |
| [`UnifiedConfigForm.tsx:669-704`](../../../../apps/frontend-web/src/components/Config/UnifiedConfigForm.tsx#L669) | 「Ollama Runtime」節: `ollama_chat_model` / `ollama_vision_model` |
| [`UnifiedConfigForm.tsx:924`](../../../../apps/frontend-web/src/components/Config/UnifiedConfigForm.tsx#L924) / 938 | エンドポイント表の新規行は `service: 'ollama'` 固定。ヒント文「Chat always uses the first ollama entry」 |
| `BenchmarkCard.tsx:158` / `benchmarkPerformance.ts:55` / `Dashboard.tsx:671` | ベンチ項目 `case 'ollama'` |
| [`AIChat.tsx:2735`](../../../../apps/frontend-web/src/components/AIChat/AIChat.tsx#L2735) | SSE の `status.stage` (`queue_wait` / `model_loading`) の表示。プロバイダには依存しない |
| i18n | `dashboard.services.ollama`、`dashboard.benchmarks.items.ollama`、`ai.ollama*` |

## 8. 外部 API 側の仕様 (2026-09-19 に一次ソースで確認)

### 8.1 llama-server (llama.cpp `tools/server`)

- `POST /v1/chat/completions`: SSE ストリーム、`tools` / `tool_choice` (モデル固有形式 + 汎用フォールバック)、
  `image_url` の content part (base64 data URI 可、`--mmproj` を積んだモデルで `modalities.vision: true` のとき)
- 思考は `message.reasoning_content` / ストリームでは `delta.reasoning_content`。`--reasoning-format` (`none` / `deepseek` / `deepseek-legacy`) で制御
- `GET /v1/models`: 積んでいるモデルの一覧。`meta.n_ctx_train` あり
- `GET /props`: `default_generation_settings.n_ctx` (実際のコンテキスト長)、`modalities.vision`、`is_sleeping`
- `GET /health`: ロード中 503、準備完了 200
- ルーターモード `--models-dir` / `--models-preset` / `--models-max` で複数モデルを載せ替えられる (ロード/アンロードの
  エンドポイントは README の抜粋では省かれていたので、使うなら実機で要確認)
- OpenAI 形式に無い拡張: `n_predict`、`cache_prompt`、`chat_template_kwargs`、`reasoning_effort`、応答の `timings.predicted_per_second`
- 出典: [tools/server/README.md](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)

### 8.2 OpenAI

- ネイティブ。ストリーム時のツール呼び出しは `delta.tool_calls[].{index, id, function.{name, arguments}}` で
  `arguments` が**断片**で届く。`index` でつなぎ合わせる必要がある。`finish_reason: "tool_calls"`
- 推論系モデルには `temperature` を受け付けないものがある (固定値 `0.2` を送ると 400)。`max_tokens` は `max_completion_tokens` へ移行中

### 8.3 Gemini (OpenAI 互換層)

- base URL `https://generativelanguage.googleapis.com/v1beta/openai/`。`chat/completions` / `embeddings` / `models`
- ストリーム、function calling、`image_url` base64、`reasoning_effort` (`minimal` を拒否するモデルあり)
- 思考は `extra_body.google.thinking_config.include_thoughts` を立てると**本文 (content) に混ざって**返る。別フィールドではない
- 「beta。非対応パラメータは黙って無視」
- 出典: [OpenAI compatibility | Gemini API](https://ai.google.dev/gemini-api/docs/openai)

### 8.4 Anthropic (OpenAI 互換層)

- base URL `https://api.anthropic.com/v1/`。ストリーム、`tools`、`image_url` base64、`tool_call_id` は対応
- **位置づけは「モデル比較・テスト用。本番向けの長期解ではない」**と明記
- system / developer メッセージは**先頭に集約・連結**される (途中に system を挟む設計は効かない)
- `reasoning_effort` は無視。思考は `extra_body.thinking` で有効化できるが、**思考テキストは返らない**
- `response_format` 無視、`temperature` は 0..1 に丸め、`n` は 1 固定
- `/v1/embeddings` は無い (Anthropic に埋め込み API が無い)
- 出典: [OpenAI SDK compatibility | Claude Docs](https://platform.claude.com/docs/en/api/openai-sdk)

### 8.5 Ollama 自身の `/v1`

Ollama も `/v1/chat/completions` を出しているが、`num_ctx` / `keep_alive` / `show` / `pull` / `ps` は通らない。
このリポジトリは §1 のとおりそれらに依存しているので、Ollama を `/v1` 経由に寄せると
自動 pull・コンテキスト長の自動決定・アンロード制御・ロード状態表示を全部失う。

### 8.6 Ternary Bonsai 2

PrismML の 1-bit / 3 値モデル。`Q1_0` は本家 llama.cpp にマージ済み、`Q2_0` も本家の CPU / Metal / Vulkan / CUDA で動くが、
**Ternary Bonsai 2 (`PTQ1_0` / `PQ2_0`) は PrismML フォーク (`prism` ブランチ) かそのプリビルドが必要**。
Ollama では動かない。「こちらでインストールせず、運用者が立てた `llama-server` の URL を登録する」という前提が正しい。
出典: [ggml-org/llama.cpp Discussion #22019](https://github.com/ggml-org/llama.cpp/discussions/22019)、
[prism-ml/Ternary-Bonsai-8B-gguf](https://huggingface.co/prism-ml/Ternary-Bonsai-8B-gguf)

## 9. 揃えないと壊れる差分

| 項目 | Ollama (今) | llama-server | OpenAI | Gemini 互換 | Anthropic 互換 |
| --- | --- | --- | --- | --- | --- |
| モデルの存在確認 | `/api/show` → 無ければ `pull` | `/v1/models` (1 件)、`/health` | `/v1/models` | `/v1/models` | 無い (400 で分かる) |
| コンテキスト長 | `/api/show` → `num_ctx` を送る | 起動時固定。`/props` で読める | 送れない (サーバ側) | 同左 | 同左 |
| ビジョン対応の判定 | `/api/show` の projector / capabilities | `/props.modalities.vision` | 判定手段なし (モデル名か試行) | 同左 | 同左 |
| 画像の渡し方 | `images: [b64]` (user / tool) | `content: [{type:"image_url", image_url:{url:"data:…"}}]` (user のみ) | 同左 | 同左 | 同左 |
| 思考の返り方 | `message.thinking` | `reasoning_content` | 返らない | 本文に混ざる (opt-in) | 返らない |
| ツール引数 | オブジェクト | 文字列 (ストリームは断片) | 同左 | 同左 | 同左 |
| アンロード | `keep_alive: 0` + `/api/ps` 待ち | 無い (ルーターモード or `--sleep`? 要確認) | 不要 | 不要 | 不要 |
| 死活 | `/api/version` | `/health` or `/v1/models` | `/v1/models` | `/v1/models` | `/v1/models` |
| ベンチ指標 | `eval_count` / `eval_duration` | `timings.predicted_per_second` or `usage` + 実時間 | `usage.completion_tokens` + 実時間 | 同左 | 同左 |
| `temperature` | `options.temperature` | 可 | 推論系は拒否 | 可 | 0..1 に丸め |
| system を途中に挟む | 可 | 可 (テンプレート次第) | 可 | 可 | 先頭に集約 |

## 10. 見つけた注意点 (直し方は plan に書く)

1. **内部トークンの漏出** (§5)。共有クライアントを外部 URL に向けると `FS_AI_INTERNAL_API_TOKEN` が出る。
2. **状態ポーラーがクラウド API を叩き続ける** (§3)。`/api/ps` 前提のループはプロバイダ別に止める必要がある。
3. **キャプションをクラウドに向けると索引が課金になる**。`tasks:ollama` キューは写真ライブラリ全件と動画の全フレーム
   (`AI_INDEX_VIDEO_FRAME_INTERVAL_SECONDS` ごと) を流す。チャットとキャプションのプロバイダが別スイッチになっているのは
   この点で正しい。
4. **ファイル本文が外へ出る**。`read_file` / `search_rag` の tool 結果、添付画像、`inspect_file` の画像は
   そのままモデルに渡る。クラウドを選ぶのは管理者の明示的判断であるべきで、UI 上でプロバイダが分かる必要がある。
5. **キュー名が `tasks:ollama`**。[`child_task(task, "ollama", …)`](../../../../apps/backend-rs/src/workers/rag_index_worker/mod.rs#L251) と
   `for model_queue in ["ollama", "yomitoku", "whisper"]` で「サービス名 = キュー名」。意味は「キャプション」。
6. **Anthropic の互換層はテスト用**と明記されている (§8.4)。思考も返らない。本気で使うなら Messages API のアダプタが別途要る。
7. **tool メッセージへの画像添付** (§1.1) は OpenAI 形式に対応物が無い。`inspect_file` が画像を返してモデルに直接見せる経路は
   変換が要る。
8. AI ゲートウェイ (Caddy) は `/ollama /yomitoku /face /clip /whisper` しか振り分けない。別ノードの `llama-server` を
   ゲートウェイ越しに使うにはルートの追加が要る (今回の「外部 API」の範囲外だが、AI ノード運用と組み合わせるなら出てくる)。

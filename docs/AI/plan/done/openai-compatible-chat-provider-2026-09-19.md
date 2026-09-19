# チャット / キャプションのプロバイダに OpenAI 互換 API を足す (2026-09-19)

元の調査: [research/done/openai-compatible-chat-provider-2026-09-19.md](../../research/done/openai-compatible-chat-provider-2026-09-19.md)。実装の記録: [prs/openai-compatible-chat-provider-2026-09-20.md](../../prs/openai-compatible-chat-provider-2026-09-20.md)。
以下「調査 §n」はその節番号。

## 判断

**やる価値がある。** 会話部分 (メッセージ・ツール定義・tool メッセージ・ツール呼び出しの解釈) は既に 9 割 OpenAI 形で
(調査 §1.1)、`ai_chat_provider` / `ai_caption_provider` という切替スイッチも設定チェーンに通っている (§2)。
手間の大半はモデル本体ではなく**運用グルー** — モデル管理 (show / pull / ps / keep_alive)、GPU グループの排他、
ロード状態表示、ベンチ、死活監視 — が Ollama 前提で書かれているのを、プロバイダ別に切るか no-op にすること。

決めたこと:

| 論点 | 判断 | 理由 |
| --- | --- | --- |
| インストールに含めるか | **含めない**。URL と鍵を登録するだけ | 依頼どおり。Ternary Bonsai 2 は PrismML フォークが要り、こちらで面倒を見ない方がよい (§8.6) |
| 既定を変えるか | **変えない** (`ollama` のまま) | 既存環境に影響を出さない |
| Ollama ネイティブ経路を残すか | **残す** | `/v1` に寄せると自動 pull・`num_ctx` 自動決定・アンロード・ロード表示を失う (§8.5) |
| 何種類足すか | 段 1〜6 は **`openai` 1 種** | llama-server / OpenAI / Gemini / Claude (互換層) を 1 つのアダプタで賄える。Anthropic ネイティブ (思考表示・キャッシュ) は後段 |
| 埋め込みを含めるか | **含めない** | 既に OpenAI 互換で動いていて (§4)、モデル差し替えは Qdrant コレクションの作り直しを伴う別件 |
| チャットとキャプションを別に切れるか | **別** (既存の 2 スイッチをそのまま生かす) | キャプションは全件バッチで、クラウドに向けると課金になる (§10-3) |

## 設計

### 設定

エンドポイント表 `ai_endpoints` に `service: "openai"` を足す。行の形:

```json
{"service": "openai", "url": "https://api.openai.com/v1", "group": "cloud", "api_key": "sk-..."}
```

- `url` は **OpenAI SDK の `base_url` と同じ規約** (バージョン区分まで含む)。以後 `/chat/completions` `/models` を後ろに付ける。
  llama-server なら `http://host:8080/v1`、Gemini なら `https://generativelanguage.googleapis.com/v1beta/openai`、
  Anthropic なら `https://api.anthropic.com/v1`。運用者が SDK の説明をそのまま写せる
- `api_key` は任意。ローカル llama-server は空。`ai_endpoints` は管理者専用の設定なので (§6) `oidc_client_secret` と同じ露出クラス。
  フロントは `service === 'openai'` の行だけ `type="password"` の欄を出す
- `group` は GPU を占有しないクラウドなら**専用名** (`cloud` など) にする。ローカル llama-server が GPU に載るなら `gpu1` 等、
  Ollama と同じグループに入れる (排他の対象になる)。UI のヒント文にこれを書く
- スイッチ `AI_CHAT_PROVIDER` / `AI_CAPTION_PROVIDER` の値域を `ollama | openai` と決める。`openai` のとき表の**先頭の openai 行**を使う
  (`chat_ollama_endpoint` と同じ「先頭」規約)
- モデル名は `OPENAI_CHAT_MODEL` / `OPENAI_VISION_MODEL` (空 = chat と同じ) を**新設**し、`ollama_*` はそのまま残す。
  切り替えても相手側のモデル名が消えないので、行きと戻りが 1 スイッチで済む
- `OPENAI_TEMPERATURE` (既定 `0.2`、空 = 送らない)。OpenAI の推論系モデルは `temperature` を拒否する (§8.2) ので逃げ道が要る

設定追加は 9 ファイルチェーン + レジストリ + ドキュメント: `common/config.rs` → `app_config.rs` → `config_store.rs` →
`api/config.rs` → `bootstrap/setup.rs` → `main.rs` → `types/config.ts` → `UnifiedConfigForm.tsx` → `async-setup.sh` の
`settings_table` (`cb` 列) → `docs/settings-reference.toml` → `rag-deploy.toml.example`。`scripts/check-settings-registry.sh` で閉じる。

### コード上の抽象

Ollama クライアントが 2 組に複製されている (§1) のを繰り返さない。ワイヤ層を 1 か所に置く:

- `common/openai_compat.rs` (新規): リクエスト組み立て、SSE 解析、ツール呼び出し断片の結合、メッセージ変換、エラー整形。
  `ai_chat` と `rag_index_worker` の両方から使う。`reqwest::Client` は**専用**に作る (内部トークンを付けない、
  `Authorization: Bearer` を行の `api_key` から付ける。§5 / §10-1)
- `ai_chat/provider.rs` (新規): `enum ChatProvider { Ollama, OpenAi }` を設定から解決し、
  `chat_once` / `analyze_image` / `image_model` / `model_supports_images` / `model_status_poller` / `health` / `benchmark` を
  プロバイダで振る。`runtime.rs:120` の `ollama_chat_once` 直呼びはここ経由に変える
- インデックス側は `select_caption_model` / `analyze_image_with_ollama` / `unload_group_endpoints` の 3 か所で振る。
  キュー名 `tasks:ollama` は**変えない** (§10-5。意味は「キャプション」だが、名前の変更はキューの移行になる)

### OpenAI 互換への写像

| 今 (Ollama) | OpenAI 互換で | 備考 |
| --- | --- | --- |
| `options.num_ctx` | 送らない | llama-server は起動時 `-c`。`/props` の `n_ctx` は表示用に読むだけ |
| `options.temperature` | `temperature` (`OPENAI_TEMPERATURE` が空なら省く) | |
| user の `images: [b64]` | `content: [{type:"text"}, {type:"image_url", image_url:{url:"data:<mime>;base64,…"}}]` | mime は既に呼び元が持っている |
| **tool の `images`** (`prompt.rs:203`) | tool メッセージは文字列のまま、直後に `role: user` で画像 part を持つメッセージを 1 つ足す | OpenAI 形式に対応物が無い (§10-7)。Ollama 経路は現状維持 |
| assistant 履歴の `arguments` オブジェクト | JSON 文字列化 | `assistant_message_from_reply` をプロバイダ別に |
| `message.thinking` | `delta.reasoning_content` / `message.reasoning_content` があれば `thinking` イベントに流す。無ければ出さない | llama-server のみ返す。OpenAI / Anthropic 互換は返らない (§9) |
| `message.tool_calls` (完成形) | `delta.tool_calls[]` を `index` で結合し、`finish_reason` まで待ってから `parse_tool_call` | `arguments` 断片の連結 |
| `done` | `data: [DONE]` | |
| `ensure_ollama_model_available` (show → pull) | `GET /models` に `id` があるか。**無くても止めない** (一覧を出さないプロキシがある)。400/404 の本文で「モデルが無い」を判定して分かりやすいエラーに | pull は無い |
| ビジョン判定 (`/api/show`) | llama-server は `/props.modalities.vision`。それ以外は「試して 400 なら非対応」として `OPENAI_VISION_MODEL` へ倒す | 判定 API が無い (§9) |
| `spawn_model_status_poller` (`/api/ps`) | llama-server は `/health` (503 = ロード中) を 1 回だけ見る。クラウドは即 `inference` | 240 回ポーリングを止める (§10-2) |
| `unload_*` / `keep_alive: 0` | `openai` 行には送らない (no-op) | ルーターモードのアンロードは後段 |
| `service_reachable` / `probe_ollama` / `Probe::OllamaVersion` | `GET /models` が **HTTP 応答を返せば**生きている (401 でも) | `service_health` は表駆動なので `Probe::HttpOk("/models")` を足すだけで並ぶ |
| ベンチ `eval_count / eval_duration` | `usage.completion_tokens` ÷ 実時間。llama-server は `timings.predicted_per_second` があれば優先 | |
| `status_payload` の `"provider": "ollama"` 決め打ち | 設定値を返す。`ollama` キーは残し、`chat_backend` を足す | Dashboard の互換 |

### 安全側の決め

- **鍵は `openai` 行にしか付けない**。`ollama` / ai-worker 行へは今までどおり内部トークンだけ
- **内部トークンは `openai` 行に絶対付けない** (専用クライアント)
- キャプションのプロバイダが `openai` で URL が https のとき、バッチ開始ログに件数と「外部 API へ送る」旨を WARN で出す。
  UI の設定欄にも「索引は全件バッチ。クラウドに向けると課金」の注記 (§10-3)
- チャット画面のどこかに現在のプロバイダとモデル名を出す (ファイル本文が外に出る先を管理者以外にも見せる。§10-4)。
  既に `/ai/status` の `models.chat` を読む箇所があるはずなので、そこに乗せる

## 段

### 段 1. 設定と表を通す

- [x] `AI_ENDPOINT_SERVICES` に `openai` (Rust / TS 両方)。`AiEndpoint` に `api_key: Option<String>` (`#[serde(default, skip_serializing_if)]`)
- [x] `chat_endpoint(spec, provider)` を足す (`chat_ollama_endpoint` はそのラッパに。呼び元の provider 付け替えは段 3 / 段 4 で各所を触るときに)
- [x] `OPENAI_CHAT_MODEL` / `OPENAI_VISION_MODEL` / `OPENAI_TEMPERATURE` を 9 ファイルチェーンに通す。`AI_CHAT_PROVIDER` / `AI_CAPTION_PROVIDER` の説明を「ollama | openai」に
- [x] `settings_table` 3 行、`settings-reference.toml`、`rag-deploy.toml.example` の `[ai]` に例 (llama-server / OpenAI / Gemini / Anthropic の 4 URL)
- [x] 検証: `scripts/check-settings-registry.sh` OK (a)(b)(c)、`cargo test --lib -- common::config` 5 件、`tsc` 0 件。管理画面の行追加は段 5 (UI) で見る。`parseAiEndpoints` は `api_key` を往復で保存するようにした (落とすと無関係な保存で鍵が消える)

### 段 2. ワイヤ層 `common/openai_compat.rs`

- [x] 専用 `reqwest::Client` (内部トークン無し、Bearer 任意)
- [x] `chat_completions(stream)`: SSE 行の解析、`delta.content` / `delta.reasoning_content` / `delta.tool_calls[index]` の結合、`[DONE]`
- [x] メッセージ変換: `images` → `image_url` part、tool の `images` → 後続 user メッセージ、`arguments` → 文字列
- [x] エラー整形: 401 (鍵)、404/400 (モデル名)、429 (レート)、それ以外は本文の `error.message`
- [x] `list_models()`、`props()` (llama-server 専用、失敗は無視)
- [x] 単体テスト (fixture): OpenAI のストリーム (ツール引数が 3 断片)、llama-server の `reasoning_content` 付きストリーム、Gemini の非ストリーム、`[DONE]` 無しで切れた場合
- [x] 検証: `cargo test --lib -- common::openai_compat` 11 件 (OpenAI 断片 3 つのストリーム / llama-server の reasoning_content + timings / 途中切断 / ストリーム中 error / Gemini 非ストリーム / メッセージ変換 / エラー文 / props)

### 段 3. チャットをプロバイダで振る

- [x] `ai_chat/provider.rs` (`ChatBackend` / `resolve_chat_backend` / `chat_once` / `analyze_image` / `resolve_image_model` / `chat_model_supports_images`) と `ai_chat/openai.rs`。`runtime.rs:120`、`attachments.rs:71/116`、`fs_helpers.rs:958-970` を経由に
- [x] `assistant_message_from_reply` / `tool_result_message` は触らず、送信時に `openai_compat::convert_messages` で写像 (Ollama 経路は無変更)
- [x] `spawn_model_status_poller` をプロバイダ別に (クラウドは `/health` 1 回で即 `inference`、llama-server は 503 の間だけ `model_loading`)
- [x] `ChatGpuPriorityGuard` / `wait_for_gpu_slots` / `tasks.rs` の既定グループは `resolve_chat_backend(...).group()` / `chat_endpoint(spec, provider).group`
- [x] `status_payload`: `models.chat/caption.provider` を設定値に、`chat_backend` と `openai` を追加。`ollama` プローブはどちらかのプロバイダが ollama のときだけ
- [x] `service_health`: `Probe::OpenAiModels` (`/models` に Bearer、専用クライアント) を `openai` 行に
- [x] 検証 (dev、llama-server b10087 cuda + `ggml-org/Qwen3-VL-2B-Instruct-GGUF:Q8_0`、`--jinja --reasoning-format deepseek`、`service: openai, url: http://127.0.0.1:8081/v1, group: gpu1`):
  (a) 「ルート直下を一覧して」→ `list_files` の tool_call がストリーム断片から組み立てられ、結果を踏まえた回答が token で流れた。`status` は `inference` 1 回だけ (ポーリング無し)。
  (b) 64×64 の合成 PNG を `image` data URL で添付 → `image_url` part で送られ「赤い背景に青い正方形」と返った。
  (d) 行を `https://api.openai.com/v1` + 偽鍵に向けて 1 往復 → `HTTP 401 Unauthorized: Incorrect API key provided … (API key rejected: check the endpoint row's api_key / OPENAI_API_KEY)` が chat のエラーと `chat_backend.error` の両方に出た。
  `/ai/status` の `models.chat` は `{provider: openai, model: qwen3-vl-2b, base_url}`。
- [x] (c) 思考のストリーム表示: `ggml-org/Qwen3-1.7B-GGUF:Q8_0` (port 8082) に切り替えて「23 × 17 は」→ `thinking` イベント 294 個 (723 文字) の後に `token` で「391」。`reasoning_content` → `thinking` の写像が効いている
- [ ] クラウド 1 社 (OpenAI か Gemini) の実鍵での (a) (b) は鍵が手元に無いので未実施。互換層の差分はワイヤ層のテスト (段 2) で押さえている

### 段 4. キャプション (インデックス側) をプロバイダで振る

- [x] `select_caption_model(client, flags)` がプロバイダで振る。`openai` なら `OPENAI_VISION_MODEL` (空なら `OPENAI_CHAT_MODEL`)。llama-server は `/props.modalities.vision` が false なら警告して見送り、他は無条件で採用し失敗はキャプション警告に
- [x] `analyze_image(client, flags, …)` が振る。OpenAI 側は `openai_compat::caption_image` (チャット側の画像解析と同じ関数) を `DEFAULT_IMAGE_CAPTION_TIMEOUT_SECONDS` で呼ぶ。`video.rs` のフレームも同じ経路
- [x] `unload_group_endpoints` / `unload_all_ollama_models` は `openai` 行を飛ばす (ai-worker の unload も送らない)。`process_ollama_batch` の unload は provider が ollama のときだけ。`service_reachable("openai")` は専用クライアントで `/models`
- [x] `photo_index_worker` の隣接追い出しも `openai` 行を飛ばす
- [x] クラウド宛 (https で私有アドレス以外) のキャプションはバッチ開始時に WARN (件数・モデル・URL)。`active_group_is_local_resource=false` の間は `pause_for_interactive_gpu` を no-op に (譲る GPU が無い)
- [x] `mod.rs` の "ollama" キューは `caption_provider.service()` の行を選ぶ (キュー名は `tasks:ollama` のまま、§10-5)
- [x] 検証: dev で `ai_caption_provider=openai`、`openai_vision_model=qwen3-vl-2b` にして JPEG 2 枚 (`benchmarks/upscale.jpg`、`Face.jpg`) をアップロード → `audit_logs` の `CAPTION` に `provider=openai; model=qwen3-vl-2b`、`COMPLETE` は `unit_types={"image_caption":1,"metadata":1}`。行が無いときは `no endpoint configured; releasing the batch service="openai"` で fail_task(retry) になることも確認 (下の注意)

**見つけた既存挙動 (この plan では直さない)**: バックエンドは起動時に env が「完全」(`FS_MOUNT_POINT` + `FS_API_PORT` + `RAG_DATA_DIR`) なら
`Config::load_from_env()` を **設定 DB に上書き保存**する (`main.rs` の `config_store.save(&config)`)。dev のように async-setup.sh が
全設定を env に書く構成では、管理画面で保存した `ai_endpoints` / `ai_chat_provider` / `openai_*` は**再起動で env の値に戻る**
(env に無い `ai_endpoints` は削除されて既定表に)。運用で永続化したいなら TOML (`AI_ENDPOINTS` / `AI_CHAT_PROVIDER` / `OPENAI_*`) に書く。
remaining.md に別項目として立てる。

### 段 5. ベンチ・ダッシュボード・設定 UI

- [x] `run_ollama_benchmark` はプロバイダ `openai` なら `run_openai_benchmark` (非ストリーム 1 往復、`timings.predicted_per_second` → `usage.completion_tokens ÷ 実時間`)。項目キーは ollama / openai
- [x] Dashboard: 旧「Ollama」カードは `chat_backend` を読み、プロバイダ名・モデル・URL を出す。`/system/services` の `openai` 行と ベンチ項目 `openai` にラベル
- [x] UnifiedConfigForm: 「チャット / キャプションのプロバイダ」カード (select ×2、クラウド課金の注記)、「OpenAI 互換ランタイム」カード (chat / vision / temperature)、エンドポイント行が `openai` のときだけ API キー (password) の 2 行目。openai に切り替えた行は group を `cloud` に既定、URL/グループのプレースホルダも切替。ヒント文を更新
- [x] i18n ja / en (`settings.ai.providers.options.openai`、`openai*`、`aiEndpointApiKey*`、`dashboard.services.openai`、`dashboard.benchmarks.items.openai`、キュー名 `キャプション (LLM)`)
- [x] チャット画面のプロバイダ表示は既存の `aiStatus.models.chat.provider/model` サブタイトルで済んでいる (バックエンド側が実値を返すようになった)
- [x] 検証: `tsc` 0 件・`eslint` 新規警告 0。headless Chromium (`/settings`, `/dashboard`) で、プロバイダ select ×2 (キャプション=openai で課金注記が橙)、Ollama / OpenAI 互換の 2 カード、エンドポイント表の openai 行の下に API キー欄、Dashboard の「RAG モデル」に `qwen3-vl-2b (openai)`、サービス・トポロジーに「OpenAI 互換 LLM ポート 8081 gpu1」が描けた。処理キューに `openai` 列が余計に出ていたので `enrich_queue_status` から外した (キューは `tasks:ollama` のまま)

### 段 6. ドキュメントと記録

- [x] `docs/ai-features.md` (キュー表・エンドポイント段落・unload・SSE ステージ・AI チャット節)、`docs/setup.md` (新節「チャット / キャプションを Ollama 以外にする」: 行の書き方 4 例、llama-server 起動例、Bonsai の注意、既存挙動の注意)、`docs/architecture.md` の図と status 説明、`docs/AI_Chat.md` の provider 行
- [x] `docs/AI/prs/openai-compatible-chat-provider-2026-09-20.md`
- [x] `remaining.md` W-25 (env が完全だと起動時に設定 DB を env で上書きする)
- [x] 調査を `research/done/` へ、この文書を `plan/done/` へ

## 後段 (この plan には入れない)

| 項目 | 何が要るか | なぜ後 |
| --- | --- | --- |
| Anthropic Messages API ネイティブ | 別アダプタ (`content` ブロック、`thinking` ブロック、`tool_use` / `tool_result`、prompt caching) | 互換層は「テスト用」と明記されており思考も返らない (§8.4) が、まず互換層で動くことを見てから |
| クラウド埋め込み | `/v1/embeddings` 宛先の切替 + Qdrant コレクションの再作成 + 全件再索引 | 次元とモデルが変わる。切替ではなく移行 |
| `openai` 行を複数 (行に `name`、スイッチで名前指定) | 表の行に識別子、スイッチの値域を `openai:<name>` に | 「先頭行」で始めて、同時に 2 社使う要望が出たら |
| llama-server ルーターモードでの load / unload | `/models` 系エンドポイントの確認と `unload_group_endpoints` への追加 | ローカル llama-server を Ollama と同じ GPU で排他運用するときに要る。README の抜粋では省かれていた |
| AI ゲートウェイに `/llama` ルート | Caddy 設定とサービス表 | 別ノードの llama-server をゲートウェイ越しに使う場合だけ (§10-8) |
| `tasks:ollama` → `tasks:caption` の改名 | キューの移行 (残タスクの読み替え) | 名前だけの問題。動作には影響しない |

## 進捗

| 段 | 内容 | 状態 |
| --- | --- | --- |
| 1 | 設定と表 (`openai` サービス、`api_key`、`OPENAI_*` 3 つ + `OPENAI_API_KEY`、レジストリ) | ✅ 2026-09-19 |
| 2 | ワイヤ層 `common/openai_compat.rs` + fixture テスト | ✅ 2026-09-20 |
| 3 | チャットのプロバイダ分岐 (ループ・画像・ポーラー・優先権・status・health) | ✅ 2026-09-20 (クラウド実鍵での確認だけ未実施) |
| 4 | キャプションのプロバイダ分岐 (選択・解析・unload no-op・WARN) | ✅ 2026-09-20 |
| 5 | ベンチ・Dashboard・設定 UI・i18n・プロバイダ表示 | ✅ 2026-09-20 |
| 6 | ドキュメントと prs、done へ移動 | ✅ 2026-09-20 |

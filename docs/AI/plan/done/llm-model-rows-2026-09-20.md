# LLM を「エンドポイント行 = 1 モデル」で何本でも登録し、RAG index はチェックで選び、チャットは切り替える (2026-09-20)

前段: [prs/openai-compatible-chat-provider-2026-09-20.md](../../prs/openai-compatible-chat-provider-2026-09-20.md) で
(実装の記録: [prs/llm-model-rows-2026-09-20.md](../../prs/llm-model-rows-2026-09-20.md))
`ai_chat_provider` / `ai_caption_provider` (ollama | openai) と、プロバイダごとに 1 つのモデル名 (`ollama_chat_model` /
`ollama_vision_model` / `openai_chat_model` / `openai_vision_model`) という形にした。これは設定画面として筋が悪い:
Ollama と OpenAI 互換を**それぞれ 1 つ**しか実質使えず、モデル名が行と別の場所にあり、チャットで切り替えられない。

## 方針

- **LLM の行 (`service: ollama | openai`) は 1 行 = 1 モデル**。行に `model` を持たせ、何本でも並べる (同じ URL に別モデルの行を複数、でよい)。
  whisper / yomitoku / face / clip の行は今までどおり (モデルの概念なし)。
- **RAG index (索引時キャプション) に使う行はチェックボックス** (`caption: true`)。複数チェック可。バッチは今の「同一サービスの複数行から
  空きグループの行を選ぶ」規則をそのまま「チェック済みの行から選ぶ」に読み替える。チェック 0 なら索引はキャプション無しで完了する (失敗にしない)。
- **チャットは切り替え式**。全 LLM 行がチャット画面のモデル切替に並び、1 行が既定 (`chat_default`、ラジオ)。選択はブラウザに残し、
  リクエストごとに `model_id` で送る。GPU 優先権のグループ・ロード状態表示・画像解析のモデルは、選んだ行から決める。
- **キュー**は変えない。キャプションのキューは `tasks:ollama` のまま (名前の変更はキューの移行)。グループ排他・unload・yield の意味論もそのまま。
  変わるのは「どの行を使うか」の選び方だけ。
- **DB**: 設定 DB は key-value で `ai_endpoints` は JSON 文字列なので、スキーマ変更は無い。行の形が増えるだけ。
  旧設定 (`ollama_chat_model` など 6 つ) は**読み込み時に行へ移行**して、以後は行だけを正とする。TOML / env の旧キーは互換のため受け続ける
  (未知キーは async-setup.sh がエラーにするので消せない)。
- **起動時の env → DB 上書き (remaining.md W-25) を直す**。行を管理画面で編集する設計にする以上、再起動で消えてはいけない。
  env が完全なとき、DB を捨てて env で保存するのをやめ、**env で Some の項目だけ DB に重ねる**。

## 行の形

```json
{"service":"ollama","url":"http://127.0.0.1:11434","group":"gpu1","model":"gemma4:e4b","id":"c1f2…","label":"Gemma 4 (ローカル)","chat_default":true}
{"service":"ollama","url":"http://127.0.0.1:11434","group":"gpu1","model":"llava:7b","id":"9a0b…","caption":true}
{"service":"openai","url":"http://127.0.0.1:8081/v1","group":"gpu1","model":"qwen3-vl-2b","id":"77de…","caption":true}
{"service":"openai","url":"https://api.openai.com/v1","group":"cloud","api_key":"sk-…","model":"gpt-5-mini","id":"e4a1…","temperature":""}
```

| フィールド | 対象 | 意味 |
| --- | --- | --- |
| `model` | LLM 行 | この行が出すモデル 1 つ (Ollama のモデル名 / `GET /models` の id)。空の LLM 行は候補に出ない |
| `id` | LLM 行 | 切替と保存用の識別子。UI が追加時に生成。無い行 (TOML 由来) は `sha256(service\|url\|model)` の先頭 12 桁で決定的に補う |
| `label` | LLM 行 | 表示名 (任意。既定は `model @ group`。グループがバックエンドを表す) |
| `caption` | LLM 行 | RAG index に使う (チェックボックス)。複数可 |
| `chat_default` | LLM 行 | チャットの既定 (ラジオ)。パース時に最初の true だけ残す。無ければ先頭の LLM 行 |
| `temperature` | openai 行 | 任意。空 = 送らない。旧 `OPENAI_TEMPERATURE` の後継 |
| `api_key` | openai 行 | 前段どおり |

旧設定からの移行 (LLM 行に `model` が 1 つも無いときだけ発動):
ollama 行 → `ollama_chat_model` の行 (先頭行に `chat_default` = 旧 `ai_chat_provider == ollama`) と、`ollama_vision_model` が別名なら
その行 (先頭行に `caption` = 旧 `ai_caption_provider == ollama`)。openai 行も同様に `openai_*` から。
移行は `resolve_app_config` の出口で毎回かける (冪等。行に model が付いた時点で何もしなくなる)。

## API

- `GET /ai/status`: `models.chat = {provider, model, base_url, id, label, available: [{id, label, service, model, url, group, caption, chat_default}]}`、
  `models.caption = {provider, model, selected: [...]}` (先頭がダッシュボード互換用)。`chat_backend` は既定行のプローブ。
- `POST /ai/chat`: `model_id` (任意)。無ければ既定行。
- `POST /ai/chat/activity`: `{model_id}` (任意 JSON)。スタンバイのグループを選んだ行から取る。
- `GET /system/services`: 同じ (service, url) の LLM 行は 1 プローブにまとめ、`models: [...]` を付ける。

## 段

### 段 1. 行の形と移行、起動時マージ

- [x] `AiEndpoint` に `model` / `id` / `label` / `caption` / `chat_default` / `temperature`。`parse_ai_endpoints` で正規化 (id 補完、`chat_default` は 1 つ、非 LLM 行のフィールド落とし、モデル無し行は既定になれない)
- [x] `LlmModel` ビューと `llm_models` / `default_chat_model` / `caption_models` / `find_llm_model`
- [x] `migrate_legacy_llm_rows(rows, legacy)` を `resolve_app_config` / `app_config_from_env` の出口で適用 (api/config.rs `migrate_llm_rows`)。単体テスト 4 件 (正規化・id の決定性・移行 4 パターン・overlay)
- [x] 起動時: env が完全でも DB を読み、`Config::overlay(db, env)` (JSON で null 以外を重ねる) で保存。W-25 の本体
- [x] 検証: dev を再起動して行が残った (段 2 の検証と同時)

### 段 2. チャットの切替

- [x] `ChatRequest.model_id`、`resolve_chat_backend(state, model_id)` は行 (`selected_chat_model` = 指定 id → `chat_default` → 先頭) から `ChatBackend` を作る。Ollama 行は `num_ctx` 自動決定も今どおり。行が 1 つも無ければチャットは設定を促すエラー
- [x] 画像解析のモデル: `resolve_image_model(state, model_id)` が選んだ行 → チェック済み行 → 全行の順でビジョン対応の行 (`/api/show` / `/props` / 名前) を返し、`analyze_image(state, row, …)` がその行で解析。`dispatch_tool` → `analyze_original_file` に `chat_model_id` を通した
- [x] `chat_activity` が `{model_id}` を受け、優先権・`queue_wait`・ロード状態ポーラーのグループとモデルを選んだ行から取る。`tasks.rs` の既定グループは `default_chat_group`
- [x] `/ai/status`: `models.chat.available` (全行) と `models.caption.selected` (チェック済み)、`chat_backend` は既定行のプローブ、`ollama` / `openai` は各サービスの先頭行。ベンチは既定行。`/system/services` は同 (service, url) の行を 1 プローブにまとめ `models` を付ける
- [x] 検証: dev で gemma4 (ollama, 既定) / llava (ollama, caption) / qwen3-vl-2b (llama-server, caption) の 3 行。`/ai/status.available` に 3 行、`model_id` = qwen 行で「私は Qwen」、gemma 行で Ollama が `model_loading` → 回答、存在しない id は既定行へ。バックエンド再起動後も 3 行が残った (W-25 解消)

### 段 3. 索引 (キャプション) の行選択

- [x] `RemoteFlags` を `caption_candidates: Vec<LlmModel>` + `active_caption: Option<LlmModel>` に。旧 `ollama_* / openai_* / caption_provider` を消した (`/config` の行から `caption_models` で組む)
- [x] `mod.rs` の "ollama" キュー: 候補 = チェック済み行。到達可能 → ビジョン対応 (`caption_row_supports_images`: Ollama は `/api/show`、llama-server は `/props`、クラウドは信用) → 空きグループのスロット、の順で 1 行選び `active_caption` に。候補 0 はスロット無しで `process_ollama_batch` に渡し「キャプション無し」で完了
- [x] `select_caption_model` / `analyze_image` / unload / `service_reachable` は `active_caption` の行 (service ごと) を使う。同 (service, url) の unload は 1 回に
- [x] 検証: dev で llama-server 行だけチェック → JPEG をアップロード → `running a batch endpoint=http://127.0.0.1:8081/v1`、`CAPTION provider=openai; model=qwen3-vl-2b`。全行のチェックを外す → `ANALYZE caption_generation=disabled`、`COMPLETE unit_types={"image_ocr":1,"metadata":1}`。ワーカーの行表は 30 秒ごとの再読込なので、変更直後のアップロードは旧行 (llava) を選び pull が始まった (30 秒の話。prs に記録)

### 段 4. 画面

- [x] 設定: エンドポイント表を LLM 行対応に (model / 表示名、RAG index チェック、チャット既定ラジオ、openai の temperature と API キー)。前段の 3 カード (プロバイダ select / Ollama / OpenAI ランタイム) を消した。行追加と LLM 行への切替で `id` を `randomUUID()` で採番
- [x] AI チャット: ヘッダの副題をモデル切替 (`<select>`、`available` の全行。RAG index の印は付けない: 索引の設定でチャットとは無関係) に。`localStorage` `aiChat.modelId` に保存、`/ai/chat` と `/ai/chat/activity` に `model_id`
- [x] Dashboard: RAG モデル欄に「RAG index: llava:7b (ollama), qwen3-vl-2b (openai)」、サービス一覧の LLM 行はモデル名チップ
- [x] i18n ja / en (前段で足した `providers*` / `openai*` / `ollama*Runtime*` の 17 キーを削除、`endpoint*` 5 キーと `chat.modelSwitcher` / `dashboard.overview.captionModels` を追加)
- [x] 検証: `tsc` 0 件・`eslint` 新規警告 0。headless Chromium で `/settings` (3 行のモデル表) と `/chat` (ヘッダに「gemma4:e4b @ 127.0.0.1:11434」の切替) を確認。Dashboard は段 3 のデプロイ後に見る

### 段 5. ドキュメントと記録

- [x] `settings_table` の旧キー 7 つ (`OLLAMA_CHAT_MODEL` / `OLLAMA_VISION_MODEL` / `OPENAI_CHAT_MODEL` / `OPENAI_VISION_MODEL` / `OPENAI_TEMPERATURE` / `AI_CHAT_PROVIDER` / `AI_CAPTION_PROVIDER`) の説明を「旧: 行に model が無いときだけ行を合成するために読む」に。`AI_ENDPOINTS` の説明に行のフィールド。`settings-reference.toml` 再生成、`rag-deploy.toml.example` の `[ai]` は行の例に。`docs/ai-features.md` / `setup.md` / `AI_Chat.md` を行ベースの説明に
- [x] `remaining.md` W-25 は解消として本文を消した (番号は再利用しない)
- [x] `docs/AI/prs/llm-model-rows-2026-09-20.md`、この文書を `plan/done/` へ

## 進捗

| 段 | 内容 | 状態 |
| --- | --- | --- |
| 1 | 行の形と移行、起動時マージ (W-25) | ✅ 2026-09-20 |
| 2 | チャットの切替 (`model_id`) | ✅ 2026-09-20 |
| 3 | 索引の行選択 | ✅ 2026-09-20 |
| 4 | 画面 (設定表 / チャット切替 / Dashboard) | ✅ 2026-09-20 |
| 5 | ドキュメントと prs | ✅ 2026-09-20 |

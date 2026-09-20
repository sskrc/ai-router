# LLM を「エンドポイント行 = 1 モデル」で何本でも登録し、RAG index はチェックで選び、チャットは切り替える (2026-09-20)

方針: [plan/done/llm-model-rows-2026-09-20.md](../plan/done/llm-model-rows-2026-09-20.md)。
前段 (同日): [openai-compatible-chat-provider-2026-09-20.md](openai-compatible-chat-provider-2026-09-20.md)。

前段の「プロバイダ 2 択 + プロバイダごとに 1 モデル」は設定画面として筋が悪かった。Ollama と OpenAI 互換を実質 1 つずつしか
使えず、モデル名が行と別の場所にあり、チャットで切り替えられない。これを **LLM の行 (ollama / openai) は 1 行 = 1 モデル**、
何本でも並べられ、**RAG index (索引時キャプション) に使う行はチェックボックス**、**チャットはヘッダで切替**、に置き換えた。

## 何を変えたか

| 段 | 場所 | 内容 |
| --- | --- | --- |
| 1 | `common/config.rs`、`api/config.rs`、`main.rs` | `AiEndpoint` に `model` / `id` / `label` / `caption` / `chat_default` / `temperature`。`parse_ai_endpoints` が正規化 (id の決定的補完、`chat_default` は 1 行、非 LLM 行のフィールド落とし)。`LlmModel` ビュー (`llm_models` / `default_chat_model` / `caption_models` / `find_llm_model` / `default_chat_group`)。旧 `ollama_*` / `openai_*` / `ai_*_provider` は `migrate_legacy_llm_rows` が `resolve_app_config` の出口で行に合成 (冪等)。起動時は env が完全でも `Config::overlay(db, env)` で null 以外だけ重ねる (W-25 解消) |
| 2 | `ai_chat/{mod,config,provider,openai,ollama,runtime,attachments,fs_helpers,tools,status_payload,startup_benchmarks}.rs`、`api/tasks.rs`、`api/service_health.rs` | `ChatRequest.model_id` → `selected_chat_model` (指定 id → `chat_default` → 先頭) → `ChatBackend`。画像解析は選んだ行 → caption 行 → 全行の順でビジョン対応の行。`chat_activity` も `{model_id}` を受け、優先権・`queue_wait`・ロード状態のグループとモデルを行から取る。`dispatch_tool` → `analyze_original_file` に `chat_model_id` を通した。`/ai/status` に `models.chat.available` (全行) と `models.caption.selected`。`/system/services` は同 (service, url) の行を 1 プローブにまとめ `models` を付ける。ベンチは既定行 |
| 3 | `rag_index_worker/{config,ollama,mod}.rs` | `RemoteFlags` を `caption_candidates` (caption の行) + `active_caption` に。"ollama" キューは到達可能 → ビジョン対応 (`caption_row_supports_images`) → 空きグループの順で 1 行を選ぶ。候補 0 はスロット無しで「キャプション無し」として完了 (失敗にしない)。同 (service, url) の unload は 1 回 |
| 4 | `types/config.ts`、`UnifiedConfigForm.tsx`、`AIChat.tsx`、`Dashboard.tsx`、`locales/{ja,en}` | エンドポイント表の LLM 行にモデル / 表示名 / RAG index チェック / チャット既定ラジオ / (openai) temperature・API キー。前段の 3 カードは撤去。行追加と LLM 行への切替で `id` を `randomUUID()`。AI チャットのヘッダにモデル切替 (`localStorage` `aiChat.modelId`)。Dashboard の RAG モデル欄に選択行の一覧、サービス一覧の detail にモデル名 |
| 5 | `async-setup.sh` `settings-reference.toml` `rag-deploy.toml.example` `docs/{ai-features,setup,AI_Chat}.md` `remaining.md` | 旧キー 7 つの説明を「移行用」に、行の書き方と TOML 例、W-25 の本文を消す |

## 判断の理由

**なぜ行に `model` を持たせ、プロバイダ切替をやめたか。** 「どのサーバーのどのモデルか」は 1 つの組で、それが今までは
行 (サーバー) と設定 (モデル名) の 2 か所に割れていた。同じ Ollama にチャット用とキャプション用の 2 モデルを置くだけでも、
`ollama_chat_model` と `ollama_vision_model` という専用の穴が要った。行に寄せれば、穴は要らず、本数の上限も消える。

**なぜキャプションはチェックボックスで、チャットはラジオか。** キャプションはバッチで、「使ってよい行」が複数あれば
スケジューラが空いている行を選べる (今の「同一サービスの複数行から空きグループを選ぶ」規則をそのまま「チェック済み行」に
読み替えただけ)。チャットは 1 ターン 1 モデルなので既定は 1 つ、あとは利用者が切り替える。

**なぜキューの名前を変えなかったか。** `tasks:ollama` は永続キューの名前で、変えると残タスクの読み替えが要る。
名前は歴史的なもの、と注記して意味だけ「チェック済みの LLM 行」にした。

**なぜ `id` を行に持たせ、決定的な補完もするか。** 切替の対象を URL + モデルの文字列で指すと、URL を直しただけで
ブラウザの保存が外れる。UI で採番した id が正だが、TOML だけで書いた行にも id が要るので `sha256(service|url|model)` で補う
(誰も保存しなくても起動をまたいで同じ)。

**なぜ W-25 (起動時に env が DB を上書き) を一緒に直したか。** 行を管理画面で編集させる設計にした以上、再起動で消えては
成り立たない。「env で Some の項目だけ DB に重ねる」は、env を書いた人の意図 (その値を使う) を守りつつ、UI だけが知る値を残す。

**なぜ旧キーを settings_table から消さないか。** `rag-dev.toml` などが `OLLAMA_CHAT_MODEL` を書いていて、async-setup.sh は
未知キーをエラーにする。消すと既存 TOML が起動しなくなる。読み込み時の移行入力としてだけ残し、説明で「旧」と明記した。

## 検証 (dev)

| 確認 | 結果 |
| --- | --- |
| 移行 | 旧 `ollama_chat_model=gemma4:e4b` / `ollama_vision_model=llava:7b` から、gemma4 (chat_default) と llava (caption) の 2 行が合成され、`/api/fs/config` の `ai_endpoints` に `model` / `id` 付きで出た |
| 切替 | gemma4 (ollama) / llava (ollama) / qwen3-vl-2b (llama-server) の 3 行を登録。`/ai/status.models.chat.available` に 3 行。`model_id` = qwen 行で「私は Qwen。」(`status` は `inference` のみ)、gemma 行で Ollama が `model_loading` → 回答、存在しない id は既定行へ |
| 再起動 | バックエンド再起動後も 3 行が残った (env は `AI_ENDPOINTS` を持たない構成) |
| キャプション (行あり) | qwen 行だけチェック → JPEG をアップロード → `running a batch queue="ollama" endpoint="http://127.0.0.1:8081/v1"`、`CAPTION provider=openai; model=qwen3-vl-2b`、`COMPLETE unit_types={"image_caption":1,"metadata":1}` |
| キャプション (行なし) | 全行のチェックを外す → `ANALYZE caption_generation=disabled`、`COMPLETE unit_types={"image_ocr":1,"metadata":1}` (失敗にならない) |
| 画面 | headless Chromium: 設定表に 3 行のモデル表 (モデル / 表示名 / RAG index / チャット既定 / temperature / API キー)、チャットのヘッダに `gemma4:e4b @ gpu1` の切替、Dashboard の RAG index 欄と Ollama 行の detail にモデル名 |
| 静的 | `cargo test --lib` 327 件、`check-settings-registry.sh` OK、`tsc` 0 件、`eslint` 新規警告 0 |

**見つけたこと**: ワーカーの行表は `/config` を 30 秒ごとに読むので、設定変更の直後にアップロードすると旧行で走る。
検証中、llava の行のチェックを外した直後のアップロードが旧行 (llava) を選び、Ollama に無い llava:7b の **pull が始まった**
(ビジョン判定が `/api/show` → 無ければ pull、という既存の流儀のため)。運用では 30 秒の話なので直さないが、
「チェックした Ollama 行のモデルは無ければ pull される」ことは setup.md に書いた。

## 追記 (同日)

利用者の指摘で 2 点直した。チャットのモデル切替に付けていた「· RAG」の印は外した (RAG index は索引の設定で、チャットには関係ない)。
表示名が無い行の既定ラベルは `モデル名 @ ホスト` から **`モデル名 @ グループ`** に変えた (グループが「どのバックエンドか」を表す名前なので、そちらが読みやすい)。
設定表の表示名欄にはその既定値をプレースホルダで見せる。

## 後段

Anthropic Messages API ネイティブ、クラウド埋め込み、llama-server ルーターモードの load / unload、
AI ゲートウェイの `/llama` ルート、`tasks:ollama` → `tasks:caption` の改名 (いずれも前段の後段と同じ)。

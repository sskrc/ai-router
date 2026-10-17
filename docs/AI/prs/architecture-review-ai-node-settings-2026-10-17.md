# AI のサービスの設定をバックエンドだけが持ち、worker-config と AI ワーカーの設定の取り口を消した (段 C7、2026-10-17)

方針: [architecture-review-2026-10-16.md](../plan/open/architecture-review-2026-10-16.md) の段 C7 (AR-105・AR-109)。前の段: `architecture-review-install-switches-2026-10-17.md`。

AI ワーカー (OCR・顔・CLIP の Python のサービス) は、バックエンドの `GET /api/v1/worker/ai/worker-config` から機能のスイッチ 4 つと OCR のデバイスを 30 秒ごとに取りに行き、自分の既定の表 (`DEFAULT_REMOTE_CONFIG`) に重ねていた。AI ノードではバックエンドの URL を空にして取りに行かないので、管理画面で変えた OCR のデバイスと顔検出の on/off は、リモートのノードには黙って効かなかった。取り口には、誰も書かない .env を読む `load_dotenv()`、使われないヘッダの組み立て (`backend_headers`)、env の名前と snake_case の混ざった既定の表も残っていた。

## 変えたこと

- 機能のスイッチの持ち主はバックエンドだけにした。
  - バックエンドは、off の機能を呼ばない (段 C6 の `Settings::in_effect` と写真のインデックスのスイッチ)。AI ワーカーは、呼ばれたものをする: 顔は要求の `include_faces` のときだけ探し、CLIP のモデルは呼ばれたら読み込む。
  - 意味の検索のためにモデルを置いておくかは、問い合わせの文 (`encode_texts`) が一度でも来たかで決める。バックエンドは、意味の検索が on のときだけ問い合わせを送る。
- OCR のデバイスは、要求ごとに送る (`ocr_device_query`: `?device=<ai_ocr_device>`)。RAG のインデックスのワーカーの OCR とロード、ベンチマークの OCR と準備の待ちが付ける。AI ワーカーは、読み込んだのと違うデバイスを求められたら作り直す。
- バックエンドから worker-config のルートとその応答の型を消した。AI ノードのトークンが開けるルートは無くなったので、受け付けの枝 (`AI_TOKEN_ALLOWED_PATHS`・`ai_internal_token_matches`・`Principal::AiNode`) も消した。AI のトークンは、バックエンドが AI のサービスを呼ぶときに付けるものだけになった。
- AI ワーカーから `fetch_remote_config`・`DEFAULT_REMOTE_CONFIG`・`BACKEND_CONFIG_KEYS`・`backend_headers`・`load_dotenv()`・バックエンドの URL を消した。自分の設定 (モデルの場所・デバイスの方針・顔の検出の大きさ・アイドルの時間) は env から読む (`SETTINGS`)。
- セットアップ: ai-worker.env に、もう読まれない名前 (`AI_OCR_DEVICE`・`FS_API_PORT`・`INTERNAL_BACKEND_API_URL`・写真のスイッチ 3 つ) を書くのをやめた。AI ノードで `INTERNAL_BACKEND_API_URL` を空にする処理も消した。
- `python-dotenv` と `requests` は、AI ワーカーのコードからは使われなくなった。ただ `python-dotenv` は `uvicorn[standard]` の依存で入るので、ハッシュ付きの一覧は作り直していない (作り直すと、決めていない推移的な依存の版まで上がった)。

### 番人の試験

- AI ワーカーの `test_worker_settings`: 設定は env から来ること、機能のスイッチは AI ワーカーのものでないこと、どのファイルもバックエンドに設定を聞かないこと (`worker-config`・`fetch_remote_config`・`INTERNAL_BACKEND_API_URL`・`load_dotenv` が無い)。
- OCR のデバイスが要求からワーカーまで届くこと (`test_photo_analyze_batch`・`test_device_status_api`)。
- バックエンドの `a_token_cannot_choose_who_it_is`: AI のトークンはワーカーのルートで断られる。

## 確かめたこと

- 全体の試験 (Rust 1530 件)・clippy・`scripts/check-settings-registry.sh`・`bash -n async-setup.sh` が通った。AI ワーカーの試験は、モジュールごとに全部通った (10 モジュール)。
- dev に入れて確かめた。
  - OCR・顔・CLIP の 3 つのサービスは起動し、`/api/ai/status` に答える。設定を取りに行く旨のログは出ない。
  - `POST /api/ai/ocr?device=cpu` は CPU で読んだ (`"device": "cpu"`)。その後、バックエンドの起動時のベンチマークが dev の設定 (`auto`) で読み込み直した。
- 顔検出を off にした設定で、写真のインデックスが顔を求めないことは、試験 (段 C6 のスイッチ) で確かめ、実画面では見ていない。

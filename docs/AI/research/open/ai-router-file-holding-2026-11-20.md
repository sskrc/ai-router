# AI-Router が呼び手のデータを置く場所と、それを呼ぶ側 (2026-11-20)

利用者の方針「AI-Router がファイルを保持することをやめる」の前の事実調査。コードは変えていない。直し方は書かない (方針は別の `plan/` に書く)。
調べたのは `~/Desktop/ai-router` (今日の作業ツリー)、`~/Desktop/ai-chat`、`~/Desktop/RAG-System-2` (`vendor/ai-router-crates` は AI-Router の同じ crate の写し)。

## 1. AI-Router が呼び手のデータを置く場所

置き場所は、データディレクトリ `data_dir` (設定 `data_dir`。既定の例は `/var/lib/ai-router`) の下に 2 つある。`router.db` (SQLite、`apps/backend-rs/router/src/schema.sql`) と `<data_dir>/files/` (`server.rs:55` の `FileStore::open`)。`files/` の中は `blobs/<先頭 2 字>/<blob 名>` (預かった中身) と `tmp/` (受け取り中・作業中の仮置き。起動時に残りを全部消す)。

| # | 何 | 場所 | 寿命 | 大きさの上限 | 関係する設定 |
| --- | --- | --- | --- | --- | --- |
| A | 預けたファイル (`purpose: input`) | `router.db` の `files` 表 + `files/blobs/` の実体 (`blobs` 表が数を数える)。持ち主はトークン。同じ持ち主の同じ中身は 1 つ (`files_owner_upload` の一意索引)、別の持ち主とは共有しない | トークンの `files_ttl_seconds` (既定 3600 秒。預けた時刻から数え、同じ中身をもう一度預けると延びる)。1 分ごとの掃除 (`server.rs:86` の `sweep_files`) で消える。`DELETE /v1/files/{id}` でも消える | 1 件 `max_file_mb` (既定 1024 MiB)、トークンの `files_bytes`、全体 `total_mb` (既定 20480 MiB。超えると古い順に消える)、持ち主ごとに `files_per_owner` (既定 10,000 件) | 設定 `[files]` の `total_mb`・`max_file_mb`・`files_per_owner`、トークンの方針 `files_bytes`・`files_ttl_seconds` |
| B | ジョブの成果物 (`purpose: output`、`files.job_id` を持つ) | A と同じ表と実体。`kind` は audio・video・image・text (楽譜)・model (3D メッシュ)。`jobs.outputs` に `{file_id, name, mime_type, bytes}` の JSON を持つ | ジョブの記録と成果物はトークンの `files_ttl_seconds` で消える (`jobs.expires_at`、同じ掃除で `jobs::sweep`)。`DELETE /v1/jobs/{id}` で記録と成果物を消す。ルーターが止まると走っていたジョブは `failed` (`restarted`) になる (成果物は残らない) | 1 件 `max_file_mb`。エンジン側の既定の上限: 画像 64 MiB (`IMAGE_OUTPUT_MAX_BYTES`)・音楽 512 MiB (`MUSIC_OUTPUT_MAX_BYTES`)・メッシュ 256 MiB (`MESH_MAX_BYTES`)・出力は 1 ジョブ 16 個まで (`JOB_OUTPUTS_MAX`) | A と同じ |
| C | `POST /v1/images/generations` の `response_format: "url"` | B と同じ (`adopt_output`、`job_id` なし、`image_api.rs:185`)。応答は `{"url": "<public_url>/v1/files/{id}/content", "file_id"}` | A と同じ (トークンの TTL) | 画像 64 MiB | A と同じ。`files_bytes` が 0 だと `403 files_not_allowed` |
| D | 「覚えた結果」(memo。文字起こし `transcription`・OCR `ocr`) | `router.db` の `memos` 表 (`owner, kind, key=中身の sha256…, value=JSON`)。ファイルの実体ではなく、結果の JSON | トークンの `files_ttl_seconds`。`files_bytes` が 0 のトークンは覚えない (`files.rs` の `memo_put`) | 1 件 4 MiB (`MEMO_MAX_BYTES`)、全体 `memo_mb` (既定 64 MiB。超えると古い順に消える) | `[files] memo_mb`、トークンの方針 |
| E | 受け取り中の仮置き (spool) | `files/tmp/<乱数>` (0600)。`POST /v1/files` の本文、および multipart でファイルを運ぶ呼び出し (文字起こし・OCR・顔・CLIP。`inputs::read_form`) の本文を、メモリに積まずに書いて SHA-256 を取り、種類を中身から調べる (`sniff`)。呼び出しが終わると (`Spooled` を落とすと) 消える | 呼び出しの間だけ。起動時に残りを全部消す | 1 件 `max_file_mb`、全体 `spool_mb` (既定 `max_file_mb` の 4 倍 = 4096 MiB)、トークンごと `spool_mb_per_token` (既定 `spool_mb` の 1/4、ただし `max_file_mb` 以上)、`uploads_per_token` (既定 4)、`upload_idle_seconds` (既定 60) | `[files] spool_mb`・`spool_mb_per_token`・`uploads_per_token`・`upload_idle_seconds` |
| F | ジョブの途中の作業ファイル | `files/tmp/` の `Temp` (`job_runner.rs`)・`engine_jobs::Made` (エンジンから取った成果物を、`adopt_output` で A/B に入れるまでの置き場)。ベンチマークの試料 (`benchmark/measure.rs:205,646`) も同じ `temp_path()` | ジョブが終わる・落とすと消える。起動時に `tmp/` を空にする | 上と同じ | — |
| G | ほかの一時領域 | `core` の `scratch::ScratchPath`・`work_dir` (whisper の再サンプル `whisper_service/mod.rs`、ffmpeg、変換器の broker)。`std::env::temp_dir()` 配下 | 呼び出しの間だけ (落とすと消える) | 個別 | — |
| H | エンジン側 (AI-Router の外のプロセス) | 例: ai-worker の分離は「ユニット専用の `/tmp`」に入力と stem を置く (`apps/ai-worker/separator_worker.py:34`、`:283-288` で作ったあと消す)。AI-Router は成果物を取り終えるとエンジンのジョブを消させる (`engine_jobs.rs`)。呼び手が先にいなくなったときもエンジンのジョブを消す | エンジンごと | エンジンごと | — |
| I | 呼び手のデータではないが、`router.db` にあるもの | `tokens`・`endpoints`・`bundles`・`benchmarks`・`secrets` (`content_key` = Web 検索の `encrypted_content` を封じる鍵)。呼び手のファイル・音声・画像は無い | — | — | — |

関係するコード: `files.rs` (保管庫の本体、1,101 行)・`file_api.rs` (HTTP)・`inputs.rs` (呼び出しが運ぶファイルの受け取りと `Input`)・`upload_guard.rs` (multipart の読み方)・`job_api.rs`・`job_runner.rs`・`jobs.rs`・`engine_jobs.rs`・`image_api.rs`・`audio_api.rs`・`vision_api.rs`・`sniff.rs`・`config.rs` の `FilesConfig`・`policy.rs` の `files_bytes`/`files_ttl_seconds`。

### 1.1 ルート

`api.rs:131-133` の 5 本が保管庫そのもの。全部トークン認証で、他のトークンのファイルは「見つからない」。

- `POST /v1/files` (multipart、フィールド `file`。本文の上限は `max_file_bytes + 1 MiB`) → OpenAI 形式のファイルオブジェクト (`id`・`bytes`・`expires_at`・`purpose`・`mime_type`・`kind`・`sha256`)
- `GET /v1/files` (新しい順に 200 件まで)・`GET /v1/files/{id}`・`GET /v1/files/{id}/content` (`Content-Security-Policy: sandbox`・`nosniff`・attachment)・`DELETE /v1/files/{id}`

保管庫を読み書きする他のルート:

- `POST /v1/jobs` (`api.rs:142`): 入力は `{"input": {"file_id": ...}}` だけ (JSON の中に本文を入れる道は無い)。成果物は `outputs: [{file_id, ...}]` で返り、`GET /v1/files/{file_id}/content` で取る。`GET /v1/jobs`・`GET/DELETE /v1/jobs/{id}`。`files_bytes` が 0 のトークンはジョブ自体を頼めない (`job_api.rs:376`)。
- `POST /v1/audio/transcriptions`・`POST /v1/ocr`・`POST /v1/faces`・`POST /v1/clip/image`: 入力は multipart の部分 (`file` / `image` / `images`) **または** `file_id`。
- `POST /v1/images/generations`: `response_format: "url"` のとき保管庫に置く (C)。既定は `b64_json` で保管しない。
- `GET /v1/capabilities` の `token.files_bytes`・`token.files_ttl_seconds` (呼び手が「預けられるか」を知る入口)。

### 1.2 ジョブの種類と入出力 (`job_api.rs` の `input_rule`)

| kind | 入力 | 出力 |
| --- | --- | --- |
| `separation` | 音声か動画の `file_id` が必須 | stem ごとのファイル (最大 16) |
| `cover` | 音声か動画の `file_id` が必須 | 曲と楽譜のファイル |
| `music` | 入力なし | 曲と楽譜のファイル |
| `upscale` | 画像の `file_id` が必須 | PNG |
| `mesh` | 画像の `file_id` が必須 | glb/obj |
| `video` | 画像の `file_id` は任意 (最初の絵) | 動画 |
| `image` (ジョブ版) | なし | PNG (`image_api` とは別に `job_runner::generate_image`) |

入力は `Input::stored` で保管庫から読む。保管庫の実体を直接エンジンのプロセスに渡す形 (パス) もある (`Input.path`)。

### 1.3 呼び出しごとの、本文で受ける・返す

| API | 入力の運び方 | 結果の返し方 |
| --- | --- | --- |
| `/v1/audio/transcriptions` | multipart の `file` (E に書く) か `file_id`。`stream=true` でも同じ入力 | 本文で直接 (json・text・verbose_json・srt・vtt)。結果は D に覚える |
| `/v1/audio/speech` | JSON のテキスト | **WAV の本文で直接** (保管しない) |
| `/v1/images/generations` | JSON のテキスト | 既定は `b64_json` の本文 (保管しない)。`response_format: "url"` のときだけ保管庫 (C) |
| `/v1/ocr` | multipart の `image` (64 MiB まで) か `file_id` | JSON の本文 (D に覚える) |
| `/v1/faces`・`/v1/clip/image` | multipart の `images` (32 枚・合計 128 MiB・1 枚 64 MiB) か `file_id` を何度でも | JSON の本文 |
| `/v1/clip/text`・`/v1/embeddings`・`/v1/search` | JSON のテキスト (保管しない) | JSON の本文 |
| `/v1/chat/completions`・`/v1/messages` | JSON (本文 64 MiB まで)。画像は `data:` URL か bare base64 を JSON の中に入れる (`chat_request.rs:220`)。`file_id` を取る道は無い | 本文 (保管しない) |
| `/v1/jobs` | `file_id` だけ (上の表) | `file_id` の一覧 → `GET /v1/files/{id}/content` |

## 2. 管理画面・管理 API

- 管理 API の道は `/admin/tokens`・`/admin/tokens/:id/policy`・`/admin/endpoints`・`/admin/bundles`・`/admin/models/discover`・`/admin/endpoints/unload`・`/admin/benchmarks`・`/admin/docs`・`/admin/arbiter` (`admin.rs:59-67`、`api.rs:147`)。**ファイルを一覧・閲覧・削除する管理の道は無い**。保管庫の使用量 (`files_held` の値) を返す道も画面も無い (ai-chat の管理画面にある「ファイル」の画面に当たるものが、AI-Router には無い)。
- 管理画面 `apps/ai-router-admin` にファイル関連の部分は、トークンの方針の入力欄だけ: `screens/tokens/PolicyFields.tsx:93-94` (`filesMb`「Temporary files」・`filesTtlSeconds`)、`policyForm.ts` (`files_bytes`・`files_ttl_seconds` の読み書きと検査)、`api/types.ts:32-33`。文言は `locales/en.json`・`ja.json` の `admin.policy.filesMb`・`admin.policy.ttl`・用語集の項目 (`en.json:540` に `"screen": "Temporary files", "api": "/v1/files"`)。`apps/ai-router-admin-beta` の `TokensScreen.tsx:29-30,48-49` は試料の値として `files_bytes`・`files_ttl_seconds` を持つ。
- セットアップが作る標準のトークンの型 (`setup/lib/ai-services.sh:82,91`): `app` は `files_bytes` 10 GiB・TTL 3600 秒、`index` は `files_bytes` 0 (保管なし)。`index` はファイルを預けられず、ジョブも頼めず、memo も覚えない。

## 3. 呼ぶ側

### 3.1 ai-chat (`~/Desktop/ai-chat/apps/backend-rs/server/src/turns/`)

`ai-router-client` (`apps/backend-rs/router/client`) の `RouterClient` を `RouterSide` (`services.rs`) で包んで使う。

- `services.rs:132` `keeps_files()` = `capabilities.token.files_bytes > 0`。`media.rs:575` で、ファイルを要るツール (`Needs::Router { files: true }`) の出し分けに使う (`files_bytes` が 0 のトークンではそのツール自体が出ない)。
- `services.rs:150-156` `lend(name, path, bytes)`: 会話のファイルを `upload_file_body` (`POST /v1/files`) で預け、`Lent` を返す。`Lent` を落とすと `delete_file` を投げる (`services.rs:287-296`、失敗しても TTL で消える)。
  - 文字起こし: `media.rs:635-637` (`lend` → `transcribe(Upload::stored)` (`services.rs:162`) → `drop(lent)`)。
  - ジョブの入力: `media.rs:778-787` (汎用の `job`/`job_filtered`: upscale・separation・cover)、`video.rs:181-191` (動画の最初の絵)、`make3d.rs:120-127` (メッシュの入力の絵)。
- `services.rs:195-250` `run_job`/`run_job_with_progress`: `create_job` (`:209`) → 1 秒おきに `job` (`:240`)。`JobLease` を落とすと `delete_job` (ジョブと成果物を消す)。
- `services.rs:251-` `fetch(id, scratch)`: `file_content_response` (`GET /v1/files/{id}/content`) を逐次書き込み。成果物は `media.rs:817-823` の `take_output` と `video.rs:204`・`make3d.rs:140` がそこから自分の保管庫へ移す (`TurnFiles::keep`)。
- 画像生成: `services.rs:169` `generate_images` は `Png(bytes)` だけを受ける (`keep` を使わない。保管庫には置かない)。
- 読み上げ: `services.rs:187`・`speak.rs:65` は `speech()` の WAV の本文を受ける (預けない)。
- 画像を LLM に見せる道は、`chat/completions` に data URL を入れる (保管庫を通らない)。

ai-chat 自身にも別の保管庫がある (`apps/backend-rs/server/src/file_api.rs`、`/v1/files`、`files_bytes_per_user` など)。AI-Router のものとは別物で、ここでの調査の対象外。ai-chat の管理画面 (`apps/chat-admin/src/screens/files/FilesScreen.tsx`) はその ai-chat 側の保管庫のもの。

### 3.2 RAG-System-2 (`apps/backend-rs`、`vendor/ai-router-crates/ai-router/apps/backend-rs/router/client`)

- ユーザージョブ (`src/services/user_jobs/router_job.rs`): `Remote::upload` (`:178-189`、`upload_file_body` を streaming) → `Remote::job` (`:195-` の `create_job`・`:231` の `job`) → `fetch`/`fetch_into` (`:251-271`、`file_content_response`) → `clear` (`:315-330`、`delete_job` と `delete_file`。失敗は TTL で消える旨をログに出す)。
  - 呼び元: `upscale.rs:119-128` (入力 `input.png` を預けて成果物を取る)、`separation.rs:214-239` (`input.flac`)、`dubbing.rs:104-116` (`segment.wav` を預けて `instrumental` を取る)。`runs_on_router!` で各ジョブ型をつなぐ。
- 本文で運ぶ (預けない): `workers/rag_index_worker/whisper.rs:16` と `ai_chat/voice.rs:106` の `transcribe(Upload::bytes(...))` (multipart でバイト列)、`workers/rag_index_worker/ocr.rs:60` の `ocr(Upload::bytes)`、`workers/photo_index_worker.rs:115-116` の `faces`/`clip_images` (`Upload::bytes` の multipart)、`services/speech/mod.rs:131` の `speech()` (WAV の本文)。`ai_chat/router_vision.rs` は `chat/completions` に画像を入れて説明させる (保管庫を通らない)。
- フロントエンド (`apps/frontend-web`) は AI-Router を直接呼ばない (`/api/fs/jobs` など RAG-System のバックエンド経由。`UserJobService.ts`)。AI-Router の `/v1/files` を呼ぶ箇所は無い。
- RAG-System が使う AI-Router のファイル系の API は上の 2 系統だけ: (a) `POST /v1/files` → `POST /v1/jobs` (`input.file_id`) → `GET /v1/jobs/{id}` → `GET /v1/files/{id}/content` → `DELETE`、(b) 本文で運ぶ multipart。

### 3.3 `ai-router-client` (呼ぶ側が使う crate、`router/client/src`)

`files.rs`: `upload_file`・`upload_file_body`・`file`・`files`・`file_content`・`file_content_response`・`delete_file`。`jobs.rs`: `create_job`・`job`・`jobs`・`delete_job`。`JobRequest` は入力を `input_file_id` で持つ (本文を持つ型は無い)。`services.rs` の `Upload` は `Bytes { name, bytes }` (multipart の部分) と `Stored(file_id)` の 2 つ。`GeneratedImage` は `Png(bytes)` と `Stored(file_id)`。

## 4. 保持をやめるときの判断に要る事実

1. **ジョブは入力も出力もファイルでしか渡せない。** `POST /v1/jobs` は入力を `file_id` でしか受けず (本文・multipart・data URL の道が無い。`InputRef` は `file_id` だけ、`deny_unknown_fields`)、成果物は `file_id` の一覧でしか返らず、本文で直接返す道が無い。種類は separation・cover・upscale・mesh・video・music・image (ジョブ版) の 7 つ。非同期で、完了までの時間は分〜時間 (ジョブの待ちは最長 30 分、動画・音楽は長い)。呼び手 (ai-chat・RAG-System) は 6 か所でこの形に頼っている (3.1・3.2)。
2. **成果物が複数・大きい。** separation は stem ごとのファイル (最大 16 個)、music/cover は曲と楽譜 (最大 2 候補)、メッシュは 256 MiB まで、音楽は 512 MiB まで、動画は音付き。呼び手の取り方は「完了を 1 秒おきに見て、1 つずつ `GET .../content` で逐次書き込む」。呼び手がいない間 (切断・再起動) の受け皿は、今は保管庫と TTL (既定 1 時間) が兼ねている。
3. **非同期ジョブの状態は AI-Router の SQLite (`jobs` 表) で持つ。** 再起動で走っていたジョブは `failed` (`restarted`) になる (成果物は元々残らない)。ジョブの記録 (`outputs` の `file_id`) は `files` 表の行を指す。
4. **保管庫が今していること (副産物)。** (a) 同じ内容の重複排除と参照数 (`blobs`)・総量の管理 (`files_held`)・古い順の追い出し。(b) 入力の種類を中身から見分ける (`sniff`: 呼び手の名前や MIME を信じない)。(c) 入力が分かっているファイルの SHA-256 が memo (D) の鍵 (文字起こし・OCR の再利用)。(d) 持ち主 (トークン) ごとの見え方の制限 (別のトークンのファイルは「見つからない」)。(e) `files_bytes` が 0 のトークンは、ファイルを預けられず、ジョブも頼めず、memo も覚えず、`response_format: "url"` の画像も作れない (標準のトークン `index` がこれ)。(f) 呼び出しが運ぶファイルの受け取りの席・容量 (E) による DoS 防止 (`uploads_busy`・`upload_idle`)。
5. **保管庫を通らずに済んでいる API が既にある。** 文字起こし・OCR・顔・CLIP・読み上げ・画像の生成 (既定)・チャット・埋め込みは、multipart か JSON の本文で入力を受け、本文で結果を返せる。ただし multipart のファイルは `inputs::read_form` が必ず `files/tmp` に書いてから処理する (E。呼び出しの間だけの仮置き。保管庫には入らない)。ai-chat は、本文で運べる文字起こしにもあえて `lend` (預ける) を使っている (`media.rs:635`)。呼び出し側のコードの注 (`services.rs:158-160`) は「AI-Router が同じ内容で作ったものを覚えていて、もう一度作らない」と理由を書く。memo の鍵は中身の SHA-256 なので、本文で運んでも、`file_id` で運んでも同じ鍵になる (D は呼び出し元の運び方に依らない)。
6. **画像の生成の `url` は呼び手が使っていない。** ai-chat・RAG-System ともに `GeneratedImage::Png` (`b64_json`) だけ。`Stored` を作るのは `request.keep` のとき (`client/src/services.rs:176`)。この道を呼ぶ呼び出し箇所は、今回調べた 3 リポジトリの中に無い。
7. **管理画面・管理 API にはファイルの閲覧・削除・使用量が無い。** あるのはトークンの方針の入力欄 (`files_bytes`・`files_ttl_seconds`) と用語集の「Temporary files」「/v1/files」の項目と、`/v1/capabilities` の `token.files_bytes`・`token.files_ttl_seconds` (ai-chat の `keeps_files()` がこれを読む)。標準の `app` トークンの 10 GiB・3600 秒はセットアップが書く (`setup/lib/ai-services.sh`)。
8. **設定・文書にある名前 (保持に関わる分)。** 設定: `[files]` の `total_mb`・`max_file_mb`・`memo_mb`・`files_per_owner`・`uploads_per_token`・`spool_mb`・`spool_mb_per_token`・`upload_idle_seconds` (`config.rs` の `FilesConfig`、`deny_unknown_fields`)。方針: `files_bytes`・`files_ttl_seconds`。エラーのコード: `files_not_allowed`(403)・`files_full`(507)・`file_too_large`(413)・`uploads_busy`(429)・`upload_idle`(408)・`file_not_found`(404)・`unsupported_media`(415)・`input_missing`・`input_not_expected`・`input_twice`・`file_twice`・`file_missing`。文書: `docs/api/reference.md` (3.12 ファイルの仮置き・3.15 ジョブ・5 上限の一覧)、`docs/ai-router.md` の `[files]` と「ファイルのジョブ」の節、`docs/api/quickstart-for-agents.md`・`docs/api/glossary.md`・`docs/ai-service-protocols.md`・`docs/setup.md`、管理画面の `locales`。
9. **取り込む側の版の固定。** RAG-System は `ai-router-assets.manifest.json` (AI-Router `v0.5.0`)、ai-chat も `ai-router-assets.manifest.json` で `ai-router-client` の crate を `vendor/` に固定している。API の形を変えるときは、CLAUDE.md の規約どおり、取る側を先に新しい版へ替えてから (古い `ai-router-client` は新しい応答の知らない値を読めないことがある)、サーバーを入れ替える。
10. **RAG-System の作業ツリーには、未追跡の `apps/ai-router-admin/`・`apps/ai-router-sdk-ts/`・`apps/chat-ui/`・`apps/example-minimal-chat/` がある** (git status)。AI-Router のこのリポジトリの `apps/ai-router-admin` と同じ名前だが、この調査では RAG-System 側の中身は読んでいない。

# AI-Router API リファレンス

AI-Router が呼び手 (アプリ・チャットサーバー・RAG-System・AI エージェント) に出す HTTP API の全ルートの表と、ルートごとの要求・応答・エラー・上限です。実装 (`apps/backend-rs/router/src` の `api.rs` の `.route(`・各ハンドラ・`ai-contract`) と突き合わせて書いています。

読む人: 人・AI エージェント (どちらも)。最初に呼ぶだけなら [quickstart-for-agents.md](quickstart-for-agents.md)、語の意味は [glossary.md](glossary.md)、`/admin/*` は [admin-api.md](admin-api.md)。

## 1. 共通

### 1.1 つなぎ方

- ベースの URL は運用者が決めます (セットアップの既定は `http://<ホスト>:28090`。TLS の前置きがあれば `https://…`)。この文書では `$AI_ROUTER_URL` と書きます。
- 道はすべて `$AI_ROUTER_URL/<道>`。`/v1/...` が呼び手の API、`/admin/...` が管理の API です。
- 本文は JSON (`Content-Type: application/json`)。ファイルを運ぶ道 (`POST /v1/jobs`・`/v1/audio/transcriptions`・`/v1/ocr`・`/v1/faces`・`/v1/clip/image`・`/v1/images/background-removal`・`/v1/images/edits`) だけ `multipart/form-data` です。AI-Router は呼び手のファイルを預かりません (要求の間だけ作業ディレクトリに置き、終われば消します)。
- 認証済みの道の応答には `Cache-Control: no-store` が付きます。

### 1.2 認証

```
Authorization: Bearer air_…        (推奨)
x-api-key: air_…                    (Anthropic の SDK 向け。Authorization があればそちらが先)
```

- トークンは `air_` で始まります。`Bearer` の綴りの大小は問いませんが、トークンは大小を区別します。
- トークンが無い・違う・取り消し済み・一時的に無効は、どれも `401 invalid_token` (`WWW-Authenticate: Bearer` つき)。ルーターに無い道も、トークンが無ければ 401 です (道を探せないように)。トークンがあって道が無ければ `404 not_found`。
- 同じアドレスから、トークンを断られた要求が 1 分に 30 回を超えると、その分の残りは `429 auth_throttled` (`Retry-After` は分の終わりまで)。
- `GET /healthz` だけトークンが要りません: `{"status": "ok", "version": "…"}`。
- ブラウザの `Origin` 付きの要求は、AI-Router 自身の出どころでなければ `403 origin_not_allowed`。サーバー・CLI・エージェントの要求 (`Origin` なし) は影響を受けません。事前確認 (`OPTIONS`) はどの出どころにも 403 です。
- トークンの作り方・範囲は [connect-apps.md](../connect-apps.md)、管理者向けの作成は [admin-api.md](admin-api.md)。トークンを取り出す人は `./ai-router-setup.sh tokens <名前>` を使います。

### 1.3 トークンの方針 (policy)

トークンごとに運用者が決めた許可です。要求のたびに読まれ、変えると次の要求から効きます。`GET /v1/capabilities` の `token` が、自分のトークンの値を答えます。

| 欄 | 中身 | 既定 |
| --- | --- | --- |
| `models` | 使える行の id と束の名前。`"*"` で全部 | なし |
| `services` | 使える系統: `llm`・`embedding`・`whisper`・`ocr`・`faces`・`clip`・`tts`・`separation`・`background-removal`・`upscale`・`image-gen`・`video-gen`・`mesh-gen`・`dialogue`・`music`・`search` | なし |
| `external_providers` | 公開 API (OpenAI・Anthropic・公開ホスト) の行を使ってよいか。使うと送った内容が運用者のネットワークの外へ出る | `false` |
| `default_class` | 要求がクラスを言わないときのクラス | `max_class` (書かなければ `interactive`) |
| `max_class` | 指定できる一番急なクラス (それより急なものは下げて受ける) | `interactive` |
| `concurrency` | クラスごとの同時実行数 `{interactive, user_job, batch}` | 4・2・2 |
| `jobs` | ジョブ (`POST /v1/jobs`) を頼んでよいか。`false` だと `403 jobs_not_allowed` | `false` |
| `memo` | 録音・画像から作った結果 (文字起こし・OCR) を、中身のハッシュで覚えてよいか (結果の文字だけ。ファイルは覚えません。覚える時間は設定 `[files] memo_ttl_seconds`) | `false` |
| `rate_per_minute` | 1 分あたりの要求数 | 600 |
| `admin` | `/admin/...` を読んでよいか。アプリには付けない | `false` |

セットアップが作る標準の型は 2 つです。`app` は全 14 系統・`max_class: interactive`・同時 8/4/4・`jobs`・`memo` 付き・`rate_per_minute` 6000、`index` は `llm`・`embedding`・`whisper`・`ocr`・`faces`・`clip` だけで `jobs`・`memo` なし (インデックスの裏方のワーカー用)。どちらも `external_providers` は `false` です。

### 1.4 クラスと優先度

GPU と行の枠は、要求のクラスの順に割り当てます。

| クラス | 使い道 | 窓 |
| --- | --- | --- |
| `interactive` | 人が画面の前で待つ呼び出し (チャット・検索の問い合わせ) | 不要 |
| `user_job` | 人が頼んで待つジョブ (変換・生成) | 不要 |
| `batch` | インデックスなどの裏の処理 | **窓の下でだけ受ける** ([§3.14](#314-窓-v1windows)) |

クラスの指定 (先に見つかったもの):

1. 本文・multipart の欄 `priority` (チャット以外の AI サービスの API・ジョブ・検索)。
2. ヘッダ `X-AI-Priority: interactive|user_job|batch` (全部の道)。
3. OpenAI 互換のチャットだけ: `service_tier: "flex"` は `batch`、`"priority"` は `interactive`。
4. 無ければトークンの `default_class`。ジョブは `user_job`。

- 値が読めなければ `400 invalid_priority`。
- トークンの `max_class` より急なものは、**断らず** `max_class` に下げて受けます。受けたクラスは応答のヘッダ `X-AI-Class`。
- クラスごとの同時実行数 (`concurrency`) を超えると `429 too_many_running` (`Retry-After: 1`)。待っている間も数えます。
- 1 分あたりの要求数 (`rate_per_minute`) を超えると `429 rate_limited` (`Retry-After` は次の 1 分までの秒)。数えるのは、チャット・埋め込み・AI サービスの API・`POST /v1/jobs`・`POST /v1/search`・`POST /v1/windows` の 1 回ずつです。窓の更新と返却・`GET` 系は数えません。数はプロセスの中にあり、再起動で 0 に戻ります。
- Web 検索 (`/v1/search`) と高解像度化 (`kind: "upscale"`) は GPU の順番待ちを通らない (または独自に通る) ため、`batch` と窓を受けません ([§3.13](#313-web-検索-post-v1search)・[§3.15](#315-ジョブ-v1jobs))。

### 1.5 ヘッダ一覧

| ヘッダ | 向き | 中身 |
| --- | --- | --- |
| `Authorization` / `x-api-key` | 要求 | トークン |
| `X-AI-Priority` | 要求 | クラス (§1.4) |
| `X-AI-Window` | 要求 | 窓の id。`batch` の要求に付ける ([§3.14](#314-窓-v1windows)) |
| `X-AI-End-User` | 要求 (チャット) | 多くの利用者を 1 つのトークンで中継する呼び手が、利用者の名を言う。行の枠の順番を利用者ごとに回す。1〜256 文字・制御文字なし・ASCII。権限は変えない。ログにも応答にも出ない |
| `X-AI-Wait-Events` | 要求 (チャット・ストリーム) | `1` なら、行の枠を 2 秒より長く待つとき「前に何件」を知らせる |
| `X-AI-Row` | 応答 (埋め込み・AI サービス) | 答えた行の id。チャットの応答には付かない (束は呼び手には 1 つのモデルで、行は言わない)。誤りの応答には付かない |
| `X-AI-Class` | 応答 | 受けたクラス |
| `X-AI-Ignored` | 応答 | 読んだが使わなかった欄の名前 (カンマ区切り。例 `temperature,timestamp_granularities`、Anthropic の行へ送らなかった `temperature,top_p`) |
| `Retry-After` | 応答 (429・一部の 503) | 待つ秒数 |

`X-AI-End-User`・`X-AI-Wait-Events` の値が使えないときは、待つ前に 400 (`invalid_end_user`・`invalid_wait_events`)。詳細は [ai-router.md の「拡張の見出し」](../ai-router.md#拡張の見出し)。

### 1.6 エラーの形

```json
{"type": "error", "error": {"type": "rate_limit_error", "code": "too_many_running", "message": "too_many_running"}}
```

- **`error.code` が判断に使う値**です。`message` は `code` と同じ文字列で、文ではありません。OpenAI の SDK と Anthropic の SDK のどちらも、自分の欄 (`error.type`・`error.code`・`error.message`) を読めます。
- `error.type` は状態から決まります: 400・413・422 は `invalid_request_error`、401 は `authentication_error`、403 は `permission_error`、404 は `not_found_error`、429 は `rate_limit_error`、503・529 は `overloaded_error`、それ以外 (408・409・415・502・507 など) は `api_error`。
- 管理の API だけ、方針・表・束が使えないとき、理由を英語の文で `error.detail` に足します。ほかに `error.detail` (文字列) があるのは、`422 engine_rejected` (エンジンの言葉)・`400 invalid_accent_phrases` (形の違い)・`422 invalid_kana` (誤りの 1 行) です。`422 invalid_kana` だけは、誤りの位置を配列 `error.problems` でも返します ([§3.9](#39-音声-v1audio))。
- 断った理由に、行の URL・鍵・利用者の名・サーバーの答えの本文は入りません (行の id だけがログに出ます)。
- ストリームの途中 (200 のあと) の誤りは、その形のストリームの誤りの出来事で言います ([§3.5](#35-ストリーム))。

### 1.7 サービスの死活の語

`state` は `up` (答える)・`down` (巡回で落ちていた)・`unknown` (まだ見ていない)・`unavailable` (使える行が無い)。巡回は 15 秒ごとで、要求の中では調べません。**`up` は「サービスが答える」の意味で、モデルが載っているかとは別**です (下りていても `up`。呼べば自動で載ります)。

## 2. 全ルート

「要る系統」は、トークンの方針の `services` に入っていなければならない系統です (無ければ `403 service_not_allowed`)。「クラス」は `batch` を受けるか。

| メソッドと道 | 認証 | 要る系統 | 中身 | 節 |
| --- | --- | --- | --- | --- |
| `GET /healthz` | 不要 | — | 生きているか・版 | [3.1](#31-get-healthz) |
| `GET /v1/capabilities` | トークン | — | このトークンで使える系統・行 (束も 1 行)・上限 | [3.2](#32-get-v1capabilities) |
| `GET /v1/engines` | トークン | — (系統が方針に無ければ項目なし) | エンジンができること (声・モデル・上限) | [3.3](#33-get-v1engines) |
| `GET /v1/models` | トークン | `llm` | 使える LLM のモデル (行と束) の一覧 | [3.4](#34-モデルの一覧-v1models) |
| `GET /v1/models/{id}` | トークン | `llm` | 1 件 (無ければ `404 model_not_found`) | [3.4](#34-モデルの一覧-v1models) |
| `POST /v1/chat/completions` | トークン | `llm` | OpenAI 互換のチャット | [3.5](#35-ストリーム)・[3.6](#36-チャット-post-v1chatcompletions) |
| `POST /v1/messages` | トークン | `llm` (+ `search`: サーバー側の `web_search` を宣言するとき) | Anthropic 互換のチャット | [3.7](#37-チャット-post-v1messages) |
| `POST /v1/embeddings` | トークン | `embedding` | OpenAI 互換の埋め込み | [3.8](#38-埋め込み-post-v1embeddings) |
| `POST /v1/audio/transcriptions` | トークン | `whisper` | OpenAI 互換の文字起こし (multipart) | [3.9](#39-音声-v1audio) |
| `POST /v1/audio/speech` | トークン | `tts` | OpenAI 互換の読み上げ (WAV)。`tts-wrapper` の行は、直したアクセント句も読む | [3.9](#39-音声-v1audio) |
| `POST /v1/audio/accent-phrases` | トークン | `tts` | 文のアクセント句 (`tts-wrapper` の行だけ) | [3.9](#39-音声-v1audio) |
| `GET /v1/audio/voices/{id}/icon`・`/portrait`・`/policy` | トークン | `tts` | 声のアイコン・話者の立ち絵 (PNG)・話者の利用規約 (`tts-wrapper` の行だけ) | [3.9](#39-音声-v1audio) |
| `POST /v1/images/generations` | トークン | `image-gen` | OpenAI 互換の画像の生成 | [3.10](#310-画像の生成-post-v1imagesgenerations) |
| `POST /v1/images/edits` | トークン | `image-gen` | 入力画像から画像を作る (multipart、OpenAI の道)。入力画像を受けるエンジンの行だけ | [3.10](#310-画像の生成-post-v1imagesgenerations) |
| `POST /v1/ocr` | トークン | `ocr` | 画像の OCR (multipart) | [3.11](#311-画像の読み取り-ocr顔clip) |
| `POST /v1/faces` | トークン | `faces` | 顔の検出と顔のベクトル (multipart) | [3.11](#311-画像の読み取り-ocr顔clip) |
| `POST /v1/clip/image` | トークン | `clip` | 画像のベクトル (multipart) | [3.11](#311-画像の読み取り-ocr顔clip) |
| `POST /v1/clip/text` | トークン | `clip` | 文のベクトル (画像と同じ空間) | [3.11](#311-画像の読み取り-ocr顔clip) |
| `POST /v1/images/background-removal` | トークン | `background-removal` | 画像の背景を消す (multipart)。答えは PNG そのもの | [3.17](#317-画像の背景を消す-post-v1imagesbackground-removal) |
| `POST /v1/search` | トークン | `search` | Web 検索 | [3.13](#313-web-検索-post-v1search) |
| `POST /v1/jobs` | トークン | 種類ごと (`separation`・`upscale`・`music`・`video-gen`・`mesh-gen`) + `jobs` | 長い仕事を頼む。入力を本文で送り、進み具合と出力を同じ接続で受ける | [3.15](#315-ジョブ-v1jobs) |
| `GET /v1/dialogue` | トークン | `dialogue` | 全二重の音声対話 (WebSocket) | [3.16](#316-音声対話-get-v1dialogue) |
| `POST /v1/windows` | トークン | (`concurrency.batch` > 0) | 裏の処理の許可 (窓) を求める | [3.14](#314-窓-v1windows) |
| `POST /v1/windows/{id}/renew` | トークン | — | 窓の更新 | [3.14](#314-窓-v1windows) |
| `DELETE /v1/windows/{id}` | トークン | — | 窓を返す | [3.14](#314-窓-v1windows) |
| `GET /admin/arbiter` ほか `/admin/*` | 管理トークン (`admin`) | — | 管理の API | [admin-api.md](admin-api.md) |
| `GET /ui/`・`/ui/*` (`/` は `/ui/` へ移す) | 不要 | — | 管理画面のビルド (`admin_ui_dir` があるときだけ) | — |

`v1/turns`・`/v1/session-tokens` (ターン API・短いトークン) は AI-Router にありません (`404 not_found`)。チャットのハーネスは RAG-System (`sskrc/RAG-System-2`) のものです。

## 3. ルートごとの詳細

### 3.1 GET /healthz

`200 {"status": "ok", "version": "0.16.0"}`。トークン不要。死活の確認に使います。

### 3.2 GET /v1/capabilities

そのトークンで使えるものを、方針で絞って答えます。URL・グループ・鍵は出ません。呼び手は、これを見て自分の機能を出し分けます。

```bash
curl -fsS -H "Authorization: Bearer $AI_ROUTER_TOKEN" $AI_ROUTER_URL/v1/capabilities
```

| 欄 | 中身 |
| --- | --- |
| `router` | `version`・`public_url` (設定したとき)・`checked_at` (最後の巡回の終わり。ミリ秒) |
| `token` | `id`・`name`・`default_class`・`max_class`・`classes` (指定できるクラス、急な順)・`concurrency`・`rate_per_minute`・`external_providers`・`jobs`・`memo` |
| `services` | 配列。系統ごとに `kind`・`state` (`up`・`down`・`unknown`・`unavailable`)・`rows` (使える行の数)・`up` (答えている数)。`upscale` は行でなく、プログラムと画像を読む子が入っていれば `up`。`search` は SearXNG があれば `rows: 1` |
| `rows` | 使える行: `id`・`service` (エンジンの名前)・`kind` (系統)・`state` (`up`・`down`・`unknown`)・`external`・`latency_ms`。LLM の行は `model`・`label`・`context_length`・`images`・`thinking`・`thinking_levels`・`tools`・`web_search`・`max_parallel` も。埋め込みの行は `model` |

**束は `rows` に 1 行として出ます** (`bundles` の配列はありません)。`id` は束の名前、`kind` は `llm`、`label` は束の `label`、`service`・`model` は使える最初の中の行のもの、`state` は中のどれかが `up` なら `up`・無ければ `unknown` のものがあれば `unknown`・それ以外は `down`、`external` は使える中の行のどれかが公開 API か、`latency_ms` は答えている行の一番良いもの、能力は使える中の行の最小、`max_parallel` は使える中の行の合計です。束が持つ行は `rows` に出ません。`services` の `llm` は、束を 1 行と数えます。

**無い欄は「分からない」です** (偽ではありません)。例外は `thinking_levels` で、無ければ「選べる深さが無い」です。

### 3.3 GET /v1/engines

エンジンが何をできるかの答えです。呼び手は系統を頼み、行は指しません。そのために、選択肢 (分離のモデル・読み上げの声) と、頼みを切る上限 (曲の長さ・絵の大きさ) をここから読みます。AI-Router が巡回 (15 秒ごと) で実エンジンに尋ねて持っており、要求のたびには尋ねません。答えない行は載りません。

| 欄 | 中身 |
| --- | --- |
| `checked_at` | エンジンに最後に尋ねた時刻 (ミリ秒) |
| `separation` | `models`: `id`・`label`・`stems` |
| `tts` | `voices` (`id`・`name`・`lang`。`tts-wrapper` の行の声は、`speaker` (話者名)・`style` (スタイル名)・`speaker_uuid` (エンジンでの話者の id) も。`name` は `<話者> (<スタイル>)`。ほかのエンジンの声には無い)・`about` (`engine`・`version`・`model`・`license`・`credits`)・`params` (答えている行が受ける読み上げの欄と範囲。`{"speed": {"min": 0.5, "max": 2.0, "default": 1.0}, "intonation": {"min": 0, "max": 4, "default": 1}, "kana": {"default": false}, …}`。`speed` はどのエンジンも受け、`pitch`・`intonation`・`volume`・`pre_phoneme_length`・`post_phoneme_length`・`kana` は `tts-wrapper` の行が答えているときだけ出る。出ていない欄は使えない)。`tts-wrapper` の声は `voicevox.<数>`・`coeiroink.<数>` |
| `music` | `engines`: エンジンの種類 (`service`: `music-gen`・`ace-step`・`yue2-turbo`) ごとに `family`・`capabilities` (`length`・`max_seconds`・`min_seconds`・`score`・`plans`・`instrumental`・`audio_input`・`qualities` (受ける `quality` の段。言わなければ空)・`score_formats` (カバーの採譜で書ける形。採譜の道を持たなければ空))・`limit_seconds`。同じ種類の行が違うことをできるときは、どれかの行ができることを合わせて言い (`length` が違えば `capped`)、行を名指さない依頼はそれができる行へ回る。`duration` は `min_seconds`〜`limit_seconds` |
| `image-gen` | `max_side` (長辺。16 の倍数)・`max_count`。エンジンが `GET /api/ai/image` で答えたときだけ、省略できる欄 `steps` (受ける steps の一覧)・`negative` (ネガティブプロンプトが効くか)・`min_side` (最小の辺)。答えない行が 1 つでもあれば、この 3 つは出ません。`image_input` は、入力画像から作れる (`POST /v1/images/edits`) とエンジンが言った行が 1 つでもあるときだけ `true` で出ます。行の `max_image_side`・`max_images` はエンジン自身の上限以下にしてください (越えるとエンジンが断り `422 engine_rejected` になります) |
| `clip` | `model` (画像のベクトルのモデル名) |
| `background-removal` | `models` (`id`・`label`・`description`。答えている行のエンジンのものを 1 つずつ。先頭が既定)・`outputs` (`rgba`・`mask`)・`max_pixels` (受ける画素数の上限。言った行の中の最小。どの行も言わなければ無い) |
| `upscale` | `models` (`id`・`scale`・`label`・`description`)・`max_megapixels` |
| `video-gen` | `modes` (`t2v`・`i2v`)・`steps`・`frames`・`resolutions`・`fps`・`max_seconds`・`max_prompt_chars` |
| `mesh-gen` | `formats`・`min_mc_resolution`・`max_mc_resolution` (TripoSR。答える行が無ければ空と 0)・`trellis2` (TRELLIS.2 の行が答えるときだけ: `formats`・`pipelines`・`min_steps`/`max_steps`・`min_guidance`/`max_guidance`・`min_decimation_target`/`max_decimation_target`・`texture_sizes`・`texture_formats`・`min_foreground_ratio`/`max_foreground_ratio`) |
| `dialogue` | `rows` (答えている行の数)・`sample_rate` (24000)・`frame_samples` (3200)・`max_seconds` (答えている行の `max_session_seconds` の最大)・`voices` (声の名前)・`default_voice` |

方針が系統を挙げていなければ、その項目はありません。まだ尋ねていない (起動の直後) とき・どの行も答えないときは、項目はあっても中は空です (呼び手は何も出さず、ジョブは AI-Router が断ります)。

### 3.4 モデルの一覧 (/v1/models)

**このトークンが `model` に書ける名前**の一覧です。LLM のモデルが、どの束にも持たれていない行、束の順に並びます。**束は呼び手には 1 つのモデル**で、一覧の項目は行と同じ形です (見分ける欄はありません)。束が持つ行は並びません ([bundle-is-one-model-2026-11-16.md](../AI/prs/bundle-is-one-model-2026-11-16.md))。OpenAI の一覧と Anthropic の一覧の欄を 1 つにしてあるので、どちらの SDK でも読めます。

```json
{"object": "list", "has_more": false, "first_id": "local", "last_id": "gemma",
 "data": [{"id": "gemma", "object": "model", "type": "model", "created": 0, "created_at": "1970-01-01T00:00:00Z",
           "owned_by": "ai-router", "display_name": "Gemma 4", "state": "up", "external": false,
           "context_length": 8192, "images": false, "thinking": "toggle", "thinking_levels": ["low", "high"], "tools": true,
           "capabilities": {"server_tools": {"supported": true, "web_search": {"supported": true}, "code_execution": {"supported": false}}}}]}
```

| 欄 | 中身 |
| --- | --- |
| `id` | `model` に書く名前 (行の id か束の名前) |
| `state` | `up`・`down`・`unknown`・`unavailable` |
| `external` | 公開 API の行か (束なら、使える行のどれかが公開 API か)。`true` なら送った内容が運用者のネットワークの外へ出うる |
| `context_length` | 入力の長さの上限 (トークン) |
| `images` | 画像を受けるか。`false` の行に画像を送ると `400 images_not_supported` |
| `thinking` | `toggle` (切れる)・`always` (切れない)・`none` (考えない) |
| `thinking_levels` | 選べる深さ (`minimal`・`low`・`medium`・`high`・`xhigh`・`max` のうち、その行が受けるもの) |
| `tools` | ツールを呼べるか。`false` の行は `tools` を渡しても呼び出しを期待できない |
| `capabilities.server_tools` | AI-Router が動かすサーバー側の道具 (`web_search` が動くか。`code_execution` はいつも `false`) |

- 行の能力は、死活の巡回が行のサーバーに尋ねたもの (Ollama の `/api/show`・OpenAI 互換と Strata の `GET /v1/models` の `meta.n_ctx`・`architecture.input_modalities`・llama-server の `/props`・Anthropic の `GET /v1/models/{model}`) と、表の値を合わせたものです。**管理者が表に書いた値 (窓・画像・思考) が先**で、空の欄はサーバーの値です。モデルを読み込んで尋ねることはしません。**呼び出しが従う値と同じ**で、最大 1 分あまり古いことがあります。読む順の細部は [openai.md](../backends/openai.md#状態と下ろす)・[strata.md](../backends/strata.md#行の事実)。
- 束の能力は、中の使える行の最小です (画像・ツールは全部ができるときだけ・窓は一番短いもの)。
- モデルを持たない LLM の行は載りません。埋め込み・画像・音声などの行は載りません (`GET /v1/capabilities` の `rows` で見ます)。
- URL・グループ・鍵は出ません。

### 3.5 ストリーム

`stream: true` のチャットは、OpenAI の形は `chat.completion.chunk` の SSE と最後の `data: [DONE]` (`stream_options.include_usage: true` で最後に使用量)、Anthropic の形は `message_start` から `message_stop` の出来事です。

- 道具の呼び出しは、引数が全部そろってから、本文のあとに 1 つずつ出ます (引数の途中は流れません)。
- Anthropic の形で `eager_input_streaming: true` を付けた道具は、モデルが呼び出しを書いている間、`event: ai_router_tool_draft` で書いた量を知らせます: `{"type":"ai_router_tool_draft","index":0,"tool":"write_file","target":"/a.md","lines":12,"bytes":340}`。`target` は引数の `target`・`path`・`file` を読み終えてから付きます。引数そのものは流れず、呼び出しは今までどおり段の終わりに丸ごと出ます。1 つの呼び出しにつき 1 秒に 4 回までです。標準の SDK は読み飛ばします。OpenAI の形では出ません (v0.16.0)。
- ヘッダ `X-AI-Class` は最初のバイトの前に付きます。
- 呼び手が接続を切ると、行への呼び出しも止まり、枠と同時実行の数は返ります。
- `X-AI-Wait-Events: 1` を付けると、待つ間の知らせが流れます。`stage` が `slot` (行の枠)・`queue` (GPU の順番。モデルを切り替える待ち)・`loading` (モデルの読み込み)。OpenAI の形は SSE のコメント行 `: ai_router_wait {"type":"ai_router_wait","stage":"queue","ahead":2,"done":false}`、Anthropic の形は `event: ai_router_wait`。標準の SDK は読み飛ばします。状態が変わるたびに出し、各 stage の待ちが終われば `"done":true` を 1 回出します (`loading` は `ahead` を持たず、モデルが最初の言葉を言うところまで)。検索のあとの段で待つときも出ます。付けない要求の流れは変わりません。音・画像の同期の API (`/v1/audio/*`・`/v1/images/generations`・OCR ほか) は、本文が音・画像なので待ちの知らせを流しません。
- 200 のあとの失敗 (`rows_busy`・`model_busy`・`upstream_error`・`upstream_refused`・`upstream_silent`) は、OpenAI の形は `data: {"error": {…}}` と `data: [DONE]`、Anthropic の形は `event: error` で言います。知らせを出していなければ、HTTP の 503・502 のままです。

### 3.6 チャット POST /v1/chat/completions

OpenAI の Chat Completions の形です。**`model` に `GET /v1/models` の `id` を書きます。**

```bash
curl -sS $AI_ROUTER_URL/v1/chat/completions \
  -H "Authorization: Bearer $AI_ROUTER_TOKEN" -H "Content-Type: application/json" \
  -d '{"model": "gemma", "messages": [{"role": "user", "content": "こんにちは"}], "max_tokens": 256}'
```

要求の欄 (読むものだけ。ほかは読み飛ばします):

| 欄 | 中身 |
| --- | --- |
| `model` (必須) | 行の id か束の名前。無ければ `400 model_missing`。表に無い・束が持っている行の名前・方針が挙げていない・公開 API の行でトークンが許されていない、のどれも `404 model_not_found` (どれかは言わない) |
| `messages` (必須) | `system`・`developer`・`user`・`assistant`・`tool` のメッセージ。`system`・`developer` はどこにあってもよい。画像は `data:` の URL (`image_url`) だけ |
| `stream`・`stream_options.include_usage` | ストリーム ([§3.5](#35-ストリーム)) |
| `max_tokens`・`max_completion_tokens` | 1 以上の整数 (`invalid_max_tokens`) |
| `temperature` | 0〜2 (`invalid_temperature`)。行の `temperature` より先 |
| `top_p` | 0〜1 (`invalid_top_p`) |
| `stop` | 空でない文字列、または 16 個までの配列 (`invalid_stop`) |
| `response_format` | `text`・`json_object`・`json_schema` (`unsupported_response_format`) |
| `tools`・`tool_choice` | 関数のツール。`tool_choice` は `none`・`auto`・`required`・名指し (`unsupported_tool_choice`・`tool_choice_needs_tools`・`unknown_tool_choice`)。`none` は道具を渡さない |
| `reasoning_effort` | `none` で思考を切る。ほかは深さ |
| `service_tier` | `flex` = `batch`、`priority` = `interactive` (§1.4) |
| `user` | `X-AI-End-User` と同じ名として読む。使えない値は読み飛ばす (断らない) |

- 応答は `chat.completion` で、`model` は呼び手が書いた名前 (束なら束の名前)。思考は `message.reasoning_content`。`finish_reason` は `stop`・`length`・`tool_calls`・`content_filter`。
- **ルーターは呼び手のツールを動かしません。** モデルの呼び出し (`tool_calls`) をそのまま返し、結果は呼び手が次の要求で返します。
- `n` が 2 以上は `400 unsupported_n`。`data:` でない画像の URL は `400 unsupported_image_url`。ルーターは呼び手が指した別の URL を取りに行きません。
- 本文は 64 MiB まで。
- 選んだ行の系統が受けない欄 (`max_tokens_not_supported` など) は、答え方を変えず、コードで断ります。Anthropic の行には `temperature`・`top_p` を**送らず**、`X-AI-Ignored` で知らせます。
- 行の枠は 1 行あたり待ちが 32 件まで (`429 queue_full`)、待つのは最長 600 秒 (`503 rows_busy`)。同じグループの別のモデルが使っていて載せられないときも最長 600 秒 (`503 model_busy`)。

### 3.7 チャット POST /v1/messages

Anthropic の Messages API の形です。`model` の決まり・クラス・窓・ヘッダは §3.6 と同じです。**`max_tokens` は Anthropic の SDK が必須にしますが、AI-Router は必須にしません** (無ければ行の設定)。

- OpenAI の形の要求を Anthropic の行へ、Anthropic の形の要求を Ollama の行へ、どの組み合わせも通ります (ルーターが読んで、選んだ行の API の形で送り、返事を受けた形に書き直します)。
- `system` (最上位) のほか、`messages` の途中に `role: "system"` のメッセージを置けます (Claude Code が出す形)。受け方は [ai-router.md の「途中の `system`」](../ai-router.md#post-v1chatcompletionspost-v1messages)。
- `thinking` は `enabled`・`adaptive` のときだけ思考を頼み (`disabled` と無指定は切る。ただし切れない行は考える)、`output_config.effort` を深さにします。`output_config.format` は `json_schema` だけ。`stop_sequences`・`metadata.user_id` (= `X-AI-End-User`) も読みます。
- **サーバー側の `web_search`**: `tools` に `{"type": "web_search_20250305", "name": "web_search", "max_uses": 5}` を宣言すると、AI-Router がこの機械の SearXNG で検索して続きを作らせます (Claude Code の WebSearch もこれ)。条件は、トークンの `services` に `search`・行が `tools` を呼べる・SearXNG がある。使えないとき宣言すると `400 web_search_not_allowed`・`400 web_search_not_supported`。引用 (`citations`) は付きません。1 つの要求はモデルを最大 10 回呼び、10 回目がまだ検索を頼むと `stop_reason: "pause_turn"` で返ります (そのまま送り返すと続きます)。検索の語は外の検索エンジンへ出ます。詳細は [ai-router.md の「サーバー側の web_search」](../ai-router.md#サーバー側の-web_search)。
- エージェントの CLI (Claude Code) は `ANTHROPIC_BASE_URL=$AI_ROUTER_URL` (末尾に `/v1` を付けない)・`ANTHROPIC_AUTH_TOKEN=<トークン>`・`ANTHROPIC_MODEL=<GET /v1/models の id>` で向けられます ([ai-router.md](../ai-router.md#エージェントの-cli-を向ける))。OpenAI の Responses API (Codex など) は話せません。

### 3.8 埋め込み POST /v1/embeddings

```json
POST /v1/embeddings
{"model": "bge", "input": ["文 1", "文 2"], "encoding_format": "float"}
→ {"object": "list", "model": "bge-m3", "usage": {"prompt_tokens": 920, "total_tokens": 920},
   "data": [{"object": "embedding", "index": 0, "embedding": [0.01, …]}, …]}
```

- `model` (必須): 行の id。行の id でなければ、行の `model` の名前 (`bge-m3`) で探します。方針の `models` が挙げ、系統が `embedding` の行だけが対象です (束は使えません)。無い・許されていないときは `404 model_not_found`。
- `input`: 文字列か文字列の配列 (2048 件まで、本文は 16 MiB まで)。空の文字列・トークンの配列は断ります。
- `encoding_format`: `float` (既定) か `base64` (リトルエンディアンの `f32`)。`dimensions` は `dimensions_not_supported`。
- ベクトルは L2 正規化済みです (公開 API の行は素の呼び出し)。応答の `model` は行の `model` (書いておいてください)。
- 多い件数は 16 件ずつに切って送られ、`interactive` の問い合わせは `batch` の大きな要求の途中に割り込めます。モデルは使うときに載り、アイドル 600 秒で下ります。**下りたあとの最初の 1 件は数秒遅れます** (呼び手の時間切れは数秒より長く)。`batch` は窓 `{"work": {"row": "<行の id>"}}` の下だけで、部屋が無いとき窓は `204` です。

### 3.9 音声 (/v1/audio/*)

どれも、行の選び方・クラス・窓・同時実行は共通です。**行**は、欄 `model` (行の id、または行の `model` の名前) で選び、書かなければトークンが使えるその系統の行のうち、死活が `up`・`unknown`・`down` の順で先の 1 つです。名前が表に無い・方針が挙げていないと `404 model_not_found`。AI サービスが失敗すると `502 upstream_error`。エンジンが頼んだ値を `400`・`422` で断ったときは `422 engine_rejected` と理由 (`error.detail`)。

**`POST /v1/audio/transcriptions`** (multipart。文字起こし)

| 欄 | 中身 |
| --- | --- |
| `file` | 録音。音声か動画 (中身で確かめます)。1 回は `max_file_mb` (既定 1024 MiB) まで |
| `model`・`priority` | 行・クラス |
| `response_format` | `json` (既定。`{"text"}`)・`text`・`verbose_json` (`task`・`language`・`duration`・`text`・`segments[]` (`id`・`start`・`end`・`text`・`avg_logprob?`・`no_speech_prob?`)・`warnings`)・`srt`・`vtt`。ほかは `unsupported_response_format` |
| `language`・`prompt` | 言語コード・初期プロンプト。whisper サービスへ渡す |
| `stream` | `"true"` で SSE (`transcript.text.delta` / `transcript.text.done`)。`response_format` は `json` または `verbose_json` のみ。16 kHz mono PCM WAV で 15 秒を超える録音は窓ごとに `delta` が出て、それ以外は終わってから続けて出ます。`ai-router-client` の `transcribe_stream` が受けます |
| `temperature`・`timestamp_granularities[]` | 読んで使わない (`X-AI-Ignored`) |

同じ録音を同じトークンが同じ行で頼むと、サービスを呼ばず前の結果で答えます (方針の `memo` が `false` のトークンは覚えません)。

**`POST /v1/audio/speech`** (読み上げ)

```json
{"input": "こんにちは", "voice": "<GET /v1/engines の tts.voices[].id>", "speed": 1.0, "response_format": "wav"}
```

`model` (行の id) と `priority` は省けます。

- `input` は 4,096 字まで (`invalid_input`・`input_too_long`)。エンジンが 1 回に取る分を超える文は、文の終わりで切って順に読み、1 つの WAV に繋ぎます。
- `voice` は `GET /v1/engines` の `tts.voices[].id` (無ければ先頭の声。知らなければ `400 unknown_voice`)。`tts-wrapper` の行の声は `voicevox.<数>`・`coeiroink.<数>` (数は 10 桁までの整数)。
- `speed` は 0.5〜2.0 (`invalid_speed`)。`response_format` は `wav` だけ (ほかは `unsupported_response_format`)。
- `stream` を `true` にすると、`audio/wav` をチャンク転送で逐次返します (`tts-wrapper` の行では `/tts/stream` を中継し、最初の片の最初の音が届くまで頭は返りません。複数の片のときは WAV の長さ欄が `0xFFFFFFFF`。ほかの行は 1 片を作り終えてから 1 つのチャンクで出します。`stream` が真偽値でないときは `400 invalid_stream`)。`ai-router-client` の `speech_stream` が受けます。
- `pitch` (−1〜1、`invalid_pitch`)・`intonation` (0〜4、`invalid_intonation`)・`volume` (0〜4、`invalid_volume`)・`pre_phoneme_length` と `post_phoneme_length` (声の前と後の無音の秒数。0〜5、既定 0.1、`invalid_phoneme_length`)・`kana` (真偽。`input` が AquesTalk 風かな記法のとき `true`) は、`tts-wrapper` の行だけの設定です (範囲と既定は `GET /v1/engines` の `tts.params`)。他のエンジンの行 (Kokoro など) では読み捨て、応答の `X-AI-Ignored` に欄の名前を書きます (失敗にはしません。`kana: true` の `input` はふつうの文として読まれます)。`kana: true` の `input` は切らずに 1 回で送ります (記法の途中で切るとアクセントが壊れるため)。エンジンが 1 回に取る 1,000 字を超えると `400 input_too_long`。長い文で切るときは、全部の片に同じ設定を送ります。ラッパーが記法を読めないときは `422 invalid_kana` で、`error.problems` に誤りの位置 (`[{"position": 0, "character": "タ", "reason": "accent_notfound"}]`。`position` は `input` の 0 始まりの文字の位置、`character` はその文字で末尾なら `null`、`reason` は `unknown_text`・`accent_top`・`accent_twice`・`accent_notfound`・`empty_phrase`・`interrogation_not_at_end`。100 件まで) が、`error.detail` に同じことの 1 行 (`accent_notfound at 0 (タ)`) が入ります。
- 応答は `audio/wav` (PCM 16 bit)。声のキャラクターごとの利用規約は AI-Router は判断しません。
- `tts-wrapper` の行では、`input` の代わりに **`accent_phrases`** (下の `POST /v1/audio/accent-phrases` の形。呼び手が直したもの) を送れます。`input` と両方は `400 invalid_input`、形が違うと `400 invalid_accent_phrases` (理由は `error.detail`)、`kana` との併用は `400 invalid_request`、ほかのエンジンの行は `400 accent_not_supported`。
  - VOICEVOX の声 (`voicevox.<数>`): モーラごとの `pitch`・`vowel_length`・`consonant_length` まで効きます。書いていないものは、その声で VOICEVOX が付けます (書いたものは残す)。`speed`・`pitch`・`intonation`・`volume`・`pre_phoneme_length`・`post_phoneme_length` も効きます。VOICEVOX に無いスタイル・歌のスタイルは `400 unknown_voice`。
  - COEIROINK の声 (`coeiroink.<数>`): 効くのはアクセントの位置・句の区切りと無音・無声化 (大文字の母音)・疑問だけです (COEIROINK はモーラの高さと長さを受けない。ラッパーが記法にして読む)。送った高さ・長さは `X-AI-Ignored` に `accent_phrases.moras.pitch`・`accent_phrases.moras.vowel_length`・`accent_phrases.moras.consonant_length` と書きます。記法にして 1,000 字を超えると `400 input_too_long`。
  - `stream: true` でも、作り終えてから 1 度に返します。

**`POST /v1/audio/accent-phrases`** (文のアクセント句。`tts-wrapper` の行だけ)

```json
{"input": "田中太郎", "voice": "voicevox.3"}
```

```json
{"voice": "voicevox.3", "kana": "タナカ'タロー", "warnings": [],
 "accent_phrases": [{"moras": [{"text": "タ", "consonant": "t", "consonant_length": 0.05, "vowel": "a", "vowel_length": 0.1, "pitch": 5.6}, …],
                     "accent": 3, "is_interrogative": false}]}
```

VOICEVOX エディタのように、アクセント句を直して読み上げる画面の出発点です。直した `accent_phrases` を `POST /v1/audio/speech` に送ると、その読みで読み上げます。

- `input` はふつうの文で 1,000 字まで (`invalid_input`・`input_too_long`)。`voice`・`model`・`priority` は読み上げと同じ (`voice` が無ければ先頭の声)。ほかのエンジンの行は `400 accent_not_supported`。
- `accent_phrases` は VOICEVOX (Engine 0.26.1) の `AccentPhrase` の形です。句: `moras`・`accent` (何番目のモーラの後で下がるか。1 から)・`pause_mora` (句の後の無音。無ければ欄が無い)・`is_interrogative`。モーラ: `text` (カタカナ)・`consonant` (無ければ欄が無い)・`vowel` (大文字は無声化)・`consonant_length`・`vowel_length` (秒)・`pitch`。
- **VOICEVOX の声**は、その声での `pitch` と長さが付きます。**COEIROINK の声**は、読みとアクセントだけで、`pitch` と長さの欄がありません (COEIROINK はそれを使わないため)。
- `kana` は同じ読みの AquesTalk 風の記法です (`kana: true` の `input` にそのまま使える)。
- 読めない文字 (絵文字・記号) があると、`accent_phrases` は空・`kana` は `""` で、`warnings` に `[{"code": "unreadable_characters", "characters": ["😀"], "positions": [2]}]` (`positions` は 0 始まりの文字の位置) が入ります。
- 読みは、ラッパーの VOICEVOX が作ります (COEIROINK の声でも VOICEVOX が起動します)。上限は、句 1,000・1 句 64 モーラ・全体 2,000 モーラ。

**`GET /v1/audio/voices/{id}/icon`・`/portrait`・`/policy`** (声のアイコン・話者の立ち絵・利用規約。`tts-wrapper` の行だけ)

- `icon`: 声 (スタイル) のアイコン。`portrait`: 話者の立ち絵。どちらも `image/png`。`policy`: `{"voice", "policy", "license"}` (`policy` は VOICEVOX は Markdown、COEIROINK は文。`license` は COEIROINK だけ。言わないものは `null`)。
- `{id}` は `tts.voices[].id`。ラッパーに無い声は `400 unknown_voice`、ほかのエンジンの声・エンジンが持たない画像は `404 not_found`。
- 初めて聞く話者は、ラッパーのエンジンに聞きます (エンジンが起動し、読み上げと同じく行の順番を待つ。COEIROINK は全員分を 1 度に)。読んだものは AI-Router が覚え (64 MiB まで)、次からはエンジンに聞かずに答えます。覚えている話者の画像と規約は、トークンの同時実行の数 (`concurrency`) に数えないので、声の一覧の画面が一度にたくさん頼んでも `429` になりません (まだ覚えていない話者の要求は、ほかの要求と同じく数える)。応答は、ほかの応答と同じく `Cache-Control: no-store` なので、画面が自分で持ちます。
- 利用規約の判断は呼び手がします (AI-Router は判断しません)。

### 3.10 画像の生成 POST /v1/images/generations

```json
{"model": "flux", "prompt": "a red bicycle", "n": 1, "size": "1024x1024", "response_format": "b64_json",
 "negative_prompt": "blurry", "seed": 42, "steps": 20}
```

- `prompt` は 4,000 字まで (`invalid_prompt`)。`negative_prompt` も 4,000 字まで。
- `n` は 1〜8 で、行の `max_images` (既定 4) まで (`invalid_n`・`n_over_limit`)。
- `size` は `"幅x高さ"`。各辺は 64〜4096 の 16 の倍数で、行の `max_image_side` (既定 1024) まで (`invalid_size`・`size_over_limit`)。書かない (または `"auto"`) と 1024 (行の上限が小さければそれ)。
- `seed` は 0〜4294967295、`steps` は 1〜200 (`invalid_seed`・`invalid_steps`)。
- 応答は `{"created": 1730000000, "data": [{"b64_json": "<PNG の base64>"}]}`。`response_format` は `b64_json` だけです (AI-Router は画像を預からないので、`url` は `400 unsupported_response_format`)。
- `quality`・`style`・`background`・`output_format`・`output_compression`・`moderation`・`user` は読んで使いません (`X-AI-Ignored`)。呼び手が切れると、エンジンのジョブも止めます。
- **入力画像から作る `POST /v1/images/edits`** (multipart): 入力画像を `image` (1 枚、64 MiB まで、中身を見て画像か確かめる) に、ほかの欄 (`prompt`・`n`・`size`・`negative_prompt`・`seed`・`steps`・`model`・`priority`・`response_format`) を同じ名前の文字の欄に入れます。`strength` (0 より大きく 1 以下、`invalid_strength`) はエンジンの欄で、入力画像からどれだけ離れてよいか (1 は新しく描く) です。入力画像を受けるとエンジンが言った行 (`GET /v1/engines` の `image-gen.image_input`) だけに送ります。受けないと分かっている行は `400 image_input_not_supported` で、プロンプトだけで作ることはしません。画像は画像の子が向きを直し、長辺を `size` の長辺までにし、透明な所を白に合成した PNG にしてからエンジンへ送ります (子が無い機械では PNG・JPEG だけが 8 MiB までそのまま。読めない `unreadable_image`・大きすぎる `image_too_large`・ほかの形 `unsupported_image`)。応答は `generations` と同じです。

### 3.11 画像の読み取り (OCR・顔・CLIP)

画像は PNG・JPEG・GIF・WebP・BMP・TIFF で、中身を見て確かめます (ほかは `415 unsupported_media`)。1 枚 64 MiB まで。応答は AI ワーカーの JSON のままです (座標は送った画像に対する 0〜1 の比率)。

| 道 | 要求 (multipart) | 応答 |
| --- | --- | --- |
| `POST /v1/ocr` | `image`。`device` (`auto`・`cpu`・`cuda:<n>`)・`model`・`priority` | `{text, layout, coordinate_space, image_size, provider, device, warnings}` |
| `POST /v1/faces` | `images` (繰り返し)。32 枚まで・合計 128 MiB まで。`frame_ms` (任意): 動画から切った 1 枚ごとの時刻 (ミリ秒、静止画は `null`) の JSON の配列を枚数ぶん (`invalid_frame_ms`) | `{"results": [{"faces": […]} \| {"error"}, …]}` (入れた順) |
| `POST /v1/clip/image` | `/v1/faces` と同じ。`include_perceptual_hash` (`true`・`false`) | `{"results": [{"embedding", …}, …]}` |
| `POST /v1/clip/text` | JSON `{"texts": ["…"], "model"?, "priority"?}`。256 件まで・各 1,000 字まで | `{"model", "vectors": [[…] \| null, …]}` |

同じ画像・行・`device` の OCR は、同じトークンなら前の結果で答えます。

### 3.12 ファイルを預からない

AI-Router は呼び手のファイルを預かりません。**`/v1/files` はありません**。録音・画像・ジョブの入力は、要求の本文で送ります。ルーターが要求の間だけ作業ディレクトリに置き、要求が終われば (切れたときも) 消します。ジョブの出力も、同じ接続で呼び手へ流して消えます。ルーターの再起動のあと残った作業ファイルは、起動のときに消します。

- **種類は中身で決めます**: 音声・動画・画像だけ受けます (ほかは `415 unsupported_media`)。ファイル名と `Content-Type` は信じません。
- 1 回に受けられる大きさ (既定 1024 MiB) を超えると `413 file_too_large`。受け取り中の席が足りないと `429 uploads_busy` (`Retry-After: 5`)。ファイルを受ける要求が 60 秒なにも送らないと `408 upload_idle`。multipart の形が違うと `invalid_multipart`・`file_missing`・`file_twice`・`too_many_files`・`too_many_parts`・`field_too_large`・`invalid_field`。
- 覚えるのは、結果の文字だけです (文字起こし・OCR。方針の `memo` が `true` のトークンだけ。鍵は中身の SHA-256)。

### 3.13 Web 検索 POST /v1/search

この機械の SearXNG で Web を検索します。独自の API です。GPU の順番待ちを通らないので、`batch` も窓なしで受け、窓 (`X-AI-Window`) を書くと `400 window_not_supported` です。

```json
POST /v1/search {"query": "rust async runtime", "count": 5, "language": "ja", "categories": ["general"],
                 "time_range": "year", "allowed_domains": ["docs.rs"]}
→ 200 {"results": [{"title": "…", "url": "https://docs.rs/…", "snippet": "…", "engine": "google, bing", "published": "2026-10-01T00:00:00"}],
       "answers": [{"text": "…", "url": "https://…"}], "infoboxes": [{"title": "…", "content": "…", "url": "…"}], "suggestions": ["…"]}
```

| 欄 | 中身 | 断るとき |
| --- | --- | --- |
| `query` (必須) | 512 字まで | `invalid_query`・`query_too_long` |
| `count` | 1〜20 (既定 10) | `invalid_count` |
| `language` | `all`・`auto`・`ja`・`en-US` の形 | `invalid_language` |
| `categories` | `general`・`images`・`videos`・`news`・`map`・`music`・`it`・`science`・`files`・`social media` | `invalid_categories` |
| `time_range` | `day`・`month`・`year` | `invalid_time_range` |
| `allowed_domains`・`blocked_domains` | ドメインで絞る (64 個まで。スキームとポートと `*` は書かない)。両方は不可 | `invalid_domains`・`conflicting_domains` |
| `priority` | クラス | `invalid_priority` |

- `answers`・`infoboxes`・`suggestions` は SearXNG が言ったときだけ付きます。結果の URL には取りに行きません。語と結果はログに残しません (**語は外の検索エンジンへ出ます**)。
- 失敗: SearXNG が無い `503 not_configured`、答えない `503 unavailable` (`Retry-After: 5`)。使えるかは `GET /v1/capabilities` の `services` の `search`。本文は 64 KiB まで。

### 3.14 窓 (/v1/windows)

裏の処理 (インデックス・定期実行) の呼び手は、やることの一覧を自分で持ち、AI-Router には「今この分だけ送ってよい」という許可 (窓) を求めます。窓の下でだけ `batch` の要求が通ります。**急ぎのチャットや人が待つジョブは窓は要りません。**

```
POST /v1/windows
{"work": {"model": "gemma"}, "pending": 12034, "oldest_age_seconds": 10800, "wait_seconds": 20}
→ 200 {"window_id": "win_…", "row": "gemma", "class": "batch", "max_in_flight": 3, "lease_seconds": 60}
→ 204 (wait_seconds のうちに順番が来なかった。すぐもう一度頼む)
```

- `work` は `{"model": "<行の id か束の名前>"}` (LLM) か `{"row": "<行の id>"}` (どのサービスの行でも) のどちらか 1 つだけ (両方・どちらも無しは `400 invalid_work`)。`class` は書くなら `batch` だけ (`400 window_is_batch`)。`wait_seconds` は最長 20 秒。`pending` と `oldest_age_seconds` が需要です (中身は送りません)。
- 応答の `row` は、呼び手が頼んだ名前 (`work.model` に書いた名前、または `work.row`) です。束を頼んだときも、中のどの行に割り当てたかは言いません。窓の下で束の名前を呼ぶ要求は、AI-Router が窓の行へ回します。
- `max_in_flight` は、トークンの `concurrency.batch` と行の `max_parallel` の小さい方です。`concurrency.batch` が 0 なら `403 class_not_allowed`。行が落ちていれば `503 model_down` (`Retry-After: 5`)。窓を開く要求は `rate_per_minute` に数えます。

```
POST /v1/windows/{id}/renew   {"pending": 11000, "oldest_age_seconds": 10900}   (本文は省ける。20 秒ごとに)
→ 200 {"state": "ok" | "yield", "reason": null | "urgent" | "drained" | "other_model", "max_in_flight": 3, "expires_in_seconds": 60}
→ 404 window_not_found     (窓が無い。期限切れ・返し済み。yield と同じに止める)
DELETE /v1/windows/{id}    → 204 (無い窓を返しても 204)
```

- 窓の下で送る要求には、ヘッダ `X-AI-Window: <window_id>` を付けます。クラスは `batch` (ほかのクラスを書くと `400 window_is_batch`)。窓の行と違うモデルは `400 window_model_mismatch`。窓が無い・ほかのトークンの窓・窓を付けない `batch` は `429 window_required` (`Retry-After: 5`)。窓の同時件数がいっぱいなら `429 window_full`。
- **更新は 20 秒ごとに。** `lease_seconds` (既定 60) 更新が無ければ窓は消えます。AI-Router を再起動しても消えます (404 で知り、取り直します)。
- `yield` を受けたら、走っている要求を終えて窓を返します (`DELETE`)。`yield` の後の新しい要求は `429 window_closing`。30 秒たっても返されなければ AI-Router が取り上げます。`reason`: `urgent` (チャット・利用者が待つジョブが同じグループの別のモデルを待っている)・`drained` (`pending` が 0)・`other_model` (上限の時間 20 分を過ぎ、別のモデルが待っている)。
- 急ぎの要求 (`interactive`・`user_job`) が同じグループの別のモデルを待ち始めると、窓はその時点で閉じ始めます。呼び手が `yield` を聞くのは次の更新ですが、それまでに送った要求は断らずに、急な要求の後ろで待たせて答えます。`interactive` が来ると、窓の下で走っている `batch` の呼び出し (チャットの API で、応答をまとめて返すもの) を止めて、あとで走らせ直します。呼び手には知らせず、同じ答えを返します (詳しくは [ai-router.md の「急ぎの要求が来たとき」](../ai-router.md#窓))。
- 窓は、同じグループにモデルの部屋が無いとき `204` になることがあります。窓が出てもモデルは窓の下の最初の要求で載るので、その 1 件は数秒遅れます。
- 窓の選び方 (載せ替えの順番) は [ai-router.md の「窓」](../ai-router.md#窓)。

### 3.15 ジョブ (/v1/jobs)

エンジンの長い仕事 (数分かかる分離・曲の生成) は、ジョブで頼みます。**ジョブは 1 本の要求の中で終わります**: 入力ファイルは要求の本文で送り、進み具合と出力は同じ接続の応答で受けます。AI-Router は何も預かりません (ジョブの記録も、出力のファイルも)。呼び手が接続を切れば、ジョブは取り消され、作業ファイルは消えます。

```bash
curl -sS -N $AI_ROUTER_URL/v1/jobs -H "Authorization: Bearer $AI_ROUTER_TOKEN" \
  -F 'spec={"kind": "separation", "params": {"stems": ["vocals"]}};type=application/json' -F "input=@song.mp3"
# → 200 multipart/mixed; boundary=…   (ジョブが終わるまで流れ続ける)
```

要求は `multipart/form-data` です。

- part `spec` (`application/json`、512 KiB まで): `{"kind": …, "model"?, "engine"?, "priority"?, "params"?}`。知らない欄は `400 invalid_spec`。
- 入力ファイルの part: **名前は種類を問わず `input`** (1 つだけ。2 つ以上は `400 too_many_files`)。`filename` と `Content-Type` を付けます。大きさは 1 ファイルの上限 (既定 1024 MiB) まで。

応答は `200` と `Content-Type: multipart/mixed; boundary=…` で、ジョブが終わるまで流れ続けます。part は次のどれかです。

| part | 中身 |
| --- | --- |
| 出来事 (`application/json`) `{"type":"progress","state":"queued"\|"loading"\|"running","stage"?,"progress"?,"ahead"?}` | 状態が変わるたび。`state` は、`queued` (行の枠か GPU の順番待ち。`ahead` はその前にいる数)・`loading` (モデルを入れ替えている・読み込んでいる)・`running` (`stage` と `progress` 0〜1 がある) |
| 出来事 `{"type":"heartbeat"}` | 15 秒ごと。何も言うことが無い間も流れが黙らない |
| 成果物 (`Content-Type: <中身の型>`) | ヘッダ `Content-Disposition: attachment; name="<名前>"; filename="<名前>"; filename*=UTF-8''…` と `X-AI-Output-Meta: {"name","mime_type","bytes"}` (非 ASCII は `\uXXXX`)。本文は出力のバイトで、できたものから 1 つずつ流す |
| 最後の出来事 | `{"type":"done","warnings"?:["truncated"]}` か `{"type":"failed","error":{"code","message"}}` |

- 要求の前に断れるもの (方針の `jobs` が `false` → `403 jobs_not_allowed`・種類が無い・大きすぎる・欄の範囲・入力の種類) は、今までと同じ形の 4xx で返し、流れは始まりません。
- **呼び手が切れたら取り消し**: エンジンのジョブも消し (GPU を使い続けない)、作業ファイルを消します。
- **ルーターが途中で止まれば流れが切れます**。呼び手はそのジョブを失敗 (`router_restarted`) として扱い、利用者がやり直します (自動ではやり直しません)。`ai-router-client` は、`done`・`failed` が無いまま流れが終わると `Failed { code: "router_restarted" }` を 1 回出します。
- 要求の欄: `kind` (必須)・`model` (行の id か `model` の名前。書かなければ AI-Router が選ぶ)・`engine` (曲とメッシュのエンジンの種類: `music`・`cover` は `music-gen`・`ace-step`・`yue2-turbo`、`mesh` は `triposr`・`trellis2`。名指した種類の行だけが作る)・`params`・`priority` (既定 `user_job`)。知らない欄は `400 invalid_params` (`params` の中) か `invalid_spec` (外側)。
- 頼むときに確かめられることは、順番を待たずに `400` で返します (入力の種類・欄の範囲・エンジンが言う能力)。

| `kind` | 要る系統 | 入力 | `params` | 出力 |
| --- | --- | --- | --- | --- |
| `separation` | `separation` | part `input` (音声か動画。先頭の 20 分を使う。超えると `done` の `warnings` に `truncated`) | `separation_model` (書かなければ先頭)・`stems` | stem ごとに `<stem>.wav` (か `.flac`) |
| `music` | `music` | なし | `tags` (必須・2,000 字まで)・`lyrics` (16,000 字まで)・`duration` (秒。エンジンの `min_seconds` (既定 5)〜行の上限)・`seed`・`plan` (`full`・`melody`・`off`)・`score` (`abc-yue2` の ABC だけ・64,000 字まで。MIDI・JSON は渡せない)・`only_score`・`candidates` (YuE2-Turbo だけ 2 まで)・`quality` (`draft`・`standard`・`high`。行のエンジンが `qualities` で言う段だけ。言うエンジンの行へ回る) | `music-<n>.<ext>` と、楽譜があれば `score-<n>.abc` |
| `cover` | `music` | part `input` (音声か動画。先頭の 10 分) | `tags` (必須。`only_score` では省ける)・`lyrics` (YuE2-Turbo では必須。歌の無い曲を作れる music-gen の行は無しでもよい)・`seed`・`plan` (`full`・`melody`。書かなければエンジンの既定で、楽譜を扱う music-gen の行では `melody` = 旋律だけ。和音も要るなら `full`)・`only_score` (起こした楽譜だけ。music-gen の行)・`score_format` (`only_score` のときだけ。`abc` (既定)・`json` (ABC に畳む前のイベント)・`midi`・`all` (3 つとも)。`abc` 以外は、採譜の道 (`GET /api/ai/transcribe`) を持つ music-gen の行だけ。どの形も旋律 2 本・コード・構造までで、ベースやドラムは出ない)・`quality` (`draft`・`standard`・`high`。行のエンジンが `qualities` で言う段だけ。言うエンジンの行へ回る) | `music-1.<ext>` と楽譜。採譜 (`only_score`) は `score-1.abc` (`text/vnd.abc`)・`score-1.json` (`application/json`)・`score-1.mid` (`audio/midi`) のうち頼んだもの |
| `upscale` | `upscale` | part `input` (画像) | `upscale_model` (`GET /v1/engines` の `upscale.models[].id`。書かなければ先頭) | `<元の名前>-x<倍率>.png` |
| `video` | `video-gen` | part `input` (画像。**任意**。あれば i2v、なければ t2v) | `prompt` (必須・2,000 字まで)・`steps` (4・6)・`frames` (56・73・90・107・124)・`res` (`640x352`・`704x384`・`864x480`・`1056x576`・`1344x768`)・`seed` | `video.webm` |
| `mesh` | `mesh-gen` | part `input` (画像。必須) | `triposr` の行: `format` (`glb`・`obj`)・`mc_resolution` (32〜320)・`remove_background`・`foreground_ratio` (0.5〜1.0)。`trellis2` の行: `format`・`pipeline`・`seed`・`ss_steps`/`shape_steps`/`tex_steps` (1〜50)・`ss_guidance`/`shape_guidance`/`tex_guidance` (0〜20)・`decimation_target` (10,000〜2,000,000)・`texture_size` (512・1024・2048・4096)・`texture_format` (`webp`・`png`)・`remesh`・`remove_background`・`foreground_ratio` (0.5〜1.0、既定 1.0)。`engine` (`triposr`・`trellis2`) で系統を選べる。書かなければ `params` の欄で決まる ([backends/trellis2.md](../backends/trellis2.md#呼び手の-params)) | `mesh.glb` か `mesh.obj` |

- 入力が要るのに無いと `400 input_missing`、要らないのに書くと `400 input_not_expected`。系統が方針に無ければ `403 service_not_allowed`。方針の `jobs` が `false` だと `403 jobs_not_allowed`。
- 順番: ジョブはトークンとクラスごとの同時実行数に数え、行の枠をクラスの順で待ちます。エンジンは 1 つずつしか受けないので、2 件目は `queued` のまま待ちます (最長 30 分で `failed` / `model_busy`)。`upscale` は `batch` と窓を受けません (`400 batch_not_supported`・`window_not_supported`)。
- `failed` の `error.code` (最後の出来事): `engine_failed`・`conversion_failed`・`unreadable_image`・`image_too_large`・`out_of_memory` (メッシュ: TripoSR の行は `mc_resolution` を下げて、TRELLIS.2 の行は `pipeline` を `512` にするか別の `seed` で頼み直す。動画: エンジンのジョブが `code: out_of_memory` で失敗した。短く・小さくして頼み直す)・`audio_too_long`・`model_busy`・`file_too_large` (出力が 1 ファイルの上限に収まらない)・`internal`。出力は残りません。
- 別の機械のエンジン (`tts-wrapper`・`triposr`・`trellis2`・`hyperflow`) の行で動くもの (読み上げの声・`mesh`・`video`) の仕様と注意は [ai-router.md の「別の機械のエンジン」](../ai-router.md#別の機械のエンジン-tts-wrappertriposrtrellis2hyperflow) にあります。

### 3.16 音声対話 GET /v1/dialogue

全二重の speech-to-speech の対話 (行の系統 `haru-server`、モデルは Haru-4B。バックエンドの仕様は [../backends/haru-server.md](../backends/haru-server.md))。**WebSocket** です。AI-Router は呼び手とバックエンドの間で、メッセージを作り替えずに中継します。

- つなぎ方: `GET /v1/dialogue` に `Authorization: Bearer <トークン>` と WebSocket の upgrade の頭を付けます (HTTP/1.1)。任意の `?model=<行の id>`。トークンを知らなければ upgrade の前に `401 invalid_token`。方針の `services` に `dialogue` が要ります (無ければ upgrade の**後**に `error` `not_allowed`)。クラスは `X-AI-Priority` (対話は `interactive` が前提で、窓は取りません)。
- 順序: upgrade が先。そのあと呼び手が `start` を送り (10 秒以内)、AI-Router が方針・トークンの同時の数・行を調べて、行の枠 (`max_parallel`) と GPU のグループのモデルの利用を待ちます。待つ間 `wait` を送ります。取れたらバックエンドへ張り、`start` をそのまま送って中継を始めます。枠とモデルの利用は会話の間ずっと持ち、どちらかが閉じる・落ちるとすぐ返します。
- **音声** (binary): ちょうど 1 枠 = PCM16 little-endian・mono・24,000 Hz・3,200 サンプル = **6,400 バイト**。両方向。呼び手 → モデル: 利用者のマイクの枠 (実時間)。モデル → 呼び手: `ready` の直後に枠 0、その後は呼び手の枠 1 つにつきモデルの枠 1 つ。`ready` の前に呼び手が送った枠は捨てます。
- **制御** (text、JSON で `type` 付き):

| type | 向き | 中身 |
| --- | --- | --- |
| `start` | 呼び手 → | 最初のメッセージ。`{"type":"start","card":{...},"voice":null,"guidance_scale":1.5,"speak_first":false}`。`card` の欄 (どれも任意・文字列・1,000 字まで): `language` (`ja`・`en`・`zh`・`ko`・`es`・`fr`・`de`・`pt`・`ru`)・`persona`・`name`・`gender` (`female`・`male`)・`backchannel` (`low`・`mid`・`high`)・`other_name`・`relationship`・`situation`。`voice` は `GET /v1/engines` の `dialogue.voices` の名前 (null は既定の声)。`guidance_scale` は 1〜2 に丸められる |
| `wait` | ← | `{"type":"wait","stage":"slot"\|"queue"\|"loading","ahead":n}`。行の枠 (`slot`)・GPU の順番 (`queue`)・モデルの読み込み (`loading`) を待つ間。0 回以上 |
| `ready` | ← | `{"type":"ready","sample_rate":24000,"frame_samples":3200,"max_seconds":N}`。この後に音声が流れる |
| `text` | ← | `{"type":"text","text":"..."}`。モデルの文字の差分 (その枠の音声の後)。利用者の声は文字になりません |
| `error` | ← | `{"type":"error","code":"...","message":"..."}` の後に閉じる。`code`: `invalid`・`unauthorized`・`not_allowed`・`busy`・`model_down`・`no_voice`・`engine_failed`・`timeout` |
| `end` | 両方 | `{"type":"end","reason":"client"\|"time_limit"\|"idle"\|"done"}` の後に閉じる。呼び手が切るときは `end` (`client`) を送るか、ただ閉じる |

- 検査: binary は 6,400 バイトちょうど、text は `type` の分かる JSON。そうでなければ `error` `invalid` で閉じます (作り直し・つなぎ直しはしません)。1 メッセージは 64 KiB まで。
- 上限: `ready` から、行の `max_session_seconds` (既定 1,800 秒) で `end` `time_limit`、呼び手の枠が 15 秒来なければ `end` `idle`。バックエンドも自分の上限を持ちます。
- `busy`: 待ちの上限 (`model_wait`) を過ぎた・トークンの同時の数を超えた。`model_down`: 行が無い・止まっている・繋げない。`engine_failed`: バックエンドが落ちた・断った。`timeout`: バックエンドが `ready` を言わない (5 分)。
- 呼び手の型は Rust の `ai-router-client` (`RouterClient::dialogue`)。呼び手の `reqwest::Client` の upgrade で張ります。

### 3.17 画像の背景を消す POST /v1/images/background-removal

画像 1 枚の背景を消し、前景だけを残した PNG を同じ応答で返します (行の系統 `background-removal`、エンジンは BiRefNet。バックエンドの仕様は [../backends/birefnet.md](../backends/birefnet.md))。独自の API です。

```bash
curl -fsS $AI_ROUTER_URL/v1/images/background-removal -H "Authorization: Bearer $AI_ROUTER_TOKEN" \
  -F image=@photo.jpg -o cutout.png
curl -fsS $AI_ROUTER_URL/v1/images/background-removal -H "Authorization: Bearer $AI_ROUTER_TOKEN" \
  -F image=@photo.jpg -F output=mask -F background_removal_model=matting -o mask.png
```

要求は `multipart/form-data` です。

| 欄 | 中身 | 断るとき |
| --- | --- | --- |
| `image` (必須) | 画像 1 枚。PNG・JPEG・GIF・WebP・BMP・TIFF で、中身を見て確かめる。64 MiB まで | `file_missing`・`file_twice`・`415 unsupported_media`・`413 file_too_large` |
| `output` | `rgba` (既定): 元の色に、前景の確からしさを透明 (alpha) として付けた RGBA の PNG。`mask`: 透明だけの 8 bit の灰色の PNG (白が前景) | `invalid_output` |
| `background_removal_model` | エンジンのモデル (`GET /v1/engines` の `background-removal.models[].id`。BiRefNet は `general`・`matting` (髪や半透明の縁)・`lite` (速く軽い))。書かなければエンジンの先頭 (`general`) | `invalid_background_removal_model` (形)・`422 engine_rejected` (エンジンに無い) |
| `model` | 行の id か `model` の名前。書かなければ AI-Router が選ぶ (`background_removal_model` を持つ行を先に) | `404 model_not_found` |
| `priority` | クラス | `invalid_priority` |

- 応答は `200`、`Content-Type: image/png`、`Content-Disposition: inline; filename="<元の名前>-cutout.png"` (`mask` は `-mask.png`)、本体は PNG です。`X-AI-Row`・`X-AI-Class` も付きます。
- 出力の大きさは入力と同じです (EXIF の向きを直した後の向き)。元から透明な所は、出力でも透明です。アニメーションの画像は最初の 1 枚を使います。
- エンジンが断る画像: 画素数が上限 (`GET /v1/engines` の `max_pixels`。BiRefNet の ai-worker は 36,000,000 = 6000×6000) を超える `413 image_too_large`、画像として読めない `415 unreadable_image`。
- 1 枚は GPU で約 1.2 秒 (RTX 2060 で 1280×886 の写真)、CPU (6 コア) で `general` 約 18 秒・`lite` 約 9 秒です。モデルを読み込む最初の 1 枚と、`background_removal_model` を替えた 1 枚は、6〜11 秒かかります (エンジンが子のプロセスを起こし直す)。行の順番を最長 600 秒待ち、エンジンの処理を最長 300 秒待ちます。
- AI-Router は画像も PNG も預かりません。トークンの方針の `services` に `background-removal` が要ります (無ければ `403 service_not_allowed`。この系統を足す前に作ったトークンには無いので、管理画面で足します)。

## 4. エラー code 一覧

`状態 / code` で判断します。**再試行してよいか**の列: ○ は待てば通る (`Retry-After` があればその秒数。なければ数秒から指数的に増やす)、× は要求を直さないと通らない。

### 4.1 認証・権限

| 状態 | `code` | いつ | 再試行 |
| --- | --- | --- | --- |
| 401 | `invalid_token` | トークンが無い・違う・取り消し済み・一時的に無効 (`WWW-Authenticate: Bearer`)。ルーターに無い道もトークンが無ければこれ | × |
| 429 | `auth_throttled` | 同じアドレスから、トークンを断られた要求が 1 分に 30 回を超えた (`Retry-After`) | ○ (トークンを直してから) |
| 403 | `service_not_allowed` | トークンの方針の `services` にその系統が無い。`kind: "video"`・`"mesh"` のジョブは方針が `video-gen`・`mesh-gen` を挙げていなければこれ | × |
| 404 | `model_not_found` | 名前が表に無い・方針が挙げていない・公開 API の行でトークンが許されていない (どれかは言わない) | × |
| 403 | `class_not_allowed` | `concurrency.batch` が 0 のトークンが窓を求めた | × |
| 403 | `admin_required` | `admin` でないトークンが `/admin/...` を読んだ | × |
| 403 | `origin_not_allowed` | `Origin` 付き (ブラウザ) の要求の出どころが AI-Router 自身のものでない・事前確認 (`OPTIONS`) | × |
| 403 | `jobs_not_allowed` | 方針の `jobs` が `false` (ジョブを頼めない) | × |

### 4.2 要求の形 (400)

| `code` | いつ |
| --- | --- |
| `invalid_json` | 本文が JSON でない・知らない欄 |
| `model_missing`・`messages_missing`・`invalid_message`・`invalid_tool`・`invalid_tool_call`・`invalid_priority` | チャットの要求の形が違う (`messages_missing` は `system` のメッセージしか無いときも) |
| `invalid_end_user`・`invalid_wait_events` | 拡張の見出しの値が使えない (本文の `user`・`metadata.user_id` は断らず読み飛ばす) |
| `unsupported_content`・`unsupported_image_url`・`unsupported_tool`・`unsupported_n` | 音声・文書のブロック、`data:` でない画像の URL、`web_search` 以外の Anthropic が動かすツール、`n` が 2 以上 |
| `images_not_supported` | 画像を、画像を読めない行 (`/v1/models` の `images` が `false`) に送った |
| `invalid_max_tokens`・`invalid_temperature`・`invalid_top_p`・`invalid_stop` | 呼び出しの欄の値が読めない |
| `unsupported_response_format`・`unsupported_tool_choice`・`tool_choice_needs_tools`・`unknown_tool_choice` | `response_format`・`tool_choice` が読めない・道具が無い・名指した道具が `tools` に無い。音声・画像の `response_format` が使えない値のときも `unsupported_response_format` |
| `max_tokens_not_supported`・`temperature_not_supported`・`top_p_not_supported`・`stop_not_supported`・`response_format_not_supported`・`tool_choice_not_supported` | 選んだ行の系統が、その欄を持たない |
| `unsupported_tool_version`・`invalid_web_search_tool`・`invalid_user_location`・`invalid_domains`・`conflicting_domains` | サーバー側の `web_search` の宣言が使えない |
| `invalid_web_search_block`・`invalid_encrypted_content`・`web_search_not_declared` | 送り返した `web_search` のブロックが合わない |
| `web_search_not_allowed`・`web_search_not_supported` | `search` が方針に無い・行がツールを呼べない |
| `invalid_model`・`invalid_input`・`unsupported_input`・`empty_input`・`too_many_inputs`・`unsupported_encoding_format`・`dimensions_not_supported`・`input_rejected` | 埋め込みの要求の形が違う・サーバーが文を断った |
| `invalid_multipart`・`file_missing`・`file_twice`・`too_many_parts`・`field_too_large`・`invalid_field` | ファイルを受ける要求の形が違う |
| `input_twice`・`too_many_files`・`invalid_frame_ms`・`unknown_voice`・`invalid_speed`・`input_too_long`・`invalid_device`・`invalid_prompt`・`invalid_n`・`invalid_size`・`n_over_limit`・`size_over_limit`・`invalid_negative_prompt`・`invalid_seed`・`invalid_steps`・`invalid_strength` | AI サービスの API の欄が違う・行の上限を超える |
| `image_input_not_supported` | `POST /v1/images/edits` を、入力画像を受けないと分かっている行に頼んだ (プロンプトだけで作ることはしない) |
| `invalid_pitch`・`invalid_intonation`・`invalid_volume`・`invalid_phoneme_length` | 読み上げの設定が範囲の外 |
| `invalid_accent_phrases`・`accent_not_supported` | 読み上げの `accent_phrases` の形が違う (理由は `error.detail`)・アクセント句を読まない行 (`tts-wrapper` でない) |
| `invalid_request` | 文字の欄に文字列でない値 (読み上げ・画像の生成・OCR・顔・CLIP)・`include_perceptual_hash` が読めない |
| `invalid_kind`・`input_missing`・`input_not_expected`・`invalid_params`・`invalid_engine`・`unknown_separation_model`・`invalid_stems` | ジョブの要求の形が違う (`invalid_engine` は `engine` がその種類の系統でない・`video`・`upscale`・`separation` で `engine` を書いた。`mesh` の `engine` は `triposr`・`trellis2`) |
| `invalid_frames`・`invalid_res` (`invalid_prompt`・`invalid_steps`・`invalid_seed` も) | `video` の `params` がエンジンの取れない値 |
| `unsupported_image` | `video` の先頭の画像が PNG・JPEG でない (画像を読む子が入っていない機械だけ) |
| `unknown_upscale_model`・`unreadable_image`・`image_too_large`・`batch_not_supported`・`window_not_supported` | 高解像度化の要求が合わない |
| `invalid_output`・`invalid_background_removal_model` | 背景を消す要求の `output` が `rgba`・`mask` でない・`background_removal_model` の形が違う (`[A-Za-z0-9_.-]` の 64 字まで) |
| `invalid_query`・`query_too_long`・`invalid_count`・`invalid_language`・`invalid_categories`・`invalid_time_range`・`invalid_domains`・`conflicting_domains`・`window_not_supported` | Web 検索の要求が使えない |
| `invalid_tags`・`invalid_lyrics`・`lyrics_required`・`invalid_plan`・`plan_not_supported`・`invalid_score`・`score_not_supported`・`only_score_not_supported`・`invalid_quality`・`quality_not_supported`・`invalid_score_format`・`score_format_not_supported`・`invalid_candidates`・`candidates_not_supported`・`duration_required`・`duration_not_accepted`・`invalid_duration`・`audio_input_not_supported` | 音楽・カバーの欄が、行のエンジンの取れないもの |
| `window_is_batch`・`window_model_mismatch`・`invalid_work` | 窓: `batch` でないクラスを言った・窓の行と違うモデルを呼んだ・`work` に `model` と `row` の両方か、どちらも無い |
| `invalid_policy`・`invalid_token_request`・`invalid_endpoints`・`invalid_bundles` | 管理の API。理由は `error.detail` |
| `invalid_disabled` | 管理の API: 無効にする・戻す名前が空 |

400 は直さないと通りません (再試行 ×)。

### 4.3 混雑・待ち (429・503)

| 状態 | `code` | いつ | 再試行 |
| --- | --- | --- | --- |
| 429 | `too_many_running` | クラスごとの同時実行数を超えた (`Retry-After: 1`) | ○ |
| 429 | `rate_limited` | 1 分あたりの要求数を超えた (`Retry-After` は次の 1 分まで) | ○ |
| 429 | `queue_full` | 1 つの行で待てる 32 件を超えた (`Retry-After: 5`) | ○ |
| 429 | `window_required` | `batch` の要求が窓の外 (`Retry-After: 5`)。窓を取って `X-AI-Window` を付ける | ○ (窓を取ってから) |
| 429 | `window_closing`・`window_full` | 窓が `yield` と言われた後 (`Retry-After: 5`)・窓の同時件数がいっぱい (`Retry-After: 1`) | ○ |
| 429 | `uploads_busy` | 受け取り中のファイルが上限 (トークンごとの数・一時の領域・トークンの要求の持ち分) に達している (`Retry-After: 5`) | ○ |
| 503 | `model_down` | 行が死活の巡回で落ちていた (束なら全部)。ジョブでは、画像を読む子が入っていない・動かない (`Retry-After: 5`) | ○ |
| 503 | `model_disabled` | 管理者がそのモデル (行・その GPU グループ・束) を一時的に無効にしている。束は、無効でない行があればそれで動くので、これは束の行が全部無効か、束自体が無効のとき。`Retry-After` は付けない。`GET /v1/models` では `state: "down"` | △ (管理者が戻すまで通らない。別のモデルを選ぶ) |
| 503 | `rows_busy` | 行の枠を最長 600 秒待っても取れなかった (`Retry-After: 5`) | ○ |
| 503 | `model_busy` | 同じグループのほかのモデルが使っていて、最長 600 秒待っても載せられなかった (`Retry-After: 5`)。埋め込みでは、サーバーの枠を 1 バッチ分、最長 600 秒待っても取れなかった。ジョブでは待ちが最長 30 分 | ○ |
| 503 | `not_configured`・`unavailable` | Web 検索: SearXNG が無い (`Retry-After` なし)・答えない (`Retry-After: 5`) | `unavailable` は ○ |

### 4.4 ファイル・ジョブ・サーバー側 (そのほか)

| 状態 | `code` | いつ | 再試行 |
| --- | --- | --- | --- |
| 404 | `window_not_found` | 更新した窓が無い (期限切れ・返し済み)。`yield` と同じに止める | × (窓を取り直す) |
| 404 | `not_found` | 道が無い (トークンあり)。管理の API では名指したトークンが無い | × |
| 408 | `upload_idle` | ファイルを受ける要求が `upload_idle_seconds` (既定 60 秒) なにも送らない | ○ |
| 413 | `file_too_large` | 1 ファイルが 1 回に預けられる大きさ (既定 1024 MiB) を超えた | × |
| 415 | `unsupported_media` | 中身が、ルーターが扱う音声・動画・画像ではない | × |
| 413 | `image_too_large` | 背景を消す画像の画素数が、エンジンの上限を超えた (3.17) | × (縮めて送る) |
| 415 | `unreadable_image` | 背景を消す画像を、エンジンが画像として読めなかった (3.17) | × |
| 409 | `own_token` | 管理の API: 呼んでいるトークン自身を取り消す・自身から `admin` を外す | × |
| 422 | `invalid_kana` | `kana: true` の読み上げの記法を、ラッパーが読めない。誤りの位置は `error.problems` (3.9) | × (直して送る) |
| 422 | `engine_rejected` | エンジンが、頼んだ値を `400`・`422` で断った (範囲外の `steps`・効かない `negative_prompt`・最小より小さい辺・声の誤りでない読み上げの値など)。エンジンの言葉は `error.detail` に `<エンジンの code>: <message>` で入る (300 字まで、URL・パスは `<removed>`)。画像の生成・読み上げ・OCR などの同期の呼び出しで、エンジンの code が付いた断りのとき | × (値を直してから) |
| 502 | `upstream_error` | 行のサーバーが失敗した (エンジンの `401`・`404`・`409`・`5xx`・code の無い 4xx・接続の失敗。中身は答えにもログにも出さない) | ○ (数回まで) |
| 502 | `upstream_refused` | チャットで、行のモデルのサーバーが要求そのものを断った (`408`・`429` を除く 4xx。読めない画像・窓を超えた入力など)、または行がその要求を受けられない。同じ要求は同じに断られる (v0.11.1) | × (要求を直す) |
| 502 | `upstream_silent` | チャットで、行のモデルのサーバーが 600 秒なにも送らなかった (答えの頭の前・流れの途中)。流れ続ける答えは長さで切らない (v0.11.1) | × (すぐには送らない) |
| 500 | `internal` | ルーター自身の不具合 (ログに出る) | ○ (数回まで) |

## 5. 上限の一覧

| 項目 | 値 | 出どころ |
| --- | --- | --- |
| チャットの本文 | 64 MiB | 実装の定数 |
| 埋め込みの `input` | 2048 件・本文 16 MiB・16 件ずつ処理 | 実装の定数 |
| 行の枠で待てる数・待つ時間 | 1 行 32 件・最長 600 秒 | 実装の定数 |
| モデルの載せ待ち | 最長 600 秒 | 実装の定数 |
| 読み上げの `input` | 4,096 字 | 実装の定数 |
| 画像の生成 | `prompt` 4,000 字・`n` 1〜8・辺 64〜4096 (16 の倍数)・行の上限でさらに切る | 実装・行の `max_images`・`max_image_side` |
| 画像 1 枚 (OCR・顔・CLIP) | 64 MiB・顔と CLIP は 32 枚・合計 128 MiB・CLIP の文は 256 件・各 1,000 字 | 実装の定数 |
| 画像の背景を消す | 画像 64 MiB・画素 36,000,000 (BiRefNet の ai-worker)・出力の PNG 160 MiB・エンジンの処理 300 秒 | 実装の定数 |
| 検索 | 語 512 字・`count` 20・ドメイン 64・本文 64 KiB | 実装の定数 |
| ファイル | 1 回 1024 MiB・受け取り席はトークンごと 4・結果の記憶 64 MiB・3,600 秒 | 設定 `[files]` の既定 |
| 窓 | `wait_seconds` 20・更新 20 秒ごと・lease 60 秒・最低 3 分・最長 20 分 | 実装・設定 `[arbiter]` の既定 |
| ジョブ | 待ちは最長 30 分・止まっていないことの印 (`heartbeat`) は 15 秒ごと | 実装の定数 |
| クラスの同時数・1 分の回数 | 4・2・2 / 600 (トークンの方針) | 方針の既定 |

運用者が設定で変えた値は、ここの数字と違うことがあります。トークンの値は `GET /v1/capabilities` の `token` で読めます。

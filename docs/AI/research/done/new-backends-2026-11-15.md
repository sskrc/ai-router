# 新しいバックエンド 4 つの調査 (HyperFlow・TripoSR・VOICEVOX/COEIROINK・llama.cpp のアンロード)

> 2026-11-15: この調査から出た修正 (方針 [new-backends-2026-11-15.md](../../plan/done/new-backends-2026-11-15.md) の全段) は全部入ったので、`done/` に移した。別の PC の実エンジンでの確認と、そこで見つかる不具合の修正は、利用者の指示で行わないことにした (実エンジンでの確認は未実施。各段の記録の「見られなかったこと」に書いてある)。

利用者が `docs/NewBackends/` に置いた仕様 4 つを、AI-Router の今の仕組みに当てて読んだ記録。**事実だけ**で、直し方は [new-backends-2026-11-15.md](../../plan/done/new-backends-2026-11-15.md) (方針) に書く。2026-11-15。
読んだコードは `~/Desktop/ai-router` の `main` (A3 の未コミットの変更は見ていない)。読んでいない所は末尾にまとめる。

## 1. 言葉

AI-Router に `Kind` という型は無い。バックエンドの種類は 4 つの言葉で決まる。

| 言葉 | 中身 | 置き場 |
| --- | --- | --- |
| サービス (`service`) | 表の行が名指す名前 (`kokoro`・`image-gen`・`yue2-turbo` …) | `deploy/ai-services.json` の 1 つ |
| 系統 (`Family`) | バックエンドが話す**取り決め**。コードは系統だけを見る | `contract/src/ai_services.rs` |
| 仕事の種類 (`ServiceKind`) | トークンの方針 `services` と `/v1/capabilities` の単位。12 個 (`llm`・`embedding`・`whisper`・`ocr`・`faces`・`clip`・`tts`・`separation`・`upscale`・`image-gen`・`music`・`search`) | 同上 |
| 動かす物 (`runtime`) | このリポジトリが動かす物。無ければ「別の機械のエンジン」で、セットアップは何も入れず行の URL で指す | `ai-services.json` |

系統は 9 つ: `llm`・`ai-worker`・`whisper`・`tts`・`separation`・`image-gen`・`music-gen`・`yue2-turbo`・`embedding`。系統から仕事の種類への写しは `ServiceKind::of_service`。`music-gen` と `yue2-turbo` は系統が 2 つで仕事の種類は 1 つ (`music`)。

## 2. 別の機械のエンジンの今の形

`runtime` の無い 3 つ (`image-gen`・`music-gen`・`yue2-turbo`) が先例。

| | `image-gen` | `music-gen` | `yue2-turbo` |
| --- | --- | --- | --- |
| 取り決め | `docs/ai-service-protocols.md` のジョブ (`/api/ai/generate` で作る・聞く・出力を 1 つずつ取る・消す) | 同じジョブ + `GET /api/ai/music` で能力 | **Turbo の API そのもの** (`/v1/jobs`・`/v1/covers`・`/internal/load` ほか) |
| 鍵 | 行の `api_key` があれば `Authorization: Bearer` を行の URL にだけ付ける。空なら何も付けない | 同じ | 同じ (Turbo の `YUE2_API_KEY`) |
| 死活 | `GET /api/ai/status` | 同じ + 能力 | `/internal/load` の `ready` (`liveness.rs` の `probe` に系統で分岐) |
| 順番待ち | 行の枠 (`max_parallel`、既定 1) → モデルの使用 (arbiter) | 同じ | 同じ。ただし**下ろせない**ので行のグループは専用 |
| 下ろす | `POST /api/ai/unload` | 同じ | 無い (`can_unload: false`、同じグループに他を置くと `check_ai_endpoints` が断る) |
| 呼び出しの形 | `POST /v1/images/generations` (OpenAI。呼び手が待つ間エンジンのジョブを追い、切れたら DELETE)。ジョブの API には `image-gen` の種類が無い | `POST /v1/jobs` の `music` | 同じ + `cover` |
| 出力 | ジョブの出力を 1 つずつ上限付きで取り、**中身の形を検める** (PNG・音声は ffmpeg で読めるか) → トークンの仮置きに `adopt_output` | 同じ | 同じ |
| 能力 | `/v1/engines` の `image-gen` (行の `max_images`・`max_image_side`) | `/v1/engines` の `music` | 同じ |

- **系統が違えば取り決めも違う**ので、Turbo は別の系統にした (`yue2-music-backends-2026-10-29.md`)。系統を足すと、`MusicEngine` のような**系統で分ける 1 つの面**を `ai_service_client/` に置き、上のコード (ジョブ・道具・ベンチ) は面だけを見る。
- 行の URL を検めるものは、行を書く管理者を信じる前提のほかは `row_reach` (ループバック / 私的 / 公開の 3 つ) だけ。**公開アドレスの URL は `HostedApi` と見なされ、GPU の順番待ちを通らず (`takes_gpu` が偽)、`external_providers` の無いトークンには見えない**。鍵の無いエンジンの行に、公開アドレスを書くことを断る検査は**無い**。
- HTTP のクライアント `Clients::ai` は**リダイレクトを辿らない**。エンジンが返した絶対 URL を取りに行く道は、今のコードに無い (出力は `/api/ai/jobs/{id}/outputs/{n}` の固定の道)。

## 3. 行の表と arbiter と使い方 (新しい系統が通る所)

| 所 | 事実 | 出典 |
| --- | --- | --- |
| 行 | `AiEndpoint {service, url, group, api_key, id, model, max_parallel, max_images, max_image_side, max_duration, license_note, allowed_models, benchmark …}`。どの欄を持つかは系統ごとの `RowField` の表 (`ai_backends::traits`)。管理画面はこの表から行の編集を描く (`AI_SERVICE_TRAITS` を Rust の試験が `ai-types` に書く) | `core/src/ai_backends.rs` |
| 追加の手順 | `deploy/ai-services.json` に 1 行 + `Family` に 1 つ + `traits` の分岐 + (仕事の種類を足すなら) `ServiceKind` の 3 か所 + 管理画面の `SERVICE_KINDS`・アイコン・訳 + セットアップの方針の一覧 (`setup/lib/ai-services.sh`・`router/src/setup_files.rs:175`) + 試験の方針 (`testing.rs:56`) | `image-gen` の出現箇所を数えた (約 20 ファイル) |
| 死活 | 15 秒ごとの巡回 1 つ。表の (サービス, URL) ごとに probe。LLM は `LlmServer::probe`、`yue2-turbo` と `embedding` は専用、**ほかは `GET /api/ai/status`** (`busy`・`loaded` を読む) | `router/src/liveness.rs` |
| 能力 | 同じ巡回のあと、答えた行のエンジンに尋ねる (`engine_info::warm`)。尋ねるのは `separation`・`tts`・`music`・`image-gen`・`clip` だけ。`GET /v1/engines` は種類ごとの項目 | `router/src/engine_info.rs` |
| GPU の順番待ち | 呼び出しは `Call::begin` (方針・クラス・窓・トークンの同時実行数・行の選び方) → `engage` (行の枠 → モデルの使用)。モデルは `(group, service, model="")` 1 つ。**モデルの大きさ**は、AI サービスなら `GET /api/ai/status` の `vram_bytes` を 10 秒ごとに読む (`vram.rs`)。読めなければ**そのモデルは 1 つずつ**載る。グループの量は `[groups.*]` かこの機械の GPU が 1 枚のとき | `router/src/calls.rs`・`vram.rs` |
| 下ろす | `EndpointEvictor` → `evict_model`。LLM はその系統の `release_model` (Ollama は `keep_alive: 0` + 確認、**`openai` 行と `anthropic` 行は何もしない**)。AI サービスは `AiService::unload` = `POST /api/ai/unload` (`traits.can_unload` が偽なら送らない)。**失敗は捨てる** (`let _ =`) | `core/src/gpu_group.rs`・`llm-wire/src/llm.rs:337` |
| 下ろせない系統 | `ServiceTraits::needs_group_alone()` = `!can_unload && family != Embedding`。`check_ai_endpoints` が、同じグループに別のサービスの行があれば `GroupOfItsOwn` で断る。**`traits` は系統ごとで、行ごとではない** | `ai_backends.rs:122`・`config.rs:396` |
| ジョブ | `POST /v1/jobs {kind, input.file_id, model, engine, params, priority}`。`kind` は `separation`・`music`・`cover`・`upscale` の 4 つ (`jobs::Kind`、クライアントの `JobKind`)。`job_api::create` が検査 → `job_runner::spawn` が `engage` の後に仕事ごとの関数を動かす。出力は `files.adopt_output`。ジョブは再起動で `failed (restarted)`。待つのは最長 30 分、エンジンの結果を待つのは `JOB_MAX_WAIT` 3 時間 | `router/src/job_api.rs`・`job_runner.rs`・`engine_jobs.rs` |
| 仮置きのファイル | 種類は `sniff::Kind` = `Audio`・`Video`・`Image`・`Text` (Text はジョブの出力だけ)。アップロードは先頭のバイトで種類を決め、ほかは 415。ジョブの出力の種類はジョブの言うまま。1 ファイルの上限 `[files] max_file_mb` (既定 1024) | `router/src/sniff.rs`・`files.rs` |
| 互換 API | OpenAI の `POST /v1/audio/speech` (**既にある**。JSON `{model, input, voice, speed, response_format}`、`wav` だけ、4,096 字まで、1,000 字ごとに切って `/api/ai/speech` に送り 1 つの WAV に繋ぐ)・`/v1/images/generations`・`/v1/audio/transcriptions`。声の `id` は `[A-Za-z0-9_.-]` の 64 字まで (**`:` は通らない**) | `router/src/audio_api.rs`・`core/.../heavy.rs:256` |
| クライアント | `ai-router-client`: `engines()` (`Engines` の項目は種類ごと)・`create_job` (`JobKind`)・`speech`・`generate_images`・`upload_file` ほか | `router/client/src/` |
| 管理画面 | 行の編集は `traits` から。`SERVICE_KINDS` (トークンの方針の選択肢)・`serviceIcons.ts`・訳 (`ja.json`・`en.json`) を系統・種類ごとに持つ | `apps/ai-router-admin/src/` |
| 露出 | 同じ機械のサービスは `127.0.0.1` 固定 + nftables (`owner-<名前>.nft`)。別の機械のエンジンは**行の URL で指すだけ**で、AI-Router は何も入れず、何も絞らない (向こうの機械の仕事) | `docs/setup.md`・`ai-service-protocols.md` |

## 4. 新しい 4 つの仕様と、今の仕組みへの当てはまり

### (1) HyperFlow H3 Flash (動画 + 音声を同時に生成)

- **API**: `POST /api/jobs` (JSON、`prompt`・`mode` = `t2v`/`i2v`/`flf2v`/`ref`・`steps` 4|6・`frames` 56/73/90/107/124・`res` 5 種・`seed`・画像は base64) → `202 {"id"}`。`GET /api/jobs/<id>` (`queued`/`running`/`done`/`error`/`cancelled`・進捗・完了で `url` = `/out/<id>.webm`)。`POST /api/jobs/<id>/cancel`・`GET /api/status`・`POST /api/offload {"target": "gpu|ram|all", "force"}`。キュー最大 8。**APIキー認証あり** (`H3UI_API_KEY`・`Authorization: Bearer` / `X-API-Key` / Basic。`H3UI_NO_AUTH=1` で認証なし。11-15 の更新。文書の古い節には「認証はありません」が残る)。
- **当てはまる**: ジョブ型・取り消しがある・進捗が取れる・アンロード相当 (`/api/offload`) がある・`status` で死活が取れる。
- **当てはまらない**:
  - 道が `/api/ai/*` でも `/v1/jobs` (Turbo) でもない (**新しい系統**になる)。
  - ジョブの**状態の名前**が違う (`error`)。**ジョブの消去が無い** (`out/<id>.webm` が向こうに残り続ける)。**冪等のキーが無い** (開始の答えが失われると、向こうに誰も追えないジョブが残る)。
  - 出力は**相対 URL** (`url`)。取りに行く道が今は固定の `/outputs/{n}` だけ。
  - **モデルは常駐しない** (1 ジョブ = 1 `sd-cli` プロセス)。VRAM を使うのは動いている間だけ (約 15.8 GB) で、RAM は約 35 GB。`/api/status` に `vram_bytes` の形は無い (`gpu.processes` はある)。
  - 1 ジョブが 45 秒〜11 分半 (15 秒の動画)。入力は 1 つの画像ではなく、モードにより 0/1/2 枚か参照動画 (base64 の JSON)。
  - 値の一覧 (`frames`・`res`) は文書の表で、**エンジンが能力として答える道は無い**。
- **ライセンス** (HF のページを読んだ): 重みは MiniMax H3 Community License。EU・英国・韓国・米国は事前の許諾が要る (ページの言い方)。公開した生成物は AI 生成と明示。年商 2,000 万ドル超は許諾が要る。**この重みで作った製品は UI に "MiniMax H3" を目立つように表示する**。ホスト型サービスとして出すのは禁止されていないが、V.5 の安全策・利用者を V と利用規約に縛る・出力で他の AI を訓練しない、の条件が付く。コードは「ライセンスなし」(文書より)。

### (2) TripoSR (画像 → 3D メッシュ)

- **API** (FastAPI): `GET /status`・`POST /load`・`POST /unload?full=`・`POST /generate` (multipart: `image`・`format` glb/obj・`mc_resolution` 32〜320・`remove_background`・`foreground_ratio`) → 200 でバイナリ (`model/gltf-binary` / `text/plain`)。エラー: 400・**507 (CUDA メモリ不足、モデルは解放して返す)**。推論・ロード・アンロードは 1 つのロックで直列。`--idle-timeout` で自動アンロード。`--host` 既定 127.0.0.1。**`X-API-Key` 認証** (`TRIPOSR_API_KEY`。無いと起動を拒否、`--no-auth` で無効。`/docs` は認証なし。11-15 の更新)。
- **当てはまる**: ロード/アンロード/状態がある (`/status` の `model_on_gpu`・`vram_*_mb`)。入力は 1 つの画像。
- **当てはまらない**: 道が `/api/ai/*` でない。**同期型** (最大 `timeout=300` の 1 本の接続で待つ)。**待ちの数も順位も見えず、接続を切っても推論は止まらない** (文書に取り消しの道が無い。切ったときの動きは書かれていない)。出力が 3D のバイナリで、`sniff::Kind` に 3D が無い。`/unload` は推論の完了まで待つ。
- **ライセンス**: MIT (GitHub の README「コード・学習済みモデルを含め MIT」を読んだ。LICENSE の全文は読んでいない)。

### (3) VOICEVOX + COEIROINK のラッパー

- **API** (`:50031`): `GET /speakers` (`engine` で絞る)・`POST /tts` (WAV を返す)・`POST /tts/stream` (チャンクの WAV。VOICEVOX は本物、COEIROINK は文ごとの擬似)・`GET /engines`・`POST /engines/{name}/load|unload` (`force`)・`POST /unload`・`GET /health`・`/raw/{engine}/...`。声の ID は `voicevox:<styleId>`・`coeiroink:<speakerUuid>:<styleId>`・`coeiroink:<styleId>`。本文は `text`・`voice`・`speed`・`pitch`・`intonation`・`volume`・`pre/post_phoneme_length`・`sampling_rate`・`kana`。出力は 16 bit・モノラル PCM の WAV。エンジンは**遅延起動**で、アンロードは**プロセスの停止**。**APIキー認証は任意** (`TTS_API_KEY`、カンマ区切りで複数。`X-API-Key` か Bearer。空なら認証なし。`GET /health`・`/ui`・`/docs` は認証不要。11-15 の更新)。
- **当てはまる**: 1 回の要求で WAV が返る (`tts` 系統と同じ形)。アンロード・死活 (`/health`)・状態 (`/engines`) がある。仕事の種類は既存の `tts`。
- **当てはまらない**: 道と本文の欄が違う (`/api/ai/speech`・`/api/ai/voices`・`/api/ai/about`・`/api/ai/status` が無い)。声が**話者 → スタイル**の入れ子で、ID に `:` を含む (今の `Voice.id` は `:` を通さない)。**`GET /speakers` は VOICEVOX 側を取るために VOICEVOX を起動する** (死活の巡回が 15 秒ごとに呼べば、エンジンが常駐してしまい、arbiter の外で GPU を使う)。**`about` (クレジット) が無い**。モデルの大きさ (VRAM) を言わない (`/engines` は RSS だけ)。アンロードの 409 (処理中)。GPU 版も CPU 版もある (`*_DEVICE`)。
- **規約**: VOICEVOX・COEIROINK のキャラクターごとの利用規約 (クレジット・商用) は、この調査では読んでいない。ラッパーは何も言わない。

### (4) `other.md`「llama.cpp のために OpenAI 互換の API にモデルをアンロードする機能を追加する」

1 行で曖昧。次の事実から、2 つの読み方がある。

- 今の `openai` 行 (llama-server) は、アンロード命令が無いので何も送らない (`docs/ai-features.md` 110〜112 行、`llm.rs` の `release_model`、`LlmProvider::unloads` は Ollama だけ)。**呼び出し側の読み**: 「AI-Router が llama-server へ下ろす命令を送れるようにする」。
- AI-Router 自身の互換 API (`/v1/models` ほか) に、呼び手が「このモデルを下ろす」と頼む口は**無い**。下ろすのは arbiter だけ。**公開 API の読み**: 「その口を足す」。
- 利用者の 11-14 の決め (`decisions-2026-11-14`) に、「llama.cpp のルーターモードに `POST /models/unload` がある、までを答えた」とある。**調査は続けなくてよい**とされた。

**llama.cpp の server の README** (ネットで読んだ。`tools/server/README.md`。README は長く、API の節は 2 回に分けて読んだ):

| 事実 | 内容 |
| --- | --- |
| ルーターモード | `llama-server` を**モデルを指定せず**に起動する。`--models-dir`・`--models-preset` (INI)・`--models-max` (既定 4、0 = 無制限)・`--models-memory-margin` (空きを保ち、入らなければ LRU で下ろす)・`--models-autoload`/`--no-models-autoload` (既定は自動でロード) |
| 振り分け | POST は本文の `"model"`、GET はクエリの `model`。`?autoload=true|false` で 1 回ごとに上書き |
| `POST /models/load` | 本文 `{"model": "<id>"}` → `{"success": true}` |
| `POST /models/unload` | 本文 `{"model": "<id>"}` → `{"success": true}` (README の例は末尾にカンマがあり JSON として不正) |
| `GET /models` | `data[]` の各項目に `status.value` = `unloaded`・`loading`・`loaded`・`sleeping`・`downloading`・`incomplete`。`architecture.input_modalities`/`output_modalities`。`?reload=1` で一覧を読み直す |
| `--sleep-idle-seconds` | 何も来ない時間のあと、モデルと KV キャッシュを RAM から下ろす。新しい要求で自動で戻る。`GET /health`・`/props`・`/models`・`/metrics` は時計を進めず、起こさない。状態は `/props` の `is_sleeping` (ルーターは `/props?model=`) |
| 単体のモデルのサーバー | アンロードの API は**書かれていない**。解放の手段はスリープだけ (自動) |
| 鍵 | `--api-key` が `/models/*` にも掛かるかは**書かれていない**。免除と書かれているのは `GET /health` だけ |

- AI-Router の同梱の llama.cpp は **b10087** (`native-stack.manifest.json`)。**この版にルーターモードがあるか・`/models/unload` の道が README のとおりか、は読んでいない**。
- OpenAI 互換の口の URL は `http://host:8080/v1` の形 (`LlmProvider::url_example`)。ルーターの `/models/...` は `/v1` の外 (`openai_compat::server_root` がある)。

## 5. ai-chat 側の事実

`~/Desktop/ai-chat` (`apps/backend-rs/`)。読んだのは `server/src/turns/{media,services}.rs`・`harness/src/tool_spec.rs`・`host-contract`・`chat-ui/src`・`chat-sdk-ts/src/status.ts`。

- **道具は `server/src/turns/media.rs` の `table()`** に 1 行ずつ。`Tool {spec: ToolSpec, needs: Needs, makes_files}`。`generate_image`・`generate_music`・`generate_music_turbo`・`cover_music` は `ToolJob::Generation`。**出す条件は 2 段**: 行の `Switch` (`router_offers(offer, ServiceKind::X)`: AI-Router の `/v1/capabilities` でトークンがその種類を使え、死活が `up`、と答えたとき。`unknown` は出さない) と `Needs::Router {service, engine, files}`。呼ぶときにも同じ検査を再度行う。`capabilities` の道具の名前は `server/src/capabilities.rs` が `offered_tools` から作る。
- **ジョブの流れ**: 道具が会話のファイル `chat:<id>` を AI-Router の仮置きに貸す → `JobRequest {kind, input_file_id, engine, params}` → `RouterSide` が `JOB_POLL` 700 ms ごとに聞き、**道具の呼び出しが終わるまで待つ** (`JOB_TIMEOUT` = 1 時間) → 出力を会話のファイルに取り込む (`keep`)・AI-Router の側を消す。止めたターンは AI-Router のジョブと貸したファイルを消す。ターン全体の長さの上限は**読んでいない**。
- **確認のカード**: `approval_of` が `HostApproval` を返す。今は `yt_dlp_*` だけが `AfterRead`/`Always`。`None` の生成の道具は確認なしで走る。カードを作る `ytdlp::card` は **yt-dlp 専用の作り** (`OUTBOUND_KIND`・URL の検査)。
- **ファイルの種類** (`files::Kind`): `Image`・`Audio`・`Video`・`Text`・`Document`。`kind_of(mime)` は、種類の頭が `image/`・`audio/`・`video/`・`text/` でなければ `Document`。**`model/*` は `Document`**。
- **chat-ui**: `MessageAttachments` は画像・音声 (`<audio>` の小さなプレーヤー)・動画 (`<video controls>`) を描き、ほかはファイルのカード (名前・種類・大きさ) で、保存のボタンがある。3D の部品は無い。
- **読み上げ**: **道具ではなく UI の機能**。呼び手のアプリが `ChatTransport` に `SpeechSource` (声の一覧 `Voice {id, name, lang}`・`EngineAbout`・プレーヤー) を渡す。`/v1/engines` の `tts` の声と `about.credits` がそのまま画面の選択肢とクレジットになる。`speech_output` は `chatStatus(capabilities, overrides)` の上書き。**モデルが呼ぶ「話す」道具は今無い**。
- ai-chat は AI-Router の crate (`ai-contract`・`ai-router-client`・`llm-wire`) を Release の tarball で読む (`ai-router-assets.manifest.json`・sha256 固定)。**契約を変えると AI-Router の Release が先**。

## 6. 読んでいないこと

- llama.cpp b10087 の `llama-server --help` (ルーターモードの有無)・`/models/unload` の実際の答えと、`--api-key` の掛かり方・単体モードで同じ道を叩いたときの状態コード。
- HyperFlow: キューが満杯のときの状態コード・`GET /api/status` の JSON の形・`/out/<id>.webm` の中身 (コーデック)・キャンセルの答え。TripoSR: `vram_reserved_mb` が**そのプロセス自身**の値か (名前からの推測)・接続を切ったあとの推論の動き・`/unload` の所要。ラッパー: `/speakers` の VOICEVOX 側が**常に**エンジンを起動するか (文書にそう書いてある。動かして確かめていない)。
- VOICEVOX・COEIROINK の各キャラクターの規約。TripoSR の LICENSE の全文。
- `Upscaler::copy`/`check` と `ai_router_image` の子が、`[upscale]` の設定が無い機械でも使えるか (`offered()` と結び付いていないか)。
- ai-chat のターン全体の長さの上限・`chat-ui-standalone-2026-11-14.md` の進み具合 (chat-ui の別の子が触っている)。
- RAG-System 側の記録 (読まなくてよいとされた)。

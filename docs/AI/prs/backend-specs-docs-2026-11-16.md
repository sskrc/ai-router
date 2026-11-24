# バックエンドの API 仕様の文書 (docs/backends/)

方針は [admin-redesign-benchmark-multimodel-2026-11-16.md](../plan/done/admin-redesign-benchmark-multimodel-2026-11-16.md) の J8 (各バックエンド種類が背後の API に求める仕様を、管理画面から読めるようにする) の、**表示の元になる Markdown を作る段**。2026-11-16。コードは変えていない。画面と `GET /admin/docs` は別の担当 (R3 の API・U4 の画面)。進捗表の ✅ は付けない (`/admin/docs` と画面が残っているので、親が付ける)。

## 書いたもの

[docs/backends/](../../backends/README.md) に 18 ファイル。

- `README.md`: 共通の部分を 1 度だけ。全種類の一覧表 (種類・用途の分類・標準 API か共通の約束か独自 API か・詳細へのリンク)・「AI エージェントへ: 新しいバックエンドを作るとき」の手順 (種類を選ぶ → 該当ファイルを読む → curl で確かめる → 管理画面で足す)・つなぎ方・認証 (ヘッダの表)・AI サービスの共通の約束 (`/api/ai/{status,load,unload,about}`・ジョブの流れ・エラーの形・上限と形の確かめ)・独自 API の種類の共通・タイムアウトの表・管理画面で行を足す手順。
- 種類ごとに 1 ファイル (17): `openai`・`anthropic`・`ollama`・`embedding`・`whisper`・`yomitoku`・`face`・`clip`・`kokoro`・`separator`・`image-gen`・`music-gen`・`yue2-turbo`・`tts-wrapper`・`triposr`・`hyperflow` (`deploy/ai-services.json` の `services` の 16)、と `search` (表の行でなく設定ファイルの `[search]` の SearXNG。`ServiceKind` の `Search`)。ファイル名がそのまま `service` なので、`GET /admin/docs` の `pages[].service` に使える (`group: "backend-spec"`)。
- 各ファイルの構成は同じ: 冒頭の要約 → **実装依頼のプロンプト** (1 つの ` ```text ` フェンスの中だけ。そのファイルだけで完結。コピーボタンの単位) → 概要 → エンドポイント → 認証 → 状態と下ろす → 要求と応答 → ジョブの流れ → エラー → 上限とタイムアウト → 最小の模擬サーバーと curl での確かめ (Python の標準ライブラリだけの骨と、期待する応答つきの curl) → 管理画面で足す (行の欄) → 出どころ (実装のファイル)。
- 用途の分類 (J7 の「目的の分類」に合わせた): 文章 (`openai`・`anthropic`・`ollama`・`embedding`)・画像 (`yomitoku`・`face`・`clip`・`image-gen`)・音 (`whisper`・`kokoro`・`tts-wrapper`・`separator`・`music-gen`・`yue2-turbo`)・動画と 3D (`hyperflow`・`triposr`)・検索 (`search`)。

模擬サーバーの骨は、全部、書いたあとに実際に起動して curl で確かめた (期待する応答の欄は、その出力)。本物の AI-Router を向けた通しの確認はしていない (この段の対象外)。

## 見つけた食い違い

どれも、実装に合わせて書いた (`docs/ai-service-protocols.md`・`docs/ai-router.md` は直していない。直すかどうかは別の判断)。

### 全体

- **種類の数**: 依頼の「16 種」は `deploy/ai-services.json` の `services` の数 (16) と合う。`search` は表の行でない `ServiceKind` なので、17 ファイルにした。
- **LLM の行が背後に求めるものを書いた文書が無かった**: `ai-service-protocols.md` は `/api/ai/*` の系統と独自 API の 4 つだけで、`openai`・`anthropic`・`ollama` が背後に求める欄 (Anthropic だけ `x-api-key` と `anthropic-version`、ほかは `Authorization: Bearer`) は、実装 (`llm-wire`) にしか無かった。`ai-service-protocols.md` の「つなぎ方と認証」の `Authorization: Bearer` は、この系統の話。
- **`about` は全種類にはない**: `ai-service-protocols.md` は status/load/unload/about を共通と書くが、`about` は `kokoro`・`separator`・`embedding` の実装にだけある (`whisper`・`yomitoku`・`face`・`clip` の実装 (`apps/ai-worker/main.py`・`whisper_service`) には無く、AI-Router も呼ばない。呼ぶのは読み上げの行だけ)。
- **共通の誤りの形は実装が守っていない**: `ai-service-protocols.md` の `{"error": {"code", "message"}}` に対し、`whisper` は文字列、ai-worker (`yomitoku`・`face`・`clip`) は FastAPI の `{"detail": ...}` で返す。AI-Router は HTTP の状態だけで扱うので動きは変わらない。
- **`load` と `status?ensure_loaded=true`**: client (`AiService::load`・`status`) にはメソッドがあるが、今の AI-Router の経路は呼ばない。docs の約束の表は `load` を共通と書くだけで、`ensure_loaded` の欄は書いていない。
- **`unload` の 409**: `whisper`・`yomitoku` の実装は、処理の最中でも `409` で断らず、終わるのを待ってから下ろす (docs の「断ってよい」は許可なので矛盾ではない)。

### LLM (`openai`・`anthropic`・`ollama`)

- **`developer` の役割**: `llm-wire` は `developer` をそのまま送るが、AI-Router の呼び手向けの API (`openai_wire::parse`) は `developer` を `system` にし、内容の部品の並びも文字列にしてから渡す。行に届くのは `system`・`user`・`assistant`・`tool` で、部品の並びが届くのは画像のある `user` のメッセージだけ。
- **`/health` と `/props` の鍵**: `llama_server_props` は行の鍵を付けるが、`llama_server_health` は付けない (`/health` は llama-server が鍵なしで答える道なので、今は動く)。
- **Ollama の死活**: `ai-router.md` の「死活」は `/api/version` だけを書くが、実装は続けて `/api/ps` も読む (載っているモデルを巡回の結果に載せる)。
- **Anthropic の `anthropic-version`**: キーが空でも付ける (キーだけ省く)。
- **llm-wire の作業中の変更**: 作業ツリー (未コミット。R1 の作業) に、思考の送り方の追加 (`ThinkingWire::ChatTemplateEffort`・`ReasoningBudget`・`BudgetTokens`、`thinking_budget_tokens`)・`GET /props?model=<id>&autoload=false`・根の `/props` の `role: "router"`・`GET /models` の一覧の読み (`listed_models`) がある。`docs/backends/openai.md` は**コミット済みの実装**に合わせて書き、R1 の予定を 1 段落 (`openai.md` の「思考」の節の末尾) に書いてある。R1 が入ったら、`openai.md`・`anthropic.md`・`ollama.md` の「思考」の節と、`openai.md` の `/props` の表を直す。

### 画像・OCR・顔・CLIP・埋め込み

- **`POST /v1/clip/image` の応答の欄**: `ai-router.md` は `{embedding, ...}` と書くが、worker は `{image_embedding_model, image_embedding, perceptual_hash}` を返し、AI-Router は変えずに通す (`clip_worker.embed_images_bytes`)。
- **`POST /v1/clip/text` の上限**: `ai-router.md` は 256 件・各 1,000 字まで受けると書くが、worker の `encode-text` は 64 件・各 512 字まで (`MAX_ENCODE_TEXTS`)。超えると 400 で、AI-Router は分けて送らないので、呼び手には `502 upstream_error` になる (`vision_api.rs` の `TEXTS_MAX`)。
- **clip の `include_perceptual_hash` の既定**: worker は欄が無ければ `true`、`POST /v1/clip/image` は書かなければ `false`。AI-Router の client は必ず明示して送る。
- **embedding の鍵**: 実装は公開 API の行 (公開アドレスで鍵あり) にだけ鍵を送る。この機械のサービスの行には、行に鍵があっても送らない (`embedding_server.rs` の `api_key.filter(hosted)`)。`ai-router.md` の `endpoints import` の節の書き方 (この機械の行は鍵を持たない) と一致するが、README の最初の案は「全部 Bearer」だった。
- **embedding の公開 API の行**: 呼び出しに `model` を含めない (`{"input", "encoding_format": "float"}`)。`ai-router.md` は「素の OpenAI の呼び出し」と書くが、本物の OpenAI は `model` を必須にするので、通らない可能性がある (未確認)。死活は `GET <URL>/v1/models` (URL が `/v1` で終わるなら `<URL>/models`) で、`ai-router.md` の「`GET /models`」より具体的。
- **whisper の本文**: `POST /api/ai/transcribe` は本文が chunked (Content-Length なし) で届く。docs のどこにも無い。

### ジョブの系統 (`image-gen`・`music-gen`・`separator`・`yue2-turbo`)

- **image-gen の寸法と枚数**: `ai-service-protocols.md` は「行の上限の内に、バックエンドが切って送る」と書くが、実装 (`image_api.rs`) は行の上限を超える `n`・`size` を `400 n_over_limit`・`400 size_over_limit` で断り、切らない。`size` が無ければ、`min(1024, 行の最長辺)` の正方形で送る。
- **出力の確かめ**: `ai-service-protocols.md` は「画像はデコードして寸法を確かめる・音声は ffmpeg で読めることを確かめてから保存する」と書くが、`heavy.rs` の `fetch_output_into`・`OutputShape::accepts` が見るのは `Content-Type`・先頭のバイト列・`Content-Length` と `bytes` の一致だけ (呼び出し側の `image_api.rs`・`engine_jobs.rs`・`job_runner.rs` にもデコードの確かめは見つからなかった。ファイルの置き場の `adopt_output` が何かするかは確かめていない)。
- **ジョブの `content_type`**: バイナリの出力では、ジョブの `outputs[].content_type` が、応答の `Content-Type` (パラメータを除いたもの) と、大文字小文字を含めて一致しないと断る (`audio/wav; x=y` と書いたジョブは断られる)。docs に無い。楽譜は比べない。
- **出力の名前**: `music-gen` は出力を `music` と `score` の名前で見分ける。画像は `image-` で始まり、数が要求の `count` と一致しないと断る。docs に無い。
- **分離**: 20 分 (WAV で約 212 MB) の上限はバックエンドの設定でなく、コードの定数 (`SEPARATION_MAX_SECONDS`)。超える入力は切られ、`truncated` の警告がつく。`separate` の POST は、アップロードを含めて 120 秒の時間切れ。stem が 0 個か 17 個以上のモデル・id が `[A-Za-z0-9_.-]` で 128 字までを外れるモデルは、一覧から落とす。
- **`music-gen` の長さの上限**: `max_duration` の既定は 120 秒、範囲 5〜600 秒。`/api/ai/music` の `max_seconds` は 5〜3,600 と書いてあるが、実際の上限は `min(max_seconds, 行の上限)` で、`length: "duration"` のエンジンにだけ効く。
- **status の読み**: 2xx なら本文が読めなくても `up`。2xx 以外と 2 秒の時間切れは `down`。`loaded` が無ければ「分からない」として、GPU の表からモデルを落とさない。
- **`yue2-turbo`**: 死活は `GET /internal/load` の `ready` で (`/health/ready` は client が呼ばない。模擬には有る)。`Retry-After` は整数の秒だけを読み、60 秒まで・無ければ 5 秒・全体の再送の窓は 30 分。送る欄は `n`・`style`・`lyrics`・`cot`・`seed`、楽譜があれば `abc`。音と楽譜の URL は AI-Router が自分で組み、`audio_url` は読まない。`n: 2` では `kind: "group"` と `candidates` が必須で、候補の id は形を確かめる。知らない `status` の文字列は、応答全体が読めない扱い。

### 別の機械のエンジン (`tts-wrapper`・`triposr`・`hyperflow`)

- **tts-wrapper の `coeiroink.<数>`**: `ai-service-protocols.md` の「この形でも `coeiroink.<数>` でもない声が一覧に無いとき `400 unknown_voice`」は、`coeiroink.<数>` も形だけで通ると読める。実装 (`audio_api.rs`・`is_voicevox_voice`) で形だけで通るのは `voicevox.<数>` だけで、`coeiroink.<数>` は一覧に無ければ `unknown_voice`。
- **tts-wrapper のエラー本体**: client が読むのは FastAPI の `{"detail": ...}` だけ (`failure`)。「声が無い」は `404` で `detail` に `style` を含むときだけ (`says_no_style`)。`413`・`422`・`5xx` は区別しない。`tts-wrapper-contract-gap-2026-11-15.md` の指摘と同じ。
- **tts-wrapper の `GET /health`**: docs は「認証不要」だが、client は鍵があれば `/health` にも `X-API-Key` を付ける (`RowServer`)。
- **tts-wrapper の WAV**: `ai-service-protocols.md` の読み上げの節は「16 bit・モノラル」だが、tts-wrapper は 1〜2ch・8〜192 kHz を受ける (`check_wav`)。1 回の読み上げの全部の片は同じ形式でないと繋げず失敗。
- **tts-wrapper の声の上限**: 実装は話者 1,000 人・1 人 64 スタイル・声 2,000 個 (`SPEAKERS_MAX`・`STYLES_MAX`・`VOICES_MAX`)。docs は 2,000 件だけ。
- **triposr の `/status`・`/unload`**: 本体は JSON で `model_on_gpu` (真偽値) が必須。`/unload` の応答の `model_on_gpu` が `true` なら失敗。`/status` に `busy` は無く、`busy` は不明扱い。507 以外の非 2xx は全部 `engine_failed` で区別しない。docs に無い。
- **hyperflow の `/api/status`**: 本体は JSON のオブジェクトで、`busy` は `running`・`queue` から作る。`loaded` は `busy` と同じ値。ジョブの `state` は `queued`・`running`・`done`・`error`・`cancelled` の 5 語に閉じていて、ほかの語は失敗。`GET /api/jobs` は配列でも `{"jobs": [...]}` でもよいが、`id` の無い要素が 1 つでもあると一覧全体が失敗。開始には `seed` と `mode` を必ず送る。聞くのは連続 5 回の失敗まで許し、6 回目で取り消す (`404` も数える)。子 (`ai_router_image`) が無い機械では、先頭の画像は PNG・JPEG がそのまま通る。

## 曖昧で決められなかった点 (本文に「未確認」と書いた)

- `triposr` の `vram_reserved_mb` (名前からの推測。実機の確認なし)・`hyperflow` の応答の欄名 (`state`・`progress`・`url`。エンジンの README に無く、実機で見ていない)・出力の解像度とエンジンの画像の扱い。
- `tts-wrapper` の `GET /speakers` を `engine` なしで呼んだときの返し方 (AI-Router が呼ばない)。
- `music-gen` で `done` のジョブに `music` も `score` も無いとき、失敗にするか空で終わるか (`songs_of` は失敗にしないが、試していない)。`score` を渡して `plan: null` のときエンジンがどの `plan` を使うか。
- `yue2-turbo` の本物の `429`・`409` の本体 (client が読む範囲だけ書いた)。カバー (multipart) の curl は、本物のサーバーでは確かめていない。
- `search` の `searxng_url` に `user:pass@` を書いたときの送り方 (コードのコメントが想定するだけ)。
- 公開 API の `embedding` の行が、本物の OpenAI (`model` が必須) で通るか。
- clip の `perceptual_hash` を別のハッシュ方式のエンジンが返したときの、呼び手の重複検出 (呼び手のコードはこのリポジトリに無い)。

## 検証

- `python3 scripts/check-doc-links.py`: 147 files, 0 broken links。この段で、`admin-redesign-benchmark-multimodel-2026-11-16.md` の調査 3 本へのリンクが 1 段浅く (`../research/open/`。`../../research/open/` が正) 切れていたので直した。
- `python3 scripts/check-code-doc-refs.py`: 5 件の失敗 (`admin-models-discover-unload-2026-11-16.md` が無い)。作業ツリーの R1 のコードのコメントが指す文書で、R1 が書く。この段のコメントや文書ではない。
- 文書内の Python 17 本 (種類ごとの模擬サーバーの骨) は構文を確かめ、起動して curl で確かめた。

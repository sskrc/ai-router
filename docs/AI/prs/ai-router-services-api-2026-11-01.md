# AI-Router の AI サービスの API と仮置き (段 R5、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/open/ai-router-2026-11-01.md) の R5。設計は §6 (API)・§8 (ファイルの仮置き)。調査は [ai-router-current-state-2026-11-01.md](../research/open/ai-router-current-state-2026-11-01.md) の §4。前の段は [ai-router-embeddings-2026-11-01.md](ai-router-embeddings-2026-11-01.md) (R4)。利用者向けの文書は [docs/ai-router.md](../../ai-router.md)。

## 何が起きていたか

R4 までの AI-Router は、チャット・埋め込み・窓だけを出していた。文字起こし・読み上げ・画像の生成・OCR・顔・CLIP・ジョブは、RAG-System のバックエンドの中にあり、トークンも順番待ちも通らない。AI サービスの前に立つ道が無いので、ほかのアプリは使えなかった。先に預けるファイルの置き場も無く、`files_bytes`・`files_ttl_seconds` は `capabilities` に出すだけで何も制御していなかった。

## 変えたもの

### 仮置きのファイル (§8)

| 何 | どこ |
| --- | --- |
| 表 `files`・`memos`・`jobs` をスキーマに足した (スキーマの 1 本。形の違う `router.db` は開くときに止まるので、消して作り直す) | `router/src/schema.sql` |
| ファイルの店。受け取り (`Spool`: 一時ファイルに書きながら SHA-256 と先頭を取り、1 ファイルの上限と容量を受けている途中で見る)・取り込み (`commit_upload`: 中身を見て種類を決める・同じトークンの同じ中身は同じファイル・トークンの容量・全体の上限で古い順に消す)・実体は SHA-256 の名前で 1 つ (行が無くなれば消す)・期限の掃除・起動のとき残りの一時ファイルと行の無い実体を消す・中身から作ったものの覚え書き (`memo_get`/`memo_put`、持ち主ごと・期限つき・全体の上限で古い順に消す)。持ち主を決めるのは `owner_of` の 1 か所 (短いトークンの `end_user` は R6 でここに足す) | `router/src/files.rs` |
| 種類は先頭のバイトで決める。名前と `Content-Type` は信じない。音声・動画・画像の 16 通りだけ受ける (HEIC・AVIF・PDF・スクリプトは 415) | `router/src/sniff.rs` |
| `POST /v1/files`・`GET /v1/files`・`GET`/`DELETE /v1/files/{id}`・`GET /v1/files/{id}/content`。ほかのトークンのファイルは、無い id と同じ 404 | `router/src/file_api.rs` |
| 設定 `[files]` (`total_mb`・`max_file_mb`・`memo_mb`)。掃除は 1 分ごと | `router/src/config.rs`・`router/src/server.rs` |

決めたこと:

- 容量は、受け終わって中身が分かってから数える。中身が持っている分と同じなら、容量を増やさず同じファイルを返す (容量が満杯でも、もう一度預けられる)。受けている途中で見るのは、方針の容量の全体 (`files_bytes`) と 1 ファイルの上限だけ。
- 同じ中身の実体は、別のトークンの間でも 1 つを共有する。行 (と容量) はそれぞれが持つ。覚え書きは共有しない (持ち主ごと)。
- 全体の上限を超えるときは、持ち主を問わず古いものから消す。1 つのトークンが全体を埋めるのは、トークンごとの容量が止める (全部のトークンの容量の合計が全体の上限を超える設定では、古い順に消えることがある)。

### AI サービスの API (§6)

| 何 | どこ |
| --- | --- |
| 呼び出しの始まりと終わりを 1 か所に (`Call`): 方針の系統・クラス (欄 `priority`、なければ `X-AI-Priority`)・窓・トークンごとの同時実行数・行の選び方 (行の id、行の `model`、なければ死活の順)・行の枠 (クラスの順・トークンが順に回る)・モデルの使用 (窓の下では窓が持つ)。AI サービスは 1 つずつしか受けないので、2 件目は 409 で断られず、行の枠で待つ | `router/src/calls.rs` |
| 受け取る入力 (`Input`): multipart の部分か預けたファイル (`file_id`)。種類は中身で見る | `router/src/inputs.rs` |
| `POST /v1/audio/transcriptions` (`json`・`text`・`verbose_json`・`srt`・`vtt`)。録音は一時ファイルに書いて whisper のサービスへ送る。同じ録音・同じ行は覚え書きで答える | `router/src/audio_api.rs` |
| `POST /v1/audio/speech`。文の終わりで切って読み、WAV 1 つに繋ぐ (切る・繋ぐは RAG-System の `services/speech/{split,wav}.rs` の写し。RAG-System の分は C5 で消える) | `router/src/audio_api.rs`・`router/src/speech_text.rs` |
| `POST /v1/images/generations` (`b64_json`・`url`)。エンジンのジョブを待ち、呼び手が切れるとジョブを止める。行の `max_images`・`max_image_side` を上限にする | `router/src/image_api.rs`・`router/src/engine_jobs.rs` |
| `POST /v1/ocr`・`/v1/faces`・`/v1/clip/image`・`/v1/clip/text`。`rag-core` の `AiService` で AI ワーカーを呼ぶ。OCR は覚え書きで答える | `router/src/vision_api.rs` |

決めたこと:

- 長い音声の区切りは、AI-Router では行わない。whisper のサービスが、どんな容れ物からでも音声を取り出し、長さに比例した時間の上限で、自分で区切って処理する (`core/src/whisper_service/runtime.rs`)。呼び手は、重い切り出しを自分の機械でする (§4)。`verbose_json` の `segments` はそのサービスの区間 (`chunks`) を秒のまま出す。
- OpenAI の欄でサービスが取れないもの (`language`・`prompt`・`temperature`・単語の時刻・`quality`・`style` など) は、読んで使わず、`X-AI-Ignored` で知らせる (B2b の `temperature` と同じ決め方)。
- 読み上げは `wav` だけ。OpenAI の `mp3`・`opus` は作らない (エンジンの出力が WAV で、変換のために ffmpeg を挟むほどの値打ちが無い)。`response_format: "mp3"` は `unsupported_response_format` で断る。
- OpenAI の SDK で `model: "whisper-1"` を使うには、行の id を `whisper-1` にする。名前が表に無いときに黙って別の行へ回さない (埋め込みと同じ)。
- 画像は縮めて送るのは呼び手の仕事。OCR・顔の座標はワーカーが「送られた画像」の 0〜1 の比率で返す (記憶 `ai-analysis-image-is-not-the-original`)。AI-Router は座標を割り直さない。

### ジョブ (§6・§8)

| 何 | どこ |
| --- | --- |
| ジョブの記録 (`jobs` 表): 作る・様子を言う (`running`・進み具合・段)・終える (出力のファイルと `warnings`)・失敗する (コード)・持ち主だけが読む・期限・起動のとき走っていたものは `restarted` で失敗にする・走っているものの取り消しの印 (`Jobs`)。id は `job_` と 96 ビットの乱数 | `router/src/jobs.rs` |
| `POST /v1/jobs`・`GET /v1/jobs`・`GET`/`DELETE /v1/jobs/{id}`。頼むときに、入力 (預けたファイルの持ち主と種類)・欄の範囲・エンジンの能力 (分離のモデルの一覧・音楽の `GET /api/ai/music`) を確かめ、合わなければ待たずに 400 | `router/src/job_api.rs` |
| 走らせる側。順番 (行の枠・モデルの使用) を待ち、入力を ffmpeg でエンジンの形にし、エンジンのジョブを最後まで追い、出力を形と大きさを見て取り、仮置きに置く。取り消しは、エンジンのジョブを消し、作ったものを残さない | `router/src/job_runner.rs`・`router/src/engine_jobs.rs` |

- **分離**: 先頭の 20 分を、`rag-core` の `extract_audio_section_wav` (ffmpeg、変換用の子・デマクサの許可表つき) で 16 bit・ステレオ・44.1 kHz の WAV にして渡す。モデルは、行の管理者が許し (`AiEndpoint::permitted_models`)、エンジンが一覧に出すもの。stem ごとに 1 ファイル。
- **音楽**: `MusicEngine` (`music-gen` と YuE2-Turbo の両方)。能力 (`length`・`plans`・`score`・`instrumental`) に合わない欄は、頼むときに 400 にする。曲ごとに音と楽譜 (`text/vnd.abc`) を別のファイルにする。
- **カバー**: YuE2-Turbo の行だけ。先頭の 10 分を 24 kHz・モノラルの FLAC にして渡す。
- **分離の 2 件目は待つ**: ジョブは `Call::engage` で行の枠 (1 つ) を待つ。1 件目が終わるまで 2 件目はエンジンに届かない (エンジンの 409 は、AI-Router からは見えない)。待っているジョブは `queued` で、消せる。
- **出力が容量に収まらないとき**は、ジョブが `files_full` で失敗し、出力は 1 つも残らない。

## どう確かめたか

- `cargo test -p ai-router`: 177 件が通る (R4 の 115 件から 62 件増: 設定 1)。
  - 仮置き (`files` 12・`file_api` 5・`sniff` 5): 預ける・読む・消す・ほかのトークンは読めない一覧・消せない・同じ中身は同じファイル・音声でも画像でもない中身 (スクリプト・PE・HEIC) は 415 で何も残らない・容量が無い・容量を超える・1 ファイルの上限を超える途中で止まる・期限で消える・全体の上限で古い順に消える・ジョブの出力は別の種類で置ける・覚え書きの持ち主・期限・全体の上限・再起動で一時ファイルと行の無い実体を消す。
  - 文の切り方と WAV の繋ぎ (`speech_text` 7、RAG-System の写し): 切る・繋ぐ・形の違う WAV は断る。
  - 文字起こしと読み上げ (`audio_api` 8): 5 つの形・同じ録音を同じトークンが頼むと 1 回・別のトークンは別・`file_id`・ほかのトークンのファイルは 404・画像は 415・`X-AI-Ignored`・方針で断る・行が無い・窓の外の `batch`・落ちた行・サービスの失敗は 502・同時実行の数を超えると 429 と `Retry-After`・読み上げは 2,500 字が 3 つ以上に切れて 1 つの WAV に戻る・声の言語と速さがエンジンに届く・断る 8 通り。
  - 画像の生成 (`image_api` 4): `b64_json` が偽のエンジンの PNG のまま・`n`・`size`・`seed`・`steps`・`negative_prompt` がエンジンに届く・エンジンが job を消す・`url` はトークンだけが読める・行の上限を超えると断る 11 通り・失敗した・形が違う・言った大きさより長いエンジンは 502 で何も残らない。
  - OCR・顔・CLIP (`vision_api` 4): 同じ画像は 1 回・別の `device` は別・ほかのトークンの画像は 404・PDF や音声は 415・バッチが部分と `file_id` の順に並ぶ・33 枚は断る・テキストの断り 6 通り・ワーカーの失敗は 502。
  - ジョブ (`jobs` 4・`job_api` 12): 記録 (持ち主・期限・起動のとき失敗にする・取り消しの印)・分離が stem のファイルになり、エンジンへ届いた WAV が 16 bit・ステレオ・44.1 kHz (本物の ffmpeg)・エンジンのジョブが消えている・一時ファイルが残らない・ほかのトークンは見ることも消すことも出力を読むことも、そのファイルを入力にすることもできない・2 件目の分離は 1 件目のあいだ `queued` で、エンジンには 1 件しか届かず、あとで通る・走っているジョブの取り消しでエンジンのジョブが消えて枠が空く・順番を待っているジョブも消せてエンジンに届かない・断る 12 通りと許したモデルで 4 stem・方針 (系統・`files_bytes` が 0・`batch`)・出力が容量に収まらず `files_full` で出力が残らない・エンジンの失敗と嘘 (PNG でない・長すぎる) は `engine_failed` で言葉が出ない・曲と楽譜が別のファイル・`truncated` が `warnings` に出る・エンジンの能力に合わない音楽の欄 14 通りを待たずに断る・カバーが FLAC でエンジンに届く・YuE2-Turbo でない行と歌詞の無いカバーを断る・Turbo の失敗。
  - 4.3 秒 (実時間の 1 秒おきの問い合わせが 2 件目の待ちの試験に要る) を 3 回流して、毎回通る。
- `cargo clippy -p ai-router --all-targets -- -D warnings`: 0 件。

## 残したこと

- **高解像度化 (`POST /v1/jobs` の `kind: upscale`)**。`501 kind_not_served` で断っている。理由:
  - エンジンが、エンドポイントの表の外にある。realesrgan-ncnn-vulkan は、この機械の実行ファイルで、RAG-System では `fs` の `services/user_jobs/upscale.rs` が走らせる (JobRun・変換用の子の作業場所・GPU の確保・タイルを小さくして CPU に落とす試行・アルファの付け直し)。`ServiceKind::Upscale` に対応する表の行が無く、AI-Router の順番待ち (`use_model`) に載せる鍵が決まらない。表の行にするには `deploy/ai-services.json`・`rag-core` の `ai_services` (系統)・RAG-System の設定の検査に手が入る。`rag-core` の変更は、この段で止めて決める。
  - 他人の画像を、デコードして 8 ビットの RGB にし、アルファを分ける。RAG-System は、その読みを `rag_parse` (変換用の子) に出している (`common/parse_helper.rs`)。AI-Router では R7 が、`rag_convert_run` と一緒に入れる。それより前に `image` クレートを AI-Router の本体に入れて他人の画像を読むのは、10-26 の整理 (記憶 `parser-helper-and-converter-uids`) に逆らう。
  - 決めること: (1) 表の行にするか (系統 `upscale`)、AI-Router の中の組み込みの仕事にするか、(2) 読みを変換用の子に出す形 (R7 の `rag_convert_run` への相乗り)。方針 §10 の「`image_upscale` は AI-Router へ移す」はこの 2 つを決めてから。
- 呼び手が `window` の下で頼むジョブ (`batch`) は、窓の使用の数に、ジョブの全期間が数えられる (`WindowPermit` をジョブが持つ)。長いジョブを窓の下で頼むと、窓の同時件数を 1 つ長く使う。分離・音楽は `user_job` のものなので、使い方としては想定していない。
- 同じ機械の RAG-System の変換 (NVENC) と、分離の ffmpeg は、メディアの順番待ち (`arbiter::media`) を、別のプロセスのものとして数える。両方を 1 台に入れる R7 で、枠の数を決める。

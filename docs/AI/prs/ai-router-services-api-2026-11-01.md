# AI-Router の AI サービスの API と仮置き (段 R5、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/open/ai-router-2026-11-01.md) の R5。設計は §6 (API)・§8 (ファイルの仮置き)。調査は [ai-router-current-state-2026-11-01.md](../research/open/ai-router-current-state-2026-11-01.md) の §4。前の段は [ai-router-embeddings-2026-11-01.md](ai-router-embeddings-2026-11-01.md) (R4)。利用者向けの文書は [docs/ai-router.md](../../ai-router.md)。

## 何が起きていたか

R4 までの AI-Router は、チャット・埋め込み・窓だけを出していた。文字起こし・読み上げ・画像の生成・OCR・顔・CLIP・ジョブは、RAG-System のバックエンドの中にあり、トークンも順番待ちも通らない。AI サービスの前に立つ道が無いので、ほかのアプリは使えなかった。先に預けるファイルの置き場も無く、`files_bytes`・`files_ttl_seconds` は `capabilities` に出すだけで何も制御していなかった。

## 変えたもの (この記録は、ジョブより前の分)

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
- 全体の上限を超えるときは、持ち主を問わず古いものから消す。1 つのトークンが全体を埋めるのは、トークンごとの容量が止める (全部のトークンの容量の合計が全体の上限を超える設定では、古い順に消えることがある。管理者の設定の組み合わせで、ドキュメントに書いた)。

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

## どう確かめたか

- `cargo test -p ai-router`: 161 件が通る (R4 の 115 件から 46 件増: 設定 1)。
  - 仮置き (`files` 12・`file_api` 5・`sniff` 5): 預ける・読む・消す・ほかのトークンは読めない一覧・消せない・同じ中身は同じファイル・音声でも画像でもない中身 (スクリプト・PE・HEIC) は 415 で何も残らない・容量が無い・容量を超える・1 ファイルの上限を超える途中で止まる・期限で消える・全体の上限で古い順に消える・ジョブの出力は別の種類で置ける・覚え書きの持ち主・期限・全体の上限・再起動で一時ファイルと行の無い実体を消す。
  - 文の切り方と WAV の繋ぎ (`speech_text` 7、RAG-System の写し): 切る・繋ぐ・形の違う WAV は断る。
  - 文字起こしと読み上げ (`audio_api` 8): 5 つの形・同じ録音を同じトークンが頼むと 1 回・別のトークンは別・`file_id`・ほかのトークンのファイルは 404・画像は 415・`X-AI-Ignored`・方針で断る・行が無い・窓の外の `batch`・落ちた行・サービスの失敗は 502・同時実行の数を超えると 429 と `Retry-After`・読み上げは 2,500 字が 3 つ以上に切れて 1 つの WAV に戻る・声の言語と速さがエンジンに届く・断る 8 通り。
  - 画像の生成 (`image_api` 4): `b64_json` が偽のエンジンの PNG のまま・`n`・`size`・`seed`・`steps`・`negative_prompt` がエンジンに届く・エンジンが job を消す・`url` はトークンだけが読める・行の上限を超えると断る 11 通り・失敗した・形が違う・言った大きさより長いエンジンは 502 で何も残らない。
  - OCR・顔・CLIP (`vision_api` 4): 同じ画像は 1 回・別の `device` は別・ほかのトークンの画像は 404・PDF や音声は 415・バッチが部分と `file_id` の順に並ぶ・33 枚は断る・テキストの断り 6 通り・ワーカーの失敗は 502。
- `cargo clippy -p ai-router --all-targets -- -D warnings`: 0 件。

## 残したこと

- ジョブ (`POST /v1/jobs`: 分離・高解像度化・音楽・カバー)。表 `jobs` はスキーマに入れてある。

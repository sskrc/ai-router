# ファイルの形式の表を拡張子 1 つに 1 行にした (段 J7、2026-10-18)

方針: [architecture-review-2026-10-16.md](../plan/done/architecture-review-2026-10-16.md) の段 J7 (AR-46)。前の段: `architecture-review-ops-log-2026-10-17.md`。

「この拡張子は何か」を答える一覧が、バックエンドに 18 本あった。

- `media_types.rs`: 写真の画像・写真の動画・変換の音声・変換の動画・変換の画像・3D・exe・ImageMagick で描くサムネイル・EXIF の回転。
- `metadata_extractor.rs`: ffprobe で読む形式と exiftool で読む形式。
- `rag_index_worker/config.rs`: RAG のテキストと文書。
- `photo_index_worker.rs`: 写真の解析にサムネイルの raster を使う形式。
- `image_upscale.rs`: 高解像度化が読む形式。
- `ai_chat/util.rs`: チャットのテキスト・画像・文書。

同じ拡張子が、一覧ごとに別の型になっていた。

- `.ts` は、変換・サムネイル・メタデータには動画 (MPEG-TS)、RAG とチャットにはテキスト (TypeScript) だった。TypeScript のファイルのたびに ffmpeg と ffprobe が走り、MPEG-TS の録画は RAG にテキストとして読まれていた。
- RAG のテキストは 33 種、チャットのテキストは 50 種で、`.rb`・`.bat`・`.diff` などはチャットだけが読んだ。
- メタデータの一覧は、変換が読む写真でない形式のうち `.mpc`・`.xm`・`.pict` など 26 種を持っていなかった。
- 新しい形式は、足した一覧のワーカーにだけ効いた。

## 変えたこと

### 表 (`common::media_types::FORMATS`)

- 拡張子 1 つに 1 行 (251 行、拡張子の順で、引くのは二分探索)。行 (`ExtInfo`) は次を持つ。
  - `kind`: 中身が何か (`Image`・`Video`・`Audio`・`Text`・`Document`・`Model`・`Executable`)。
  - 写真のギャラリーのものか (`photo`)、変換が読むか (`convert_in`)、サムネイルを ImageMagick で描くか (`magick`)。
  - ブラウザと AI のワーカーがそのまま読めるか (`browser`)、EXIF の向きを書き換えられるか (`rotate`)、高解像度化が読むか (`upscale_in`)。
  - 中身もテキストの画像か (`textual`、SVG)。
- 行は `image("jpg").photo().convert().browser().rotate().upscale()` のように書く。
- サムネイルの描き方 (`Thumb`) は行から決まる: 画像は `magick` で ImageMagick か自前のデコーダ、動画はフレーム、音声はカバー画像、3D は仮の絵、exe はアイコン、テキストと文書は無し。
- 試験は 3 つ。
  - 行が拡張子の順に 1 つずつある。
  - 印が型に合う (写真は画像か動画、`magick`・`browser`・`rotate`・`upscale_in` は写真の画像だけ、など)。
  - 変換・RAG・チャット・サムネイル・写真が、同じ拡張子に同じ答えを返す (`.flv`・`.ts`・`.svg`・`.docx`)。

### 拡張子を 2 つの型が使う (`SHARED`・`classify`・`ext_info_at`)

- `.ts` の行は TypeScript (`Text`)。先頭のバイトが MPEG-TS のパケットの並びなら、変換が読める動画の行になる。
  - 判定: 188・192・204 バイトごとの同期バイト 0x47 が、読んだ先頭の全部で、2 回以上ある。
  - エクスプローラのプレビューと同じ判定 (`mpegTsSniff.ts`、PA-319)。
- 名前だけで答えるところは拡張子の行を使う (`ext_info`)。
- バイトを持つところは、そのファイルの行を使う (`ext_info_at`、2 つの型が使う拡張子のときだけ先頭の 612 バイトを読む)。
  - サムネイル: TypeScript の `.ts` は描かず、見回りが毎回読み直さないよう「無し」の印を書く。
  - 変換の開始 (API とチャット)。
  - メタデータの抽出。
  - チャットがテキストとして読むか。
  - RAG の分類 (ワーカーはバックエンドから先頭のバイトだけを読む)。
- バイトを読む前の問い (「サムネイルがありうるか」「音声・動画でありうるか」「抽出がありうるか」) は、ありうる行の全部 (`ext_rows`) に聞く。

### 一覧から行の問いへ

| 前の一覧 | 今の問い |
| --- | --- |
| 写真の画像・動画 (`media_kind_for_*`) | `photo` の行の `kind` |
| 変換の音声・動画・画像、変換の能力の表 | `convert_in` の行の `kind` |
| サムネイルの 3D・exe・動画・音声・ImageMagick | `ExtInfo::thumb` |
| メタデータの ffprobe・exiftool | 写真でない行の `kind` (音声・動画は ffprobe、画像は exiftool) |
| RAG のテキストと文書、チャットのテキストと文書 | `is_text_extension` (`Text` の行と SVG)・`is_document_extension` |
| 写真の解析に raster を使う形式 | `browser` でない行 |
| 高解像度化の入力 | `upscale_in` の行 (能力の応答も表から) |
| EXIF の回転 | `rotate` の行 |
| チャットの画像 (10 種) | 写しを作れる画像 (`image_copy::can_copy`: HEIF か、ImageMagick の coder があるもの) |
| チャットの変換先 | 変換の変換先 (`normalize_conversion_target_format`) |

- 表に合わせて変わったこと。
  - メタデータは、変換が読む音声・動画・画像を全部抽出する。
  - RAG はチャットのテキストの形式も読み、チャットは RAG の `.rst`・`.scss` も読む。
  - チャットは、ImageMagick で写しを作れる画像 (PSD・RAW など) もモデルに見せる。
- `Content-Type` の表 (`content_type_override`) は、配る型の問いで別のまま。メディアでない拡張子も多い。

## 確かめたこと

- 全体の試験 (Rust 1547 件)・clippy が通った。
  - 表の 3 つの試験。
  - RAG の分類は、名前の `.ts` を `Text`、パケットの並ぶ `.ts` を `Video` にする。
  - ImageMagick の coder とポリシーの試験は、表の `magick` の行を回す。
- 表の行は、消す前の一覧から機械的に作った。行から導いた集合が、消した一覧 (写真・変換・3D・exe・ImageMagick・回転・raster・高解像度化・文書) と一致することを確かめた。違うのは、変換の動画から抜けた `.ts` だけ。テキストは RAG とチャットの和 (SVG を除く)。
- dev に入れて確かめた。
  - ffmpeg で作った MPEG-TS の `j7-clip.ts` と、TypeScript の `j7-code.ts` を置いた。
  - `j7-clip.ts`:
    - サムネイルが作られた (200 image/webp)。
    - メタデータは ffprobe の `MPEG-TS (MPEG-2 Transport Stream)` になった。
    - RAG は動画として、フレームのキャプションと文字起こしの単位を作った (`media_transcript`・`video_frame_caption`)。
    - mp4 への変換を受け付けた。
  - `j7-code.ts`:
    - サムネイルは無く (404)、「無し」の印が書かれた。
    - メタデータは `none` になった。
    - RAG はテキストの単位を作った (`text_chunk`)。
    - 変換は 415 で断った。
- フロントの拡張子の一覧 (アイコン・変換のメニュー・チャットの添付・メタデータの表示) は、フロントの段 (AR-82) で扱う。変換の能力の応答から `.ts` が消えたので、エクスプローラは TypeScript の `.ts` に変換を出さなくなった。

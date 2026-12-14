# 録音の採譜を MIDI・JSON にも書けるようにした (2026-12-14)

利用者の指示 (12-14): 「MIDI と JSON の採譜も取り込んで」。sskrc/ai-router#27 の相談 3 で「約束に入れない」とした答え (`music-gen-quality-2026-12-14.md`) を覆した。調査は [music-gen-transcribe-formats-2026-12-14.md](../research/done/music-gen-transcribe-formats-2026-12-14.md)、方針は [music-gen-transcribe-formats-2026-12-14.md](../plan/done/music-gen-transcribe-formats-2026-12-14.md)。

## 変えたもの

- **約束**: YuE2-V100 の採譜の道 (`GET /api/ai/transcribe`・`POST /api/ai/transcribe`) を、`music-gen` の省いてよい部分にした (`docs/ai-service-protocols.md` の「採譜の道」)。読むのは `formats` だけ (知らない値は読み飛ばす)。`mode`・`format` はいつも送る。出力は `content_type` で見分ける (`text/vnd.abc`・`application/json`・`audio/midi`)。イベントと MIDI は 8 MiB まで。前に書いた「約束の外の道は呼ばない」の文は、採譜の道を除くように直した。
- **`contract`**: `ScoreFormat` (`abc`・`json`・`midi`・`all`、`read_said` で緩く読む)。`MusicCapabilities::score_formats` (`deserialize_with` で緩く読む。新しい形が増えても古いクライアントが答え全体を捨てない)・`writes_score_as`。`OutputShape::Events` (`application/json`、先頭が `{`)・`OutputShape::Midi` (`audio/midi`、`MThd`)・`OutputShape::of_score`。`SCORE_EVENTS_MAX_BYTES` (8 MiB)。ts-rs に `no-serde-warnings` (`deserialize_with` は TS の形を変えない)。
- **`core`**: `music_capabilities` が続けて `GET /api/ai/transcribe` を聞き、`score_formats` を埋める (道が無い・答えが読めないなら空。`GET /api/ai/music` の答えの `score_formats` は使わない)。`transcribe_recording` (`POST /api/ai/transcribe`)。`MusicAskWire::score_format`。`start_cover` は `score_format` があれば採譜の道へ (`only_score` でなければ失敗、`mode` は `plan` か `full`)。`await_done` は出力を形で見分け、`MusicSong` に `events`・`midi`。`fetch_events` (読めるオブジェクトで `notes` が配列) と `fetch_midi`。偽りの出力は消して失敗にする。模擬のエンジンに 2 つの道 (`yue2_transcribe`・`SAMPLE_EVENTS`・`midi_bytes`)。
- **`router`**: `cover` の `params.score_format`。知らない値・`only_score` でない → `400 invalid_score_format`、`abc` 以外を行のエンジンが言わない → `400 score_format_not_supported` (エンジンへは届かない)。`abc` (と省いたとき) は今までの道 (`POST /api/ai/generate`)。`SongNeed::score_format` で、その形を書ける行へ回す。出力は `score-<n>.abc`・`score-<n>.json` (`application/json`)・`score-<n>.mid` (`audio/midi`)。`/v1/engines` の `capabilities.score_formats`。
- 文書: 約束・`backends/music-gen.md` (実装依頼のプロンプト・呼ばれる時・確かめの表)・`ai-router.md`・`api/reference.md`。

## 試験

- `contract`: `the_score_formats_are_read_loosely`。
- `core`: `a_recording_is_written_as_events_and_midi` (道が無ければ空・`GET /api/ai/music` の答えでなく道が言う・`mode` と `format` を送る・`all` の 3 つを形で見分ける・`midi` だけでも名前 `score` を MIDI と見る・偽りの MIDI とイベントは残さない・`only_score` でなければ断る)。
- `router`: `a_recording_is_written_as_json_and_midi_by_an_engine_that_says_it` (言わないエンジンへは届かない 400・`abc` は今までの道・`all` は 3 つのファイル・偽りは `engine_failed`)。`songs_go_to_the_music_row_that_makes_them` に `/v1/engines` の `score_formats`。

## 入れたこと

- 2026-12-14 12:35:33、`f567f01` を `ai-router-dev` でビルドし (`ai_router`・`ai_router_image`)、`ai-router` を再起動した。`/healthz` は `{"status":"ok","version":"0.14.0"}` (版は v0.15.0 の Release で上げる)。`journalctl -u ai-router` に error・panic は無い。
- 本物の YuE2-V100 (dev の `music-gen` の行) で、`rag-system-dev` から `POST /v1/jobs` (`kind: cover`、`only_score: true`) を流した。音は ffmpeg で作った 12 秒の正弦波 (旋律 C-E-G-E と C・G の持続音)。
  | `score_format` | 出てきたもの | 中身 |
  | --- | --- | --- |
  | `all` | `score-1.abc` (245 B)・`score-1.json` (1,827 B)・`score-1.mid` (292 B)、`done` | ABC は 2 声 (Vocal・Ins)、Ins に C4E4\|G4E4。JSON は `duration` 12.0・`keys` C:major・`chords` C:maj・`structure` verse・`notes` 12 個 (60・64・67・64 の繰り返し、track Ins)。MIDI は `MThd` で始まり、key・chord・section をメタイベントに持つ |
  | `json` | `score-1.json` だけ、`done` | `all` の JSON と同じ大きさ |
  | `midi` | `score-1.mid` だけ、`done` | `audio/midi`、292 B |
- 断る側: `only_score` の無い `score_format: midi` (タグつき) と `score_format: pdf` は、どちらも GPU に届く前に 400 `invalid_score_format`。
- `/v1/engines` は YuE2-V100 の行で `score_formats: ["all","abc","json","midi"]`、ACE-Step の行で `[]`。

## 取り込む側

RAG-System は v0.15.0 を取り込み、チャットの採譜 `transcribe_music` に `format` を足した (向こうの `music-chat-transcribe-formats-2026-12-14.md`、`52ee7d56`・`a317e40c`)。`rag-system-dev` は入れ替えた。

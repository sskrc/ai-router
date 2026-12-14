# 録音の採譜を MIDI・JSON にも書けるようにした (2026-12-14)

利用者の指示 (12-14): 「MIDI と JSON の採譜も取り込んで」。sskrc/ai-router#27 の相談 3 で「約束に入れない」とした答え (`music-gen-quality-2026-12-14.md`) を覆した。調査は [music-gen-transcribe-formats-2026-12-14.md](../research/open/music-gen-transcribe-formats-2026-12-14.md)、方針は [music-gen-transcribe-formats-2026-12-14.md](../plan/open/music-gen-transcribe-formats-2026-12-14.md)。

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

(dev に入れたあと書く)

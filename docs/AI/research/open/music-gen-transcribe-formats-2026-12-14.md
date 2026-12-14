# 採譜の MIDI・JSON (YuE2-V100 の `/api/ai/transcribe`) (2026-12-14)

利用者の指示 (12-14): 「MIDI と JSON の採譜も取り込んで」。sskrc/ai-router#27 の相談 3 で「約束に入れない」と答えたものを覆す。前の調査は [music-gen-yue2-recommendations-2026-12-14.md](../done/music-gen-yue2-recommendations-2026-12-14.md)。方針は [music-gen-transcribe-formats-2026-12-14.md](../../plan/open/music-gen-transcribe-formats-2026-12-14.md)。

## エンジンの道 (YuE2-V100 `88014be` の `webui/ai_api.py` と README)

- `GET /api/ai/transcribe` → `200 {"score": "abc-yue2", "modes": ["melody", "full"], "formats": ["all", "abc", "json", "midi"], "defaults": {"mode": "full", "format": "all"}, "input": "multipart/form-data", "max_bytes": 67108864, "max_files": 8}`。モデルを載せない。dev の行 (V100 の機械の `:18500`) は 12-14 にこの答えを返した。
- `POST /api/ai/transcribe` (multipart): `audio` (必須、1〜8 個、1 つ 64 MiB まで、拡張子 `.wav`・`.mp3`・`.flac`・`.ogg`・`.m4a`・`.opus`)、`mode` (`melody`・`full`、既定 `full`)、`format` (`all`・`abc`・`json`・`midi`、既定 `all`)。→ `202 {"job": ...}`。ジョブの形・様子・出力・消すは生成と同じ道 (`/api/ai/jobs/{id}`)。終わったジョブに `tempo`・`key` の欄が増える (音声 1 つで ABC を作ったとき)。
- 既定は 12-14 の間に 2 回変わった (`7e441bb` で `format` が増え既定 `abc`・`mode` 既定 `melody`、`60dc6e3` で既定が `mode: full`・`format: all`)。
- 出力の名前と形 (音声 1 つ):
  - `format: abc` → `score` (`text/vnd.abc; charset=utf-8`)
  - `format: json` → `score` (`application/json`)
  - `format: midi` → `score` (`audio/midi`)
  - `format: all` → `score` (ABC)・`events` (`application/json`)・`midi` (`audio/midi`) の順。採譜は 2 回走り、時間は約 2 倍。
  - つまり**名前では形が分からない** (`json` だけでも名前は `score`)。形は `content_type` で分かる。
- JSON: `{"duration", "beats": [{time, eighth_position, meter}], "keys": [{start, end, key}], "chords": [{start, end, chord}], "structure": [{start, end, label}], "notes": [{start, end, pitch, track: "Vocal"|"Ins"}]}`。時刻は秒。同時に鳴る音・重なりを削らない。8 MiB まで。
- MIDI: SMF format 1、3 トラック (0 = テンポ・拍子・構造の marker・調とコードの text / 1 = Vocal ch0 / 2 = Ins ch1)。拍子は最も多い拍子 (`88014be`)。8 MiB まで。
- `json`・`midi` は `mode` が効かない (旋律もコードも全部)。生のイベントを出すノード `SheetSage2AudioToEvents` は ComfyUI へのパッチ (`patches/sheetsage2_events.patch`) で、既存の ComfyUI には手で当てる。issue の時点では実モデルで通していない。
- 限界: SheetSage2 が出すのは旋律 2 系統 (Vocal・Ins)・コード・調・構造・拍。ベース・ドラム・伴奏の和音は出ない (RAG-System の調査 `chat-transcribe-music-lead-sheet-only-2026-12-14.md`)。

## AI-Router の今

- 採譜は `kind: "cover"` の `only_score: true` だけで、`POST /api/ai/generate` (multipart) に送る。出力は ABC だけ。
- 音楽のジョブの出力は `music` (名前) と `score` (名前) で探し、楽譜は `OutputShape::Score` (`text/vnd.abc`・`text/plain`、NUL なし、256 KiB まで) だけを受ける。MIDI・JSON を受ける形は無い。
- `RemoteJob` は知らない欄 (`tempo`・`key`) を読み飛ばす (`deny_unknown_fields` でない)。
- `contract/src/transcription.rs` は Whisper の文字起こしの型で、名前がぶつかる。

## RAG-System の今

- チャットの `transcribe_music` は `cover` の `only_score` を頼み、`OutputFilter::ScoreOnly` は名前が `.abc` で終わる出力だけを残す。
- `kind_of` は `audio/*` を `Kind::Audio` にする。`audio/midi` を音として扱うと、チャットの音の再生に回る。ファイルの画面には MIDI の再生 (`MidiDAWPlayer`、拡張子 `.mid`) がある。

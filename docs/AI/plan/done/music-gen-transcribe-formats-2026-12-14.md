# 採譜の MIDI・JSON を約束と呼び手の API に入れる (2026-12-14)

調査は [music-gen-transcribe-formats-2026-12-14.md](../../research/done/music-gen-transcribe-formats-2026-12-14.md)。sskrc/ai-router#27 の相談 3 の答えを覆す (前の方針は [music-gen-yue2-recommendations-2026-12-14.md](../done/music-gen-yue2-recommendations-2026-12-14.md) の 3)。

## 方針

- **エンジンの 2 つの道を、約束の省いてよい部分にする。** `GET /api/ai/transcribe` (無ければ `404`) と `POST /api/ai/transcribe`。画像の `GET /api/ai/image` と同じに、巡回で聞く。YuE2-V100 は今のままで話せる。
- **新しいジョブの種類は作らない。** `cover` の `only_score: true` に `score_format` (`abc`・`json`・`midi`・`all`) を足す。`JobKind` を増やすと `ai-types` と RAG-System の分かれ道が全部変わる。
- **ABC だけ (`score_format` を省く・`abc`) は今の道 (`POST /api/ai/generate`) のまま。** `json`・`midi`・`all` だけを `/api/ai/transcribe` に送る。その道を持たないエンジンは変わらない。
- **`mode` と `format` はいつも書いて送る。音声は 1 つ。** エンジンの既定は 12-14 に 2 回変わった。`mode` は `plan` (`melody`・`full`)、省けば `full`。`mode` は ABC にだけ効く。
- **出力は `content_type` で見分ける** (名前は見ない): `text/vnd.abc` = 楽譜、`application/json` = イベント、`audio/midi` = MIDI。JSON は UTF-8 で、オブジェクトとして読め、`notes` が配列であること。MIDI は `MThd` で始まること。どちらも 8 MiB まで。
- **`formats` は緩く読む。** 知らない値は落とす (`all` が後から増えたように)。厳しく読むと、答え全体を捨てることになる。
- 能力は `MusicCapabilities::score_formats` (呼び手に見える名前。`transcription` は Whisper の型とぶつかる)。巡回で `GET /api/ai/transcribe` から埋め、`/v1/engines` に出す。`SongNeed` で行を選ぶ。誤りの code は `invalid_score_format` (知らない値・`only_score` でない)・`score_format_not_supported`。
- 呼び手のファイルの名前: `score-1.abc`・`score-1.json` (`application/json`)・`score-1.mid` (`audio/midi`)。

## 進捗

| # | 内容 | 状態 |
| --- | --- | --- |
| T1 | `contract`: `ScoreFormat`・`MusicCapabilities::score_formats`・`OutputShape` の `Midi`・`Events` | ✅ |
| T2 | `core`: `GET /api/ai/transcribe` を読んで能力に入れる・`POST /api/ai/transcribe`・出力を形で見分ける・`fetch_events`・`fetch_midi`・模擬のエンジン | ✅ |
| T3 | `router`: `CoverParams::score_format`・`SongNeed`・`job_runner` のファイル名 | ✅ |
| T4 | 試験 (契約・core・呼び手・行の選び方・偽りの出力) | ✅ |
| T5 | 文書 (約束・`backends/music-gen.md`・`ai-router.md`・`api/reference.md`)。前に足した「約束の外の道は呼ばない」の文を直す | ✅ |
| T6 | `cargo test --workspace`、commit・push、`ai-router-dev` に入れ、dev の YuE2-V100 で `json`・`midi`・`all` を 1 回ずつ通す | ✅ |
| T7 | Release v0.15.0、#27 に答えを直して書く | ✅ |
| T8 | RAG-System: v0.15.0 を取り込み、`transcribe_music` に `format`・説明に限界・MIDI はファイルとして・dev を新しくする | ✅ |

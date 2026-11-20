# S1: 音声のストリーミングの client の関数 (2026-11-20)

方針: [router-holds-no-files-2026-11-20.md](../plan/done/router-holds-no-files-2026-11-20.md) 段 S1 (判断 J8)。事実: [streaming-audio-and-wait-status-2026-11-20.md](../research/done/streaming-audio-and-wait-status-2026-11-20.md) A1〜A3。AI-Router の口 (`/v1/audio/speech` の `stream:true`・`/v1/audio/transcriptions` の `stream=true`) は出来ていたので、足りなかった client の関数を足した。呼び手 (再生・部分結果の表示) は RAG-System の方針の段で行う。

## 変えたこと (`ai-router-client`)

```rust
impl RouterClient {
    pub async fn speech_stream(&self, request: &SpeechRequest<'_>, options: &CallOptions)
        -> Result<(String /* content type */, impl Stream<Item = Result<Bytes>> + Send + Unpin + 'static)>;
    pub fn transcribe_stream(&self, recording: Upload, model: Option<&str>, options: &CallOptions)
        -> impl Stream<Item = Result<TranscriptEvent>> + Send + Unpin + 'static;
}
pub enum TranscriptEvent { Delta(String), Done(Transcription) }   // services::TranscriptEvent
```

- `speech_stream`: `POST /v1/audio/speech` に `stream:true` を足して送る (`SpeechRequest` の形は変えない)。要求の前に断られたものは `Err`。音は届いた順の `Bytes`。2 分何も届かないか切れたら `Err` の 1 件で終わる。`tts-wrapper` の行は複数の片のとき WAV の長さ欄が `0xFFFFFFFF` (長さが決まらない) になる。ほかの行 (kokoro など) は終わってから 1 つの塊で届く。
- `transcribe_stream`: `stream=true`・`response_format=verbose_json` で送り、SSE を読む。要求は最初に読まれたとき (タスクの起動) に出る。断られたものは最初の 1 件が `Err`。`Delta` は文の窓 (16 kHz mono PCM WAV で 15 秒を超えるときは窓ごと。それ以外は終わってからまとめて) で、最後に `Done(Transcription)` (時刻つきの全体)。`Done` が来ずに終わると `Err`、5 分何も届かないと `Err`。
- 流れの読み出しは `sse.rs` (どんな切れ方でも読める。単体の試験あり)。

## docs

- `docs/backends/tts-wrapper.md`: 16・110 行目の「`/tts/stream` は呼ばない」を、実際の動き (呼び手が `stream:true` を付けたときだけ、片ごとに呼ぶ。実装は任意で、無いとその要求だけ 502) に直した。道の表と、エージェントに渡す文面に `POST /tts/stream` の取り決め (頭・RIFF の長さ・上限) を足した。

## 検証

- `client_tests.rs` の `a_reading_and_a_transcription_are_streamed_to_the_client`: 本物のルーターに対し、wrapper の長い読み上げが 2 片以上の塊で届き頭が `0xFFFFFFFF` であること、断られたものが `Err`、文字起こしの `Delta` 2 つと `Done`、音声でないものが最初の 1 件 `Err` であること。
- `cargo test -p ai-router -p ai-router-client`。

## 見られないこと

- 実機の VOICEVOX (tts-wrapper) のストリーミング: dev に行が無い。tts-wrapper の模擬 (`MockTtsWrapper`) でだけ確かめた。
- Whisper の窓ごとの逐次: 15 秒を超える 16 kHz mono PCM WAV で、模擬の worker は窓に切らないので、`Delta` が逐次に届くところは試験で見ていない (模擬は終わってから `Delta` を並べる道)。

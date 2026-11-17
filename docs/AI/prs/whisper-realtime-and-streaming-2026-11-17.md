# Whisper のリアルタイム発話対応と Streaming 文字起こし (Issue #1)

日付: 2026-11-17

## 背景

- Issue #1: `POST /v1/audio/transcriptions` を VC などのリアルタイム発話単位の用途で使えるようにする (`language`・`prompt`・`avg_logprob`・`no_speech_prob`・常駐・遅延・`priority=interactive`)。
- 追加要件: Streaming 文字起こし (`stream=true`) への対応。

## 変更内容

1. **`language`・`prompt` の転送 (`audio_api.rs` / `ai_service_client` / `whisper_service`)**
   - `POST /v1/audio/transcriptions` で `language` と `prompt` を読み、`X-AI-Ignored` から外し、`POST /api/ai/transcribe` 経由で `whisper-server` (`/inference`) および `whisper-cli` (`-l` / `--prompt`) に渡すようにした。
   - メモ化 (`files.memo_get` / `memo_put`) のキーに `language` と `prompt` を含め、異なる指定がキャッシュで混ざらないようにした。

2. **`avg_logprob`・`no_speech_prob` の透過 (`ai-contract` / `whisper_service` / `audio_api.rs` / `ai-router-client`)**
   - `TranscriptionChunk` と `ai_router_client::services::Segment` に `avg_logprob: Option<f64>`・`no_speech_prob: Option<f64>` を追加。
   - `whisper_service` の `extract_transcription_chunks` で `whisper-server` の `verbose_json` セグメントから両値を抽出し、`POST /v1/audio/transcriptions` (`response_format=verbose_json`) の `segments[]` に出力するようにした。

3. **16 kHz mono 16-bit PCM WAV の ffmpeg 変換スキップ (`whisper_service/runtime.rs`)**
   - `inspect_pcm_wav` で入力がすでに 16 kHz・モノラル・16-bit PCM WAV かをヘッダ検証し、該当する場合は `ffmpeg` サブプロセスを起動せずそのまま `whisper-server` / `whisper-cli` に渡すようにした。

4. **Streaming 文字起こし (`stream=true`)**
   - `POST /api/ai/transcribe` に `stream=true` を追加。15 秒 (480 KB) を超える音声は 16 kHz mono PCM WAV から純 Rust で窓切り出し (`build_pcm_wav_header`) して順次 `whisper-server` へ送り、完了した窓・セグメントから `event: delta` / `event: done` の SSE を返す。
   - `AiService::transcribe_stream` は SSE をそのまま中継し、JSON のみを返す既存の `/api/ai/transcribe` サーバーに対しても `Delta` + `Done` に変換する。
   - `POST /v1/audio/transcriptions` で `stream=true` (`response_format` は `json` または `verbose_json`) を指定すると、OpenAI 互換の SSE (`transcript.text.delta` / `transcript.text.done`) を返す。メモ化ヒット時も SSE で返す。

5. **常駐・優先度について (既存仕様の確認)**
   - `whisper_service` 自体にアイドルタイムアウトによる自動アンロードはなく、`vram_bytes` が報告され GPU グループの空き予算に収まる限り LLM 等と同居し続ける (`arbiter/models.rs`)。
   - `priority=interactive` (または `X-AI-Priority: interactive`) は `Call::begin` / `Call::engage` により `LlmSlot` と GPU アービタの両方で `batch` より優先される。

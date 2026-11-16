# music-gen の録音入力・カバー・instrumental にルーターが追従 (Issue #3)

2026-11-16。YuE2-V100 が `audio_input` (録音からの生成) と `instrumental` (歌詞なし) に対応し、約束 (`docs/ai-service-protocols.md`) に `audio_input` が入った (7614380) のを受けた、ルーター側の実装。相談の経緯は Issue #3。

## 項目ごと

### 1. 約束の型に `audio_input` (`contract/src/music.rs`)

- `MusicCapabilities` に `audio_input: bool` を足した (`#[serde(default)]`。言わないエンジンは false)。`GET /v1/engines` は能力をそのまま通すので、呼び手にも見える。
- `yue2_turbo()` は `audio_input: true` (自前の `/v1/covers` で録音を受ける)。`testing::yue2_music()` の見本は `false`。

### 2. 録音つきの生成 (`core/src/ai_service_client/heavy.rs`)

- `AiService::generate_music_with_audio`: 通常の generate と同じ検査 (共有の `check_music` に切り出した) に加え、score つきを入口で断る。`options` に要求の JSON、`audio` に録音を multipart で送る (separation と同じ流儀)。ファイル名と MIME は拡張子から決め、拡張子の無いファイル (バックエンドのカバー用一時ファイル) は FLAC として送る。

### 3. カバーは 2 つのエンジンで (`core/.../music.rs`・`router/src/job_api.rs`)

- `MusicEngine::start_cover` が `music-gen` の行でも動くようになった (従来は YuE2-Turbo だけ)。録音はエンジンが採譜し、曲はその楽譜に従う。`only_score` のカバーは採譜だけになる。
- `POST /v1/jobs` の `cover` は、`engine: "music-gen"` と名指したときだけ music-gen の行へ行く。名指さないカバーは従来どおり YuE2-Turbo。新しい入口検査 `cover_ask` が、行のエンジンの `audio_input` を確かめ、取らない行は `400 audio_input_not_supported`。
- カバーの `lyrics` は任意になった: YuE2-Turbo の行では従来どおり必須 (`lyrics_required`)、instrumental な music-gen の行では無しで歌の無いカバーになる。空文字はどちらでも `lyrics_required`。

### 4. instrumental の楽譜の移動 (`core/src/music_score.rs`・新設)

- 約束の「バックエンドが楽譜の Vocal の音を Ins へ移す」を、呼び手が渡した楽譜についてルーターが担う。`music_ask` が、歌詞なしで楽譜のある依頼の楽譜を `music_score::instrumental` に通してからエンジンへ送る。
- 移動は YuE2 の abc-editing の流儀: `Vocal` には休符とコード記号が残り、両方の声が重なるところは歌の旋律が勝つ。`Ins` の無い楽譜には `V: Ins` を作る。
- 方言の素直な形 (単旋律・休符・コード記号・小節線・ブロークンリズム) で読めない楽譜は、**そのまま**送る (タプル・装飾音・和音など)。エンジンが書いた楽譜 (呼び手が楽譜を渡さない生成) は対象外 — エンジン側の仕事のまま。

### 5. 見本とドキュメント

- `mock.rs` の `generate` が multipart を読むようになった (`options` + `audio` を記録し、録音つきは `audio_input` を名乗るエンジンだけ・score つきは断る)。
- `docs/backends/music-gen.md` (能力の一覧・multipart の形・カバーの行き先・楽譜の移動の例外)、`docs/ai-router.md`・`docs/api/reference.md` (カバーの欄と `audio_input_not_supported`) を合わせた。

## 試験

- `cargo test -p ai-contract -p ai-router-core -p ai-router` を実施した (GitHub Actions が使えないため、検証はローカル)。
  - ai-contract: 10 件すべて通過。
  - ai-router-core: 346 件通過・44 件失敗。追加した 5 件 (`a_music_gen_engine_makes_a_cover_of_a_recording` と `music_score` の 4 件: 移動・重なりの優先・`Ins` の新設・読めない楽譜は不変) はすべて通過。
  - ai-router: 417 件通過・63 件失敗。
  - 失敗 107 件は、変更前のコードでも同じ名前・同じ件数で失敗することを、変更を差し戻した実行と比較して確認した。この検証環境に起因するもの (converter のサンドボックスが user namespace を作れない、upscale/mesh/video の子プログラム不在、ffmpeg のビルド差、`apps/ai-worker` など取得範囲外を読む試験) で、変更による新規の失敗は無い。

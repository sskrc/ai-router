# 新しいバックエンドの文書の束ね (段 D)

方針は [new-backends-2026-11-15.md](../plan/open/new-backends-2026-11-15.md) の §4 の D、各段の記録は [P0a](new-backends-p0a-2026-11-15.md)・[P0b](new-backends-p0b-2026-11-15.md)・[L1](new-backends-l1-2026-11-15.md)・[T1](new-backends-t1-2026-11-15.md)・[M1](new-backends-m1-2026-11-15.md)・[V1](new-backends-v1-2026-11-15.md)。2026-11-15。文書だけの段で、進捗表の ✅ はここでは付けない (親が付ける)。

## 書いたもの

- `docs/ai-router.md`: 「いま動くもの」に 1 行。死活に 3 系統の道 (`/health`+`/engines`・`/status`・`/api/status`)。エラーの表に `invalid_frames`・`invalid_res` (動画)・`unsupported_image`・`invalid_engine`・`service_not_allowed` の新しい種類・`model_down` (ジョブ)。ジョブの表に `video`・`mesh`、節「動画 (video)」(params と code・段 `preparing`/`generating`/`receiving`)・「メッシュ (mesh)」(params・段 `uploading`/`generating`/`receiving`・`out_of_memory`)、失敗の code の列。`/v1/audio/speech` の `voicevox.<数>`・`coeiroink.<数>`。`/v1/engines` の表に `video-gen`・`mesh-gen`・`tts` の声。順番待ちの下ろす操作。新しい節「別の機械のエンジン」(鍵・私的なアドレス・規約・向こうに残るもの・下ろす)。
- `docs/ai-features.md`: 行の列の表に `router_mode`・`api_key` (`X-API-Key`・秘密)・`benchmark`・`max_duration` (hyperflow)・`license_note`、別の機械のエンジンの段落 (`NeedsPrivateAddress`)、下ろす操作に 3 系統 (L1 の `openai` の 2 行と並ぶ)。
- `README.md`: 節「別の機械のエンジン 3 つ」(ライセンス・規約は運用者と呼び手の責任・露出・向こうに残る・この PC では動かさない) と「v0.5.0 の変更 (v0.4.0 から)」(破壊的変更。取り込む側を先に)。
- `docs/connect-apps.md`: `video-gen`・`mesh-gen` を `app` の方針の表に、`service_not_allowed` の挙動、すでに作ったトークンは `apply-config` か `token set-policy` で当て直すこと。
- `docs/ai-service-protocols.md`: 表題・系統の表に 3 行・古い「節は段が書きます」の言い方。
- `deploy/ai-services.json` の `$comment`: 3 サービスが `runtime`・`unit`・`install`・`port` を持たない理由。
- コードのコメントだけ: `router/src/job_runner.rs` 冒頭 (「書かれるまで `engine_failed`」を直した)・`core/src/config.rs` の `DEFAULT_MAX_VIDEO_SECONDS` と `LimitFields.tsx` の `VIDEO_MAX_DURATION` (**6 秒は Rust の写しで、2 つは一緒に変える**。P0b の質問への答え。`ai-features.md` の `max_duration` の行にも 1 文)。

## 実装との突き合わせ

エラーの code と params の値は、`rg` でソース (`video_job.rs`・`mesh_job.rs`・`job_api.rs`・`audio_api.rs`・`hyperflow.rs`・`triposr.rs`・`engine_info.rs`・`ai_backends.rs`・`setup/lib/ai-services.sh`・`router/src/testing.rs`) と合わせた。指示の言葉と食い違ったところ:

- `/v1/engines` の欄は `video_engines`・`mesh_engines` ではなく、**`video-gen`・`mesh-gen`** (Rust の `video_gen`・`mesh_gen` に `rename`)。文書は実際の名前で書いた。
- 3 系統の死活の道は、指示の `GET /health` / `/status` / `/engines` ではなく、`tts-wrapper` が `/health` と `/engines`、`triposr` が `/status`、`hyperflow` が **`/api/status`**。
- `out_of_memory` はジョブの `error.code` (HTTP のエラーではない)。`unsupported_image` は `video` を頼むときの 400 だけ (画像を読む子が無い機械)。`invalid_*` の動画の値は `invalid_prompt`・`invalid_steps`・`invalid_frames`・`invalid_res`・`invalid_seed` と `invalid_params`、メッシュの値の誤りは全部 `invalid_params`。
- Cargo の版はまだ 0.4.0 なので、「v0.5.0 の変更」はその旨を書いた。

## 検証

- `check-doc-links.py` (85 files, 0 broken)・`check-code-doc-refs.py`・`python3 -I -m unittest discover -s scripts/tests` (23 件) が通る。`deploy/ai-services.json` は JSON として読める。
- `cargo check -p ai-router --locked` (heavy 枠、共有の target): 通る (コメントだけの変更)。

## 見られなかったこと

- 文書の中の「本物ではまだ確かめていない」点は、各段の記録のままで、この段では何も確かめていない (実エンジンはこの PC に無い)。
- `core/src/ai_service_client/own_api.rs` 冒頭のコメント (「TripoSR と HyperFlow の client は骨で NOT_YET」) はもう古い。この段の指示の外なので触っていない。

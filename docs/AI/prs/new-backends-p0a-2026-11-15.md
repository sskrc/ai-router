# 新しいバックエンド 3 系統の契約と骨 (段 P0a)

方針は [new-backends-2026-11-15.md](../plan/done/new-backends-2026-11-15.md) の §2 と §4 の P0a、事実は [同名の調査](../research/done/new-backends-2026-11-15.md)。2026-11-15。進捗表の ✅ はここでは付けない (親が付ける)。

## 足した公開面 (`contract/`・`router/client/`。あとの段は変えない)

- `contract/ai_services.rs`: `Family::{TtsWrapper, Triposr, Hyperflow}` (`tts-wrapper`・`triposr`・`hyperflow`)・`Family::is_own_api_engine`・`ServiceKind::{VideoGen, MeshGen}` (`video-gen`・`mesh-gen`、`ALL` は 14、`of_service`: `TtsWrapper`→`Tts`・`Triposr`→`MeshGen`・`Hyperflow`→`VideoGen`)。
- `deploy/ai-services.json`: 3 サービス。**`runtime`・`unit`・`install`・`port` なし**、セットアップに何も足さず、既定の行の表にも載せない (他の機械のエンジン)。
- `router/client/jobs.rs`: `JobKind::{Video, Mesh}`。
- `router/client/engines.rs`: `Engines { video_gen, mesh_gen }`。`VideoEngines {modes, steps, frames, resolutions, fps, max_seconds, max_prompt_chars}`・`MeshEngines {formats, min_mc_resolution, max_mc_resolution}`。答えが無い (行が上がっていない) ときは、種類がトークンのものなら**空の一覧**で出る (`image-gen` と同じ)。
- 内部 (公開でない): `core` の `Invalid::NeedsPrivateAddress`・`AiEndpoint::router_mode`・`RowField::RouterMode`・`RowServer::x_api_key`・`LlmProvider::has_router_mode` (llm-wire。`openai` だけ真)。

## 決めたこと

- **鍵**: 3 つのエンジンは APIキー認証を持つ (利用者が 11-15 に文書を更新)。**3 系統とも行の `api_key` を `X-API-Key` で行の URL にだけ送る** (`RowServer::x_api_key`。系統ごとの分岐なし)。ほかの系統の Bearer は変えない。
- **`NeedsPrivateAddress`**: 3 系統の行の URL が公開アドレス (`row_reach` が `HostedApi`。読めない URL も) なら、**鍵の有無にかかわらず**断る。理由は方針 §1「共通」: arbiter を通らない・鍵が平文で公開のホストへ出る・エンジンの鍵は信頼できるネットワーク向け・**管理画面の保存 (`admin::replace_endpoints`) は `endpoints::parse` (検査) のあとで空の鍵を既存の鍵に戻す**ので、鍵を条件にすると鍵のある行の保存が毎回断られる。ループバック・私的アドレス・私的な名前は通る。
- **`MaxDuration` の欄は音楽と動画で共有** (範囲 5〜600 秒)。動画の既定は `DEFAULT_MAX_VIDEO_SECONDS` = 6 (全部の `frames` が通る)。`frames` は `max_duration * 24` 以下。

## あとの段が埋める場所

| 段 | ファイル・関数 |
| --- | --- |
| L1 | `core/ai_backends.rs::ServiceTraits::unloads` (`router_mode` の行を真に。今は `can_unload` を返すだけ)・`needs_group_alone` (`unloads` を使う口は済み)・`llm-wire/src/llm.rs` の `release_model`・`gpu_group.rs::evict_model` |
| T1 | `core/ai_service_client/tts_wrapper.rs`: `TtsWrapper::{state, about, voices, speech, unload}` (今は `NOT_YET`)・`mock_tts_wrapper.rs`・`router/audio_api.rs::speech` (口は `SpeechEngine` で済み。形の検査 `voicevox.<数>` を足す)・`router/engine_info.rs::ask` の `Tts` (`SpeechEngine` 済み)・`docs/ai-service-protocols.md` の節 |
| M1 | `core/ai_service_client/triposr.rs`: `Triposr::{state, unload}` と `generate` (足す)・`mock_triposr.rs`・`router/mesh_job.rs`: `MeshAsk`・`ask_of`・`run` (今は `engine_failed`)・`router/job_runner.rs` (`Work::Mesh` の枝は `mesh_job::run` を呼ぶ。`Done`・`Failure`・`Temp`・`keep`・`stage`・`engine_failed` は `pub(crate)` にした)・`engine_info.rs` の定数 (`mesh_engines`) |
| V1 | `core/ai_service_client/hyperflow.rs`: `Hyperflow::{state, unload}` とジョブの呼び出し (足す)・`mock_hyperflow.rs`・`router/video_job.rs`: `VideoAsk`・`ask_of`・`run`・`engine_info.rs` の定数 (`video_engines`) |

共通の入口は `core/ai_service_client/own_api.rs` の `state_of` (死活・VRAM の大きさ。`liveness::probe`・`vram::measure` が呼ぶ)・`unload` (`gpu_group::unload_service` が呼ぶ)・`EngineState`・`NOT_YET`。系統の分岐はここと `speech.rs::SpeechEngine::for_row` の 2 か所で、各段は自分の `ai_service_client/` のファイルだけを書けばよい。

## 表との食い違い

- 表にない `core/ai_service_client/own_api.rs` と `speech.rs` を足した。分岐を `liveness`・`vram`・`gpu_group`・`audio_api`・`engine_info` に散らさず、系統で選ぶ面 1 つずつにするため (`MusicEngine` と同じ作り)。
- `VideoEngines` に `fps`・`max_prompt_chars`、`MeshEngines` に `min_mc_resolution` を足した (表は `modes`・`steps`・`frames`・`resolutions`・`max_seconds`・`formats`・`max_mc_resolution`)。呼び手がカードに秒数を出し、頼む前に長さを検めるのに要る。不要なら削る (R1 の前なら公開面の変更にならない)。
- `NeedsPrivateAddress` は、方針の元の文 (認証なしの系統の公開アドレス) から、鍵の有無を問わない形にした (上の理由)。
- `Job`・`Work` のうち、`mesh`・`video` の検査の枝は、表の「空の骨」ではなく**入力の規則まで**決めた: `mesh` は画像が要る・`video` は画像が任意 (`InputRule`)・どちらも `engine` を名指すと `invalid_engine`・`params` の検査は `mesh_job::ask_of`・`video_job::ask_of` が持つ (今は何も検べない)。
- `ai-types` の `aiSettings.generated.ts` は、この repo に生成の試験が無く (`the_frontend_types_are_generated_from_the_settings` は無い)、手元の写しは古い。**P0b は手で直す** (`Family`・`AI_SERVICE_TRAITS`・`AI_ENDPOINT_SERVICES`・`Invalid` の `needs_private_address`・`RowField` の `router_mode`)。
- `RowField::RouterMode` は `openai` の行に出る (`ThinkingWire` の次)。`router_mode` は保存されるが、L1 まで何も送らず、グループの規則も変えない (真にしても同じグループに他を置けない)。

## 検証

- `cargo test --workspace --locked --no-fail-fast`: 839 件 (今まで 818) すべて通る。clippy `-D warnings --all-features --all-targets`・`cargo check` (feature なし)・`cargo build --release -p ai-router --locked`・`scripts/check-pack-crates.sh`・`python3 -I -m unittest discover -s scripts/tests`・`check-doc-links.py`・`check-code-doc-refs.py`: 通る。
- 足した試験: 契約 (`ALL` が 14・3 サービスの系統と種類)・`traits` (3 系統の欄・`router_mode` は `openai` だけ)・`NeedsPrivateAddress` (公開 IP・公開の名前・`user@` 付き・IPv4 写像の IPv6・読めない URL を断り、ループバック・私的・`.local` を通す。鍵があっても断る。ほかの系統は対象外)・`endpoints::parse` の取り込みの拒否・`X-API-Key` が鍵を行の URL に送り Bearer を付けない・`unload_service` が系統の API でないエンジンに `/api/ai/unload` を送らない・liveness が系統で聞く・`mesh`/`video` のジョブの入力の規則と `engine_failed`・`/v1/engines` の新しい 2 項目・`Kind::Model`・`JobKind`・`/v1/audio/speech` がラッパーの行に `/api/ai/*` を送らない。
- **変異** (`NeedsPrivateAddress` の検査だけ 3 件。全部試験が落ちた): (1) `HostedApi` の比較を逆に (2) 系統の条件を外す (3) `Hyperflow` を系統の一覧から外す。
- **HEAD との比較**: HEAD のバイナリと今のバイナリを、使い捨ての data_dir・同じ表 (kokoro・whisper・image-gen・ollama の行、全部届かない) で動かし、`/v1/models`・`/v1/engines`・`/v1/capabilities`・`/v1/jobs`・`/v1/files`・`/v1/jobs` の誤り 3 種・`/v1/audio/speech`・`/v1/images/generations`・`/v1/chat/completions` を比べた。応答の本文・状態・ヘッダは同じ (違うのは時刻とトークンの id だけ)。新しい種類を方針に持たないトークンの `kind: video`・`mesh` は、HEAD が `invalid_kind` (400)、今は `service_not_allowed` (403)。

## 見られなかったこと

- 本物の 3 つのエンジン (利用者の機械が要る。T1・M1・V1 のあと)。
- 管理画面の型・表示 (P0b)。セットアップの方針の一覧 `app` への `video-gen`・`mesh-gen` の追加 (P0b。`WIDE_FILES` の `testing.rs` も)。
- 鍵つきの行の `X-API-Key` を実際のエンジンが受けること (文書の言葉だけ)。

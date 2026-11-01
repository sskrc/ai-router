# エンジン情報の API と、ジョブの系統指定 (段 R8、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/done/ai-router-2026-11-01.md) の R8。前の段は [file-jobs-on-ai-router-2026-11-01.md](file-jobs-on-ai-router-2026-11-01.md) (C4。「残したこと」と「決めてほしいこと」1・2 を解く)。API は [docs/ai-router.md](../../ai-router.md) の「GET /v1/engines」、利用者向けの説明は [docs/ai-features.md](../../ai-features.md)。

## 何が起きていたか

C4 でファイルのジョブの「エンジンを動かす所」は AI-Router に替わったが、2 つが RAG-System の表 (`ai_endpoints`) に残っていた。

1. 分離のモデルと stem・読み上げの声・音楽の能力と長さの上限・画像の上限を、RAG-System の表の行のエンジンに直接尋ねていた (`AiService::for_row`・`MusicEngine::for_row`・`family_rows`)。AI-Router にこれを答える API が無かった。
2. ジョブは、RAG-System の表と AI-Router の表が同じ id・service の行を持つことを前提に、AI-Router の行の id (`router_job::row_of`) を指して頼んでいた。C5 で RAG-System の表を消すと成り立たない。

## 変えたもの

| 何 | どこ |
| --- | --- |
| **`GET /v1/engines`**: 系統ごとの、使える選択肢と上限。分離 = モデルと stem、読み上げ = 声と自己紹介 (クレジット)、音楽 = 系統 (`music-gen`・`yue2-turbo`) ごとの能力と長さの上限、画像 = 長い辺と枚数の最大、高解像度化 = モデルと画素の上限。トークンの方針で絞る (系統を挙げていなければ項目が無い)。URL・グループ・鍵は出さない | `router/src/engine_info.rs` (新)・`api.rs` |
| 値は**答えた行の実エンジンに尋ねて**、死活の巡回の末尾で持つ (要求の中ではエンジンに尋ねない)。落ちている行・答えない行は載せない。行の `allowed_models`・音楽の `max_duration` で切った値 | `engine_info::warm`・`liveness.rs` (`Liveness::engines`) |
| **行の選び方**: 行を名指ししない呼び出しは、頼みに応えられる行を選ぶ。分離 = `separation_model` を持つ行、読み上げ = `voice` を持つ行、画像 = `size`・`n` が行の上限に収まる行、曲 = `duration` が行の上限に収まる行。まだ尋ねていない行は外さない。落ちていて答えない行は、それしか無くても選ばない。どれも応えられなければ従来の選び方で、エンジンが断る | `calls.rs` (`Wanted::need`)・`engine_info::Need`・`audio_api.rs`・`image_api.rs`・`job_api.rs` |
| **`POST /v1/jobs` の `engine`**: 曲 (`music`) の系統を言う (`music-gen`・`yue2-turbo`)。カバーは `yue2-turbo` だけ。ほかは `400 invalid_engine` | `job_api.rs` |
| 型は 1 か所 (クライアント): `Engines`・`SeparationEngines`・`SpeechEngines`・`MusicEngines`/`MusicEngine`・`ImageEngines`・`UpscaleEngines`。中の `SeparationModel`・`Voice`・`EngineAbout`・`MusicCapabilities`・`Family` は `rag-core` のもの (写さない)。ルーターとクライアントが同じ型を読み書きする。画面に出す型ではない (画面は RAG-System の既存の答えを読む) ので、`apps/ai-types` の生成物は変えていない | `router/client/src/engines.rs` (新)・`RouterClient::engines()`・`JobRequest::engine` |
| RAG-System は AI-Router の巡回のたびに `capabilities` と一緒に `engines` を読み、`RouterState` が持つ。遅い・落ちている間は前の答えが残り、ルートが無い・断られれば空 (選択肢が空になり、その機能は出ない) | `services/ai_router.rs` (`separation_models`・`speech`・`music`・`image`・`can_separate`・`can_speak`) |
| **C4 の呼び出し側を替えた**: 分離のモデル (`allowed_models`)・吹き替えの伴奏のモデル・読み上げの声と自己紹介 (`Speech::engine` は同期になった。30 秒の写しと行ごとの問い合わせを消した)・音楽の能力と長さ・画像の上限・「出す/出さない」(`separation_served`・`dubbing_offered`)。ジョブは行を名指ししない: 分離はモデル、読み上げは声、曲は `engine`、画像は大きさと枚数。`row_of`・`row_choice` の呼び出し・`takes_whole`・`AiService::for_row`・`MusicEngine::for_row` を呼び出し側から消した | `user_jobs/{separation,dubbing,generation,music,image_job,mod,router_job}.rs`・`services/speech/mod.rs`・`api/{speech,subtitle_translate,jobs}.rs`・`services/liveness.rs` (擬似のエンジン名 `separation`) |
| 画面 (`apps/frontend-web`) は変えていない。画面が読む `/ai/speech/engine`・`/jobs/separation/models`・`/jobs/capabilities` は同じ形で、答えの出どころだけが AI-Router の答えになった | — |

## 判断

- **`/v1/capabilities` を拡げず専用の道にした。** 能力は「使えるか・どの行か」、こちらは「何を選べるか」で、後者は重く (行ごとの問い合わせ)、持ち主 (巡回の末尾) も寿命も違う。
- **エンジンへの問い合わせは巡回で温め、要求では尋ねない。** 要求が最も遅いエンジンの答えを待つと、1 つの届かない行が画面の選択肢を止める (`ai-liveness-polling-2026-10-18.md` と同じ理由)。巡回の末尾に置いたので、状態の公表は遅れない。
- **音楽の長さの上限は、系統の行のうち一番長いもの。** 行ごとに違うときは、`Need::Song` が「その長さを作れる行」を選ぶ。画像も同じ (大きさと枚数のそれぞれの最大を言い、行は収まるものを選ぶ。どれも収まらなければエンジンが断る)。
- **擬似のエンジン名 `separation`**: チャットのツールの表 (`ai_chat`) が `separation_served(settings, &liveness)` の形で呼ぶので、C4 の `upscale` と同じく、`Liveness::answers` が名前で AI-Router の答えを引く。チャット (C3) がそれを使い終えたら、普通の関数に直せる。
- **`fit_image` は残した。** チャットのカード (C3 の範囲) が表の行で切るために呼ぶ。中身は `fit_image_to` (エンジンの上限で切る) に寄せた。

## どう確かめたか

- `cargo test -p ai-router -p ai-router-client`: 297 + 8 件が通る。新規は `engine_info` 8 件 (答えの中身 = 分離のモデルを行ごとに許した分の和・声と自己紹介・音楽の系統ごとの上限・画像の最大、URL・鍵・グループが無い、方針で絞る = 系統が無ければ項目が無い・行を絞る・何も無いトークンは `checked_at` だけ、未巡回と答えない行は空で出る、落ちている行は載らない、**分離のモデルを持つ行へ行く** (2 行のうち、2 つ目の行のモデルは 2 つ目の行のエンジンが作る)・**系統を指す曲** (`engine` の 2 つの系統・不明な系統は `invalid_engine`)・**大きさに収まる行へ行く画像**、`Need` の判定)・`client_tests` 1 件 (本物のルーターにクライアントを向けて `engines()` を読む)。
- `cargo test -p fs --lib`: 1,651 件中 1,647 件。落ちるのは前から落ちる 3 件 (`pdftotext_and_soffice…`・`a_job_reserves_the_disk…`・`a_child_cannot_read_the_workers_environment`) と、負荷でだけ落ちる `a_share_that_expired_during_the_body…` (単独で流すと通る)。新規・書き替えは、偽の AI-Router を使う試験: `ai_router` の `engines` を読む・遅い間は残る・ルートが無ければ空、読み上げ (声の確認・行を名指ししない・エンジンが無いと使えない・ルーターが無いと使えない)、分離 (出す/出さない・モデルが無ければ `Disabled`・頼みに行が無い)、`api::jobs` の出す/出さない (吹き替え = 分離と読み上げと翻訳の全部)、チャットの `separate_audio` と `generate_music` の試験 (エンジンの上限は AI-Router の答え)。
- `cargo test -p rag-core --lib`: 523 件通る (前から落ちる `converter_sandbox` の 1 件を除く)。`rag-core` は変えていない。
- `cargo clippy -p fs -p ai-router -p ai-router-client --all-targets -- -D warnings`: 0 件。
- grep: C4 の呼び出し側 (`services/user_jobs/`・`services/speech/`・`api/{jobs,speech}.rs`) の本番のコードに、RAG-System の `ai_endpoints` 表を読む所は無い (`family_rows`・`AiService::for_row`・`MusicEngine::for_row`・`row_choice`・`row_of` が 0 件)。残るのは下の「残したこと」。
- dev の実物での確かめは、下の「dev での確かめ」に書く。

## 残したこと・範囲外

- **字幕の翻訳・吹き替えの訳の LLM の行** (`services/subtitle_translate.rs` の `translation_rows`・`api/subtitle_translate.rs` の `row_choice`) は、RAG-System の用途の割り当て (`ai_assignments.subtitle_translation`) と、その行の id を AI-Router の行と照らす所に残した。エンジンの情報ではなく、LLM の選択の設定 (どのモデルで訳すか) で、キャプション (C2)・チャットの既定のモデル (C3) と同じ割り当ての仕組みを共有する。C5 でこの割り当てをどう移すか (AI-Router の束の名前を設定の値にする、など) を決めてから替える (決めてほしいこと 1)。
- **チャット (C3 の範囲)**: `ai_chat/media_host.rs` (`offer.serves(Family::ImageGen…)`)・`ai_chat/music.rs`・`ai_chat/host_schema.rs` (画像・曲・分離のツールの定義の上限)・`ai_chat/generation.rs` (カードを切る `widest_row`)・`status_payload.rs` (読み上げの出力) は、まだ RAG-System の表の行を読む。ツールの出す/出さないとカードの上限が、ジョブを始めるときの上限 (AI-Router の答え) と食い違いうる。C3 がチャットを AI-Router のターンに載せたあと、これらは `RouterState` の `image()`・`music()`・`can_separate()`・`can_speak()` を読む (この段で用意した)。試験 2 つ (`ai_chat::separation`・`ai_chat::generation` の曲の長さ) は、エンジンの上限が AI-Router の答えになったので、その形に書き替えた。
- **ベンチマーク** (`benchmarks/`) はローカルのエンジンを直に呼ぶ (C4 のまま、C5 で消える)。
- **高解像度化のモデルの一覧**は、RAG-System ではまだ `rag-core` の定数 (`IMAGE_UPSCALE_MODELS`) を読む。AI-Router の答え (`upscale.models`) は出してあり、`rag-core` の `image_upscale` を AI-Router へ移す (D) ときに RAG-System の側を読み替える。
- 音楽・カバー・画像の生成は dev の AI-Router に系統が無い (下の確かめも「未」)。

## 決めてほしいこと

1. 字幕の翻訳・吹き替えの訳の LLM の選び方 (用途の割り当ての移し先)。C2 (キャプション)・C3 (チャットの既定) と一緒に、C5 の前に決める。
2. 行を名指ししないジョブは、2 行が同じモデルを許すとき、先に答えた行 (動いている行、次に未確認の行、表の順) へ行く。行ごとの混み具合 (空いている行へ) を見るかは、行が複数ある運用が出てからでよいと考えた。

## dev での確かめ

コミット `874f5a71` (`e63821b4` を含む。ほかの段の文書だけの差) を `git archive` で別名の clean-src に展開し、`fs`・`rag_index_worker`・`ai_router`・`ai_router_image` を `RAG_BUILD_*` を渡して release で作り直した (3 分 5 秒)。`rag-ai-router`・`rag-backend`・`rag-index-worker` を入れ直し、`/api/fs/system/version` が `874f5a71`・`dirty: false`。

| 確かめ | 結果 |
| --- | --- |
| `GET /v1/engines` (rag-system のトークン) | 実のエンジンから出た: 分離 = `UVR-MDX-NET-Inst_HQ_3` (stem は vocals・instrumental)、読み上げ = kokoro (声 25・言語 8)、高解像度化 = 6 モデル・24 百万画素。`image-gen`・`music` は表に行が無いので、項目はあって中は空 (`max_side: 0`・`engines: []`)。`capabilities` の同じ系統は `unavailable` |
| `GET /api/fs/jobs/separation/models`・`/ai/speech/engine` | 同じ形で、AI-Router の答えから (モデル 1 件・kokoro の自己紹介とクレジット) |
| 読み上げ (行を名指ししない) | `POST /api/fs/ai/speech` が 200 (WAV 142,844 バイト、10.4 秒)。声が無いと 422。途中、別のセッションが kokoro を再起動した間 (行が `down`) は 503 (`model_down`) で、戻ると通った |
| 分離 (行を名指ししない) | `voice.wav` (読み上げの音) が `completed`。`voice (ボーカル).flac`・`voice (伴奏).flac`。存在しないモデルは 400 (`The model nope is not one that may be used`) |
| 片づけ | AI-Router の `jobs`・`files` は 0。試験のフォルダ (`r8-check`) と作業の写しは消した |

**未**: 音楽・カバー・画像の生成 (dev の AI-Router に系統が無い。試験だけ)・画面 (ブラウザ) での選択肢の見え方・AI-Router が答えないときの縮退の実機 (試験だけ: `services::ai_router` の「遅い間は残る・ルートが無ければ空」と、`api::jobs`・`separation` の「選択肢が空なら出ない・`Disabled`」)。

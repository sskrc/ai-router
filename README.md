# AI-Router

AI の土台のサーバーです。LLM と AI サービスの振り分け・GPU の割り振りとモデルの載せ下ろし (埋め込みも、ほかのモデルと同じ規則)・ジョブ・Web 検索を、アプリケーションから分けて出します。持つのは互換 API (`/v1/chat/completions`・`/v1/messages`) と、GPU の順番待ち・窓・ファイルの仮置き・AI サービスの API で、**エージェント (チャットのハーネス) は持ちません**。別の機械のエンジン (VOICEVOX・COEIROINK・TripoSR・HyperFlow) の行も指せます (下)。チャットは [RAG-System](https://github.com/sskrc/RAG-System-2) のもので、AI-Router を LLM の行き先の 1 つとして呼びます。
もとは [RAG-System](https://github.com/sskrc/RAG-System-2) の一部で、2026-11-02 にこのリポジトリへ分けました (経緯は [docs/AI/prs/repo-split-2026-11-02.md](docs/AI/prs/repo-split-2026-11-02.md))。
呼ぶ側は URL とアクセストークンだけを持ち、ほかのアプリケーションも同じ仕組みで使えます。

何が動くかと API は [docs/ai-router.md](docs/ai-router.md) に、AI の機能の一覧は [docs/ai-features.md](docs/ai-features.md) にあります。チャットの道具とハーネスは、RAG-System のリポジトリ (`docs/AI_Chat.md`・`docs/chat-harness.md`) にあります。

## 中身

| 場所 | 何か |
| --- | --- |
| `apps/backend-rs/router/` | サーバー (`ai-router`、バイナリは `ai_router`) |
| `apps/backend-rs/router/client/` | 型つきのクライアント (`ai-router-client`)。呼ぶ側の Rust が使う |
| `apps/backend-rs/contract/` | AI-Router の答えと問いの型 (`ai-contract`) |
| `apps/backend-rs/llm-wire/` | LLM の API の口 (`llm-wire`)。行を 1 つ呼ぶ `LlmClient`・Ollama・OpenAI 互換・Anthropic の口。順番待ちを知らない |
| `apps/backend-rs/core/` | 基盤 (`ai-router-core`)。サーバーとワーカーが共有する部品 (GPU の順番待ち・AI サービスのクライアント・変換の子など) |
| `apps/ai-router-admin/` | 管理画面 (`/ui/`) |
| `apps/ai-types/` | AI-Router の取り決めの型 (設定・順番待ち・ジョブ。Rust の試験が書く) |
| `apps/ai-worker/` | Python の AI ワーカー (OCR・顔・CLIP・音源分離・背景の除去 (BiRefNet) など) |
| `apps/e2e-kit/` | headless Chrome の道具 (管理画面の確かめの台本が使う) |
| `deploy/` | AI サービスの一覧 (`ai-services.json`) |
| `ai-router-setup.sh`・`setup/` | インストーラ。LXD のコンテナを作り、AI-Router と AI サービスと、Web 検索の SearXNG (Docker の compose) を入れる ([docs/setup.md](docs/setup.md)) |
| `native-stack.manifest.json`・`scripts/assets-dist.py` | llama.cpp・whisper.cpp の束 (このリポジトリの Release) の一覧と、取る道具 |
| `scripts/vendor-packages.py` | ほかのリポジトリの Release の tarball (`*.manifest.json` の `files`) を、`package.json` の版と `pnpm.overrides` に合わせる道具。今は取るものが無い |

## 組む・試す

Rust (1.93 以上):

```bash
cd apps/backend-rs
cargo build --release -p ai-router      # target/release/ai_router
cargo test --workspace --locked
cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings
```

画面 (Node 22、pnpm は直下の `package.json` の `packageManager`):

```bash
pnpm install --frozen-lockfile                 # 直下の workspace (apps/*: 管理画面・ai-types)
pnpm --dir apps/ai-router-admin lint && pnpm --dir apps/ai-router-admin typecheck && pnpm --dir apps/ai-router-admin test
pnpm --dir apps/ai-types typecheck
pnpm --dir apps/ai-router-admin build         # dist/ を AI-Router が配る (インストーラが作る)
```

Python: `python3 -m unittest discover -s scripts/tests`、`apps/ai-worker/tests` は `apps/ai-worker/requirements-test.txt` を入れた Python 3.14 で `python -m unittest discover -s tests -p "test_*.py"`。

## 入れる

AI-Router は、**単独で入れるサーバー**です。ホストの LXD に専用のコンテナを作ります (呼び手のアプリのコンテナとは別)。

```bash
cp ai-router-deploy.toml.example ai-router-deploy.toml   # PUBLIC_BIND_ADDRESS を書く
./ai-router-setup.sh                                       # コンテナ ai-router を作って入れる
./ai-router-setup.sh --dev                                 # 開発用: コンテナ ai-router-dev に、この作業ツリーをマウントして入れる
```

手順・設定・GPU・コンテナの作り方は [docs/setup.md](docs/setup.md)、アプリとのつなぎ方 (URL とトークン) は [docs/connect-apps.md](docs/connect-apps.md) にあります。インストーラの検査は、`cargo test --workspace` (設定の書き出しを読む試験)・`scripts/check-shell.sh` (shellcheck)・`python3 -m unittest discover -s scripts/tests` です。

## 音声対話 (haru-server)

全二重の音声対話 (Haru-4B) の行 `haru-server` と、WebSocket の `GET /v1/dialogue` があります (種類 `dialogue`、別の機械のバックエンド `sskrc/haru-server`)。仕様は [docs/backends/haru-server.md](docs/backends/haru-server.md)、呼び手の Rust のクライアントは `ai-router-client` の `RouterClient::dialogue` (版は v0.7.0 から。先に取り込む側を替えてからサーバーを入れ替える)。

## 別の機械のエンジン 3 つ (tts-wrapper・triposr・hyperflow)

VOICEVOX・COEIROINK のラッパー (`tts-wrapper`)・TripoSR (`triposr`、画像から 3D のメッシュ)・HyperFlow (`hyperflow`、動画) の行を足せます。v0.8.0 から TRELLIS.2 (`trellis2`、画像から PBR テクスチャ付きの 3D メッシュ。[docs/backends/trellis2.md](docs/backends/trellis2.md)) も同じ扱いです。**この機械では動かしません**。インストーラは何も入れず、起こさず、既定の行にも載せません。運用者が別の機械で立てたエンジンを、管理画面で行の URL に書いて指します。呼び方と仕様は [docs/ai-router.md の「別の機械のエンジン」](docs/ai-router.md#別の機械のエンジン-tts-wrappertriposrtrellis2hyperflow)と [docs/ai-service-protocols.md](docs/ai-service-protocols.md)、行の欄は [docs/ai-features.md](docs/ai-features.md) にあります。使う前に次を読んでください。

- **ライセンスと規約は、AI-Router が判断しません。運用者と呼び手の責任です。**
  - VOICEVOX・COEIROINK は、キャラクターごとに利用規約 (クレジットの表記・商用の可否・用途の制限) が違います。AI-Router は声を断らず、クレジットも足しません。声を選び、できた音を使う側が、そのキャラクターの規約に従ってください。
  - HyperFlow の重みは MiniMax H3 Community License です。EU・英国・韓国・米国での利用に事前の許諾が要ること、公開した生成物を AI 生成と明示すること、製品の UI に "MiniMax H3" を表示することなどの条件があります。AI-Router は出力に AI 生成の印を付けず、表示もしません。
  - 行の `license_note` に、管理者の言葉で版とライセンスを書けます (`GET /v1/engines` には出ません)。
- **露出**: エンジンは API キーだけで守られ、HTTPS ではありません。別の PC のエンジンは、API キーをかけて、**私的なネットワークだけ**に出してください。AI-Router の機械のアドレスだけを通すのが安全です。行の URL が公開アドレスなら、鍵があってもなくても設定の検査が断ります (TLS のプロキシを置くなら、その私的な名前を URL に書きます)。行の `api_key` は秘密で、`X-API-Key` で、その行の URL にだけ送ります。
- **出力が向こうに残る**: 生成した音・動画・メッシュが、エンジンの側に残ることがあります。HyperFlow には出力を消す道が無く、向こうの機械で増え続けます。片づけは向こうの運用者の仕事です。
- **この PC では動かさない設計**: 3 つのエンジンの本物は、この機械に入れません。試験は模擬のエンジンだけで、**本物のエンジンでの確認は済んでいません** (各エンジンの応答の欄の名前・認証の挙動の一部は、エンジンの文書の言葉と筋からの決めです。詳しくは [docs/AI/prs/](docs/AI/prs/) の `new-backends-*` の「見られなかったこと」)。

## 呼び手のアプリが取るもの

AI-Router を呼ぶアプリ (つなぎ方と例は [docs/connect-apps.md](docs/connect-apps.md)) は、AI の動作を持たず、このリポジトリの Release から次を取り、URL とトークンで AI-Router を呼べます。

- Rust: `ai-router-client`・`ai-contract` を、Release の `ai-router-crates-vX.Y.Z.tar.gz` (展開すると `ai-router/apps/backend-rs/…`。独自の workspace の根を持つ) の path 依存で。`scripts/pack-crates.sh` が作る。同じ tarball に LLM の API の口 `llm-wire` も入る (チャットサーバーが取る。[docs/ai-router.md の「Release の crate」](docs/ai-router.md#release-の-crate))。
- 画面: AI-Router の型 `@sskrc/ai-router-types` を、Release の資産の tarball (`sskrc-ai-router-types-<版>.tgz`) で (sha256 を固定し、`pnpm.overrides` の `file:` で向ける)。`scripts/pack-packages.sh` が作る。
- チャット (`ai-host-contract`・`@sskrc/chat-ui`・`@sskrc/chat-types`・`@sskrc/chat-sdk`) は、`v0.3.0` からこのリポジトリの Release に入りません。(`v0.2.0` までは、ここに入っていた)。チャットのターン API・短いトークン・`[turns]`・`[harness]` は、A1 でこのサーバーから消えました。チャットは当時 `sskrc/ai-chat` へ分けましたが、2026-11-20 に ai-chat を廃止して RAG-System (`sskrc/RAG-System-2`) へ戻しました。いまチャットは RAG-System のアプリの中にあり、パッケージとしては配りません。

### v0.4.0 の破壊的変更 (v0.3.0 から)

A1 で AI-Router からチャットの機能を外した版です (記録 [docs/AI/prs/chat-product-split-a1-2026-11-14.md](docs/AI/prs/chat-product-split-a1-2026-11-14.md))。互換の別名は置きません。

- `ai-contract`: `tool_policy` (`ToolProvider`・`ToolPolicy`・`mcp_provider`) が無い。
- `ai-router-client`: `turns` (`start_turn` ほか)・`session_tokens` (`create_session_token`)・`Capabilities` の `tools`・`mcp_servers` (`ToolsInfo`) が無い。`futures` への依存も無い。
- `llm-wire`: 組を渡さない口が既定で下書きにしていたハーネスの 3 つの道具 (`Drafted::harness_files`) が無い。下書きにする道具は呼び手が `with_drafted` で渡す。
- `@sskrc/ai-router-types`: `exports` から `./turn`・`./chatTools`・`./hostTools` が消えた。
- AI-Router のサーバー: ターン API (`/v1/turns` ほか)・短いトークン (`airs_`・`POST /v1/session-tokens`)・トークンの方針の `tools`・`mcp_servers`・`skip_confirmation`・`session_tokens_per_user`・`cors_origins`・設定 `[turns]`・`[harness]`・`ai_tool_policy` が無い。`GET /v1/capabilities` に `tools`・`mcp_servers` が無い。前の `router.db` は開くときに止まる (消して作り直す)。
- **順番**: v0.3.0 の `ai-router-client` は `Capabilities.tools` を必須の欄として読むので、新しい AI-Router の `capabilities` を読めない。新しいクライアントは古い AI-Router の答えを読める。取り込む側 (RAG-System。当時は ai-chat も) を先に v0.4.0 に替えてから、AI-Router を入れ替える。

### v0.5.0 の変更 (v0.4.0 から)

新しいバックエンド 3 系統と、llama-server の router mode のアンロードを足した版です (方針 [docs/AI/plan/done/new-backends-2026-11-15.md](docs/AI/plan/done/new-backends-2026-11-15.md)、記録は [docs/AI/prs/](docs/AI/prs/) の `new-backends-*`)。互換の別名は置きません。

- `ai-contract`: `ServiceKind` に `video-gen`・`mesh-gen` が増え (14 になる)、`Family` に `tts-wrapper`・`triposr`・`hyperflow` が増えた。
- `ai-router-client`: `JobKind` に `Video`・`Mesh`、`Engines` に `video_gen`・`mesh_gen` (`GET /v1/engines` では `video-gen`・`mesh-gen`) が増えた。`Capabilities` の `services`・`rows` に、新しい `kind` (`video-gen`・`mesh-gen`) が出る。
- `@sskrc/ai-router-types`: `Family`・`AiEndpoint` (`router_mode`)・`AI_ENDPOINT_SERVICES`・`AI_SERVICE_TRAITS` に新しい行が増えた。
- AI-Router のサーバー: `app` の型のトークンの方針が `video-gen`・`mesh-gen` を許す (`index` は許さない。**すでに作ったトークンの方針は、`apply-config` で当て直すまで変わらない**)。`kind: "video"`・`"mesh"` のジョブは、方針が許さないトークンには `403 service_not_allowed` です。行に `router_mode` (`openai` の行だけ) が増えた。
- **順番 (破壊的)**: v0.4.0 以前の `ai-router-client` は、`ServiceKind` の知らない値 (`video-gen`・`mesh-gen`) を含む `capabilities` を読めない (知らない値を読み飛ばさない)。新しいクライアントは古い AI-Router の答えを読める。**取り込む側 (RAG-System。当時は ai-chat も) を先に v0.5.0 に替えてから、AI-Router を入れ替える**。

### v0.16.1 の変更 (v0.16.0 から)

管理画面の直しだけの版です (記録 [docs/AI/prs/admin-token-copy-http-2027-01-02.md](docs/AI/prs/admin-token-copy-http-2027-01-02.md))。

- 管理画面: http で別の機械から開いたとき、新しいトークンのコピーボタンが効かなかったのを直した。
- **取り込む側 (RAG-System) の注意**: 直す所は無い。API・型・クライアントは v0.16.0 と同じで、版の数字だけが変わる。

### v0.16.0 の変更 (v0.15.0 から)

書いている途中の道具の呼び出しの量を、流れの中で知らせるようにした版です (記録 [docs/AI/prs/tool-draft-events-2026-12-21.md](docs/AI/prs/tool-draft-events-2026-12-21.md))。

- AI-Router のサーバー: Anthropic の形 (`POST /v1/messages`) の流れる要求で、`eager_input_streaming: true` を付けた道具の呼び出しを、モデルが書いている間に出来事 `event: ai_router_tool_draft` (`index`・`tool`・`target`・`lines`・`bytes`) で知らせる。引数そのものは流さず、呼び出しは今までどおり段の終わりに丸ごと出す。1 つの呼び出しにつき 1 秒に 4 回まで。Anthropic の行には同じ道具に `eager_input_streaming` を付けて送る。OpenAI の形の要求には出ない。標準の SDK は知らない出来事を読み飛ばす。
- `ai-router-client`: `extensions::TOOL_DRAFT_EVENT` と `extensions::Draft` (`data`・`of`)。
- **取り込む側 (RAG-System) の注意**: `llm_wire::anthropic_compat::send_message` は、この出来事を `ReplySink::other_event` に渡す。`Draft::of` で読んで下書きにする。呼び出しが丸ごと届いたときに `llm-wire` 自身が作る下書きは、番号の付け方が違う (ブロックの番号) ので、AI-Router が知らせた流れでは捨てる。

### v0.15.0 の変更 (v0.14.0 から)

録音の採譜を ABC のほかに JSON (音符・拍・調・コード・構成) と MIDI でも受け取れるようにした版です (sskrc/ai-router#27。記録 [docs/AI/prs/music-gen-transcribe-formats-2026-12-14.md](docs/AI/prs/music-gen-transcribe-formats-2026-12-14.md))。

- エンジンの約束 (`music-gen`): 採譜の道 `GET /api/ai/transcribe` (受ける `formats`)・`POST /api/ai/transcribe` (multipart の `audio`・`mode`・`format`) を、約束の**省いてよい**部分にした。言わないエンジン (GET が 2xx でない) は今までどおり ABC だけ。出力は名前でなく形 (`Content-Type` と先頭のバイト) で見分ける。JSON・MIDI はそれぞれ 8 MiB まで。
- AI-Router のサーバー: `POST /v1/jobs` の `cover` の `params.score_format` (`abc`・`json`・`midi`・`all`。`only_score: true` のときだけ)。約束の値でないか `only_score` が無ければ `400 invalid_score_format`、行のエンジンが言わない形は `400 score_format_not_supported`。行を名指さない依頼は、その形を言う行へ回る。出てくるファイルは `score-{n}.abc` (`text/vnd.abc`)・`score-{n}.json` (`application/json`)・`score-{n}.mid` (`audio/midi`)。`abc` か省いたときは今までどおり。`GET /v1/engines` の `music.engines[].capabilities.score_formats` (言わなければ `[]`)。
- `ai-contract`: `ScoreFormat` (`parse`・`as_str`・`ALL`)・`MusicCapabilities::score_formats` (serde の既定は空。知らない値は読み飛ばす)・`writes_score_as`・`OutputShape::{Events, Midi}`・`OutputShape::of_score`・`SCORE_EVENTS_MAX_BYTES`。**`MusicCapabilities` を欄を全部書いて作るところには `score_formats` を足す。`OutputShape` を `_` 無しで全部挙げる `match` は止まる。**
- `ai-router-core`: `AiService::transcribe_recording`・`fetch_events`・`fetch_midi`、`MusicAskWire::score_format`、`MusicSong::{events, midi}`。**これらを欄を全部書いて作るところは欄を足す。**
- **取り込む側 (RAG-System) の注意**: 採譜の出力が `.abc` だけとは限らなくなった。`.json`・`.mid` も楽譜として扱う (MIDI は `audio/*` だが曲の音ではない)。YuE2-V100 の採譜は SheetSage2 の旋律 2 本 (Vocal・Ins)・コード・調・構成・拍で、ベース・ドラムは無い。

### v0.14.0 の変更 (v0.13.0 から)

曲・カバーに品質の段 `quality` を足し、YuE2 の推奨 (カバーの既定の `plan`・楽譜の形) を約束に書いた版です (sskrc/ai-router#27。記録 [docs/AI/prs/music-gen-quality-2026-12-14.md](docs/AI/prs/music-gen-quality-2026-12-14.md))。

- エンジンの約束 (`music-gen`): `GET /api/ai/music` に `qualities` (省いてよい。受ける段 `draft`・`standard`・`high`) が増えた。`POST /api/ai/generate` の `quality` は、`qualities` を言うエンジンにだけ、頼まれたときだけ付く (付けないときは欄が無いので、今のエンジンは変えなくてよい)。参照音声付きで `plan: null` なら、楽譜を扱うエンジンの既定は `melody` (`only_score` の採譜も)。`melody` に渡した楽譜のコード記号は、エンジンが外してよい。楽譜は `abc-yue2` (ABC) だけで、MIDI・JSON は渡せない。
- AI-Router のサーバー: `POST /v1/jobs` の `music`・`cover` の `params.quality`。約束の段でなければ `400 invalid_quality`、行のエンジンが言わない段は `400 quality_not_supported`。行を名指さない依頼は、その段を言う行へ回る。`GET /v1/engines` の `music.engines[].capabilities.qualities` (言わなければ `[]`)。YuE2-Turbo は言わない。
- `ai-contract`: `MusicQuality` (`parse`)・`MusicCapabilities::qualities` (serde の既定は空)・`takes_quality`。**`MusicCapabilities` を欄を全部書いて作るところには `qualities` を足す** (`..MusicCapabilities::yue2_turbo()` で作るところはそのまま)。古いクライアントは新しい欄を読み飛ばす。
- **取り込む側 (RAG-System) の注意**: YuE2-V100 は、参照音声付きで `plan` を省いたときの既定を `full` から `melody` にした。カバーの `only_score` で採譜するとき、`plan` を省くとコード記号の無い楽譜になる。和音も要るなら `plan: "full"` を送る。

### v0.13.0 の変更 (v0.12.0 から)

ACE-Step を専用の種類 `ace-step` にし、呼び手が曲のエンジンを種類で名指せるようにした版です (sskrc/ai-router#26・sskrc/RAG-System-2#40。記録 [docs/AI/prs/ace-step-service-2026-12-12.md](docs/AI/prs/ace-step-service-2026-12-12.md))。

- 種類 `ace-step` (family は `music-gen`。管理画面では「音楽生成 (ACE-Step)」、文書は [docs/backends/ace-step.md](docs/backends/ace-step.md))。
- AI-Router のサーバー: `POST /v1/jobs` の `engine` を family でなく**種類の名前** (`music-gen`・`ace-step`・`yue2-turbo`・`triposr`・`trellis2`) として読み、その種類の行だけに作らせる。**`engine: "music-gen"` は `ace-step` の行を含まない** (v0.12.0 では含んだ)。`GET /v1/engines` の `music.engines` は種類ごとに 1 つで、各項目に `service` が付く (表の順。`of(Family::MusicGen)` は `music-gen` の種類を読む)。
- `ai-router-client`: `JobRequest::service` (`engine` として、`JobRequest::engine` より先に送る)・`MusicEngine::service` (serde の既定は空)・`MusicEngines::of_service`。**`JobRequest`・`MusicEngine` を欄を全部書いて作るところには `service` を足す**。

### v0.12.0 の変更 (v0.11.1 から)

ACE-Step 1.5 を `music-gen` の行としてつなげるようにした版です (sskrc/ai-router#26。記録 [docs/AI/prs/ace-step-music-gen-2026-12-12.md](docs/AI/prs/ace-step-music-gen-2026-12-12.md))。

- エンジンの約束 (`music-gen`): `GET /api/ai/music` に `min_seconds` (省いてよい。秒を受けるエンジンの最短。既定 5) が増えた。AI-Router はそれより短い `duration` を `400 invalid_duration` で断る。ACE-Step の層は `10` を答える。
- AI-Router のサーバー: 行を名指さない曲・カバーの依頼は、その依頼ができる `music-gen` の行へ回る (`duration` の有無と範囲・歌詞なし・`plan`・楽譜・`only_score`・カバー)。`GET /v1/engines` の `music` は、同じ系統の行の能力を合わせたもの (どれかの行ができること。`length` が行で違えば `capped`) を言う。前は一番長く作れる 1 行の能力だった。失敗した呼び出しも、管理画面のログに行とモデルが残る ([docs/AI/prs/failed-call-row-in-activity-2026-12-09.md](docs/AI/prs/failed-call-row-in-activity-2026-12-09.md))。
- `ai-contract`: `MusicCapabilities::min_seconds` (serde の既定 5)・`takes_seconds`・`joined`・`MUSIC_MIN_SECONDS`。**`MusicCapabilities` を欄を全部書いて作るところには欄を足す** (`..MusicCapabilities::yue2_turbo()` で作るところはそのまま)。古いクライアントは新しい欄を読み飛ばす。

### v0.11.1 の変更 (v0.11.0 から)

チャットの長い答えが 10 分で切れていたのを直し、行の失敗を種類で言うようにした版です (記録 [docs/AI/prs/stream-whole-timeout-2026-12-09.md](docs/AI/prs/stream-whole-timeout-2026-12-09.md))。

- AI-Router のサーバー: 行のモデルへの流れる呼び出しを、全体の 600 秒でなく、600 秒なにも来ないことで区切る。行の失敗のコードに `upstream_refused` (モデルのサーバーが要求そのものを 4xx で断った。再送しない)・`upstream_silent` (600 秒なにも送らなかった) が増えた。ほかは今までどおり `upstream_error`。どれも `502` (流れの中ならエラーの出来事)。
- `llm-wire`: `LlmClient::chat` の失敗が `String` から `ChatError { said, failure }` に (`ChatFailure::{Refused, Silent, Broken}`)。`String` へは `String::from` か `?` で、行の言葉は `Deref<Target = str>` で読める。`LlmClient::with_stream_idle`・`http::INFERENCE_STREAM_IDLE`。`openai_compat::chat_completion` も `ChatError` を返す。`OllamaError::Refused(status, message)` が増えた (**`OllamaError` を `_` 無しで全部挙げる `match` は止まる**)。`Ollama::chat_stream` の時間は `Option<Duration>`。

### v0.11.0 の変更 (v0.10.0 から)

入力画像から画像を作る道 (img2img) と、利用者のジョブの種類 `background-removal` を足した版です (記録 [docs/AI/prs/img2img-2026-12-04.md](docs/AI/prs/img2img-2026-12-04.md)・[docs/AI/prs/release-v0-11-0-2026-12-04.md](docs/AI/prs/release-v0-11-0-2026-12-04.md))。

- AI-Router のサーバー: `POST /v1/images/edits` (multipart の `image`・`prompt`・`strength` ほか、答えは `generations` と同じ)。入力画像を受けるとエンジンが言った行 (`GET /api/ai/image` の `image_input`) だけに送り、受けない行は `400 image_input_not_supported`。`GET /v1/engines` の `image-gen` に `image_input`。エンジンの約束: `image_input: true` のエンジンには `POST /api/ai/generate` を multipart (`options`・`image`) でも送る。
- `ai-contract`: `JobKind::BackgroundRemoval` (`"background-removal"`)。**`JobKind` を `_` 無しで全部挙げる `match` は、取り込むとコンパイルが止まる。**
- `ai-router-core`: `ImageCapabilities::image_input`・`ImageRequest::strength`・`AiService::generate_image_from`。
- `ai-router-client`: `ImageRequest` の `picture`・`strength` (`picture` があると `/v1/images/edits` へ)、`ImageEngines::image_input`。`ImageRequest`・`ImageEngines` を欄を全部書いて作るところは、欄を足す。

### v0.10.0 の変更 (v0.9.0 から)

画像の背景を消す BiRefNet を足した版です (記録 [docs/AI/prs/birefnet-background-removal-2026-12-01.md](docs/AI/prs/birefnet-background-removal-2026-12-01.md)・[docs/AI/prs/release-v0-10-0-2026-12-01.md](docs/AI/prs/release-v0-10-0-2026-12-01.md))。

- AI-Router のサーバー: `POST /v1/images/background-removal` (multipart の `image`・`output` (`rgba`・`mask`)・`background_removal_model`・`model`・`priority`。答えは PNG そのもの)。`GET /v1/engines` に `background-removal` (`models`・`outputs`・`max_pixels`)。ai-worker のモード `birefnet` (ユニット `ai-birefnet`、設定 `INSTALL_AI_BIREFNET`)。セットアップが作る型 `app` のトークンの方針に `background-removal` が入る (**手で作ったトークンには入らない。管理画面で足す**)。
- `ai-contract`: `Family::BackgroundRemoval`・`ServiceKind::BackgroundRemoval` (`"background-removal"`、`ServiceKind::ALL` は 16)・`engine::{BackgroundRemovalModel, CutOutput}` が増えた。**`Family`・`ServiceKind` を `_` 無しで全部挙げる `match` は、取り込むとコンパイルが止まる。**
- `ai-router-client`: `remove_background`・`CutOutput`、`Engines` の `background_removal` (`BackgroundRemovalEngines`。前のルーターの答えには無く `None`)。
- **順番**: 古い `ai-router-client` は `capabilities` の知らない `kind` (`background-removal`) を読めないことがある。取り込む側 (RAG-System) を先に v0.10.0 に替えてから、AI-Router を入れ替える。

### v0.9.0 の変更 (v0.8.0 から)

読み上げのアクセントを呼び手が取得・編集できるようにした版です (#23。記録 [docs/AI/prs/tts-accent-editing-2026-11-30.md](docs/AI/prs/tts-accent-editing-2026-11-30.md)・[docs/AI/prs/tts-accent-client-2026-11-30.md](docs/AI/prs/tts-accent-client-2026-11-30.md)・[docs/AI/prs/release-v0-9-0-2026-11-30.md](docs/AI/prs/release-v0-9-0-2026-11-30.md))。

- AI-Router のサーバー (`tts-wrapper` の行だけ): `POST /v1/audio/accent-phrases` (文のアクセント句)・`POST /v1/audio/speech` の `accent_phrases` (直した句で読み上げる)・`GET /v1/audio/voices/{id}/icon`・`/portrait`・`/policy` (声の画像と利用規約)。`tts.voices[]` に `speaker`・`style`・`speaker_uuid`。読み上げの設定に `pre_phoneme_length`・`post_phoneme_length`。`422 invalid_kana` に誤りの位置 `error.problems`。ラッパーの `POST /kana` と `/raw/*` の 7 つの道を新しく呼ぶ (どれも任意。無ければその要求だけが `502`)。
- `ai-contract`: アクセント句の型 `accent::{AccentPhrase, Mora, ReadingWarning}` が増えた。`engine::Voice` に省略できる欄 `speaker`・`style`・`speaker_uuid` が増えた。**`Voice { id, name, lang }` と欄を全部書いて作るコードは、取り込むとコンパイルが止まる** (`Voice::plain(id, name, lang)` か `..` を使う)。
- `ai-router-client`: `accent_phrases`・`speech_of_accent_phrases`・`voice_icon`・`voice_portrait`・`voice_policy`。`SpeechRequest` に `pre_phoneme_length`・`post_phoneme_length` (`SpeechRequest::new` から作るコードはそのまま)。答えの読み書きは前後の版と合う (古いクライアントは `Voice` の新しい欄を読み飛ばす) ので、取り込みと AI-Router の入れ替えの順は問わない。
- 管理画面: 幅 900px を少し超えたところで、モデル・API ドキュメント・ログの画面が崩れていたのを直した。

### v0.8.0 の変更 (v0.7.1 から)

画像から PBR テクスチャ付きの 3D メッシュを作る TRELLIS.2 を足した版です (記録 [docs/AI/prs/trellis2-mesh-2026-11-30.md](docs/AI/prs/trellis2-mesh-2026-11-30.md)・[docs/AI/prs/release-v0-8-0-2026-11-30.md](docs/AI/prs/release-v0-8-0-2026-11-30.md))。

- `ai-contract`: `Family::Trellis2` (`"trellis2"`、種類 `mesh-gen`) が増えた。**`Family` を `_` 無しで全部挙げる `match` は、取り込むとコンパイルが止まる。**
- `ai-router-client`: `MeshEngines` に `trellis2` (`Trellis2Engines`。TRELLIS.2 の行が答えるときだけ) が増え、`Eq` を外した (`PartialEq` は残る)。答えの読み書きは前後どちらの版とも合う (古いクライアントは `trellis2` を読み飛ばし、新しいクライアントは前の答えの欠けを `None` と読む) ので、取り込みと AI-Router の入れ替えの順は問わない。
- AI-Router のサーバー: `POST /v1/jobs` の `kind: "mesh"` が `engine` (`triposr`・`trellis2`) を受ける。書かなければ `params` の欄で系統を決める。TRELLIS.2 の行は、エンジンの非同期のジョブを追い、段と進み具合を出し、GPU の順番をパイプラインごとの大きさで取る。
- ほか v0.7.1 から: トークンと GPU グループ・行・バンドルの一時的な無効、モデルの Thinking・画像入力・コンテキスト長の自動取得と保存、interactive が来たら batch を途中で止める、llama-swap の後ろの strata 行のアンロード、管理画面のトークンとベンチマークの表、セットアップの守り (Caddy を 127.0.0.1 で待つ・ai のユニットのサンドボックス・GPU の機器が変わらなければコンテナを止めない)。

### v0.7.1 の変更 (v0.7.0 から)

曲の長さを秒で止められるようにした版です (記録 [docs/AI/prs/music-duration-cap-2026-11-22.md](docs/AI/prs/music-duration-cap-2026-11-22.md)・[docs/AI/prs/release-v0-7-1-2026-11-22.md](docs/AI/prs/release-v0-7-1-2026-11-22.md))。

- `ai-contract`: `MusicLength::Capped` (`"capped"`) が増えた。歌詞と楽譜で長さが決まり、要求の `duration` (秒、任意) でそこで止める。**古い `ai-router-client` は `GET /v1/engines` の `"capped"` を読めない。取り込む側を先に v0.7.1 に替えてから、AI-Router と YuE2-V100 を入れ替える。**
- AI-Router のサーバー: `music` のジョブが `capped` のエンジンに `duration` を任意で渡す (5〜行の上限)。


### v0.7.0 の変更 (v0.6.0 から)

全二重の音声対話の版です (方針 [docs/AI/plan/done/dialogue-haru-2026-11-21.md](docs/AI/plan/done/dialogue-haru-2026-11-21.md)、記録は [docs/AI/prs/release-v0-7-0-2026-11-21.md](docs/AI/prs/release-v0-7-0-2026-11-21.md))。

- `ai-contract`: `ServiceKind::Dialogue`・`Family::HaruServer` が増えた。**古い `ai-router-client` は新しい種類 `dialogue` を含む `capabilities` を読めないことがある。取り込む側を先に v0.7.0 に替えてから、AI-Router を入れ替える。**
- AI-Router のサーバー: `GET /v1/dialogue` (WebSocket の中継)・haru-server の行・行の `max_session_seconds`・`GET /v1/engines` の `dialogue`・`app` の方針。
- `ai-router-client`: `RouterClient::dialogue` とメッセージの型。
- `@sskrc/ai-router-types`: `aiSettings` に新しい行・欄が増えた。
- `scripts/assets-dist.py`: `files` の行が束と同じ資産なら束のキャッシュを使う。
- **本物の haru-server では未確認** (模擬のバックエンドだけ)。

### v0.6.0 の変更 (v0.5.0 から)

ファイルを預からない版です (方針 [docs/AI/plan/done/router-holds-no-files-2026-11-20.md](docs/AI/plan/done/router-holds-no-files-2026-11-20.md) ほか、記録は [docs/AI/prs/](docs/AI/prs/))。互換の別名は置きません。**v0.5.0 の呼び手は、`/v1/files` を使っていれば壊れます。**

- **ファイルを預からない (破壊的)**: `/v1/files`・`response_format: "url"`・`file_id` で入力を渡す道・設定 `[files]` の `total_mb` と `files_per_owner`・方針の `files_bytes`・`files_ttl_seconds` が無い。`ai-router-client` から `upload_file` ほか (`files.rs`)・`Upload::Stored`・`GeneratedImage::Stored`・`ImageRequest::keep` が消えた。方針は `jobs` と `memo` の 2 つの真偽値になり (既定は両方 false)、`/v1/capabilities` の `token` に出る。覚えておく時間は `[files] memo_ttl_seconds` (既定 3600 秒)。
- **ジョブは 1 本の要求**: `POST /v1/jobs` は multipart で入力を受け、`multipart/mixed` で進み具合と成果物を同じ接続で返す。`kind: "image"` のジョブと進み具合の報告が増えた。
- **束は呼び手には 1 つのモデル**: 束 (bundle) は呼び手には 1 つのモデルに見え、Strata のアンロードと載っているモデルの調停が入った。
- **待ちの段**: 待ちの状態が `slot`・`queue`・`loading` に広がり、2 回目以降のステップとジョブにも出る。ほかのモデルが載っている GPU グループを避けて割り当てる。
- **音声のストリーミング**: `POST /v1/audio/speech` が tts-wrapper の `/tts/stream` でストリーミングできる。`ai-router-client` に `speech_stream`・`transcribe_stream` (SSE の文字起こし) が増えた。文字起こしの SSE は行と 1 つの出来事に上限を持つ。tts-wrapper の読み上げ設定 (`pitch`・`intonation`・`volume`・`kana`)・music-gen の録音入力・カバー・instrumental も中継する。
- **管理画面の作り直しと管理 API**: ダッシュボード・サーバーとモデルのチェック選択・3 手のウィザード・トークンのプリセットと記録・困っていることの表示・ベンチマーク・文書の画面。モデル一覧の取得・アンロード・ベンチマーク・活動・GPU・問題の判定の管理 API。
- **Demucs ほか**: separator に Demucs の複数ステムのモデルが増えた。
- `@sskrc/ai-router-types`: `aiSettings`・`arbiter` が今の形に変わった (`files_bytes` ほかが消える)。`exports` は v0.5.0 と同じ 4 行。
- **順番**: 取り込む側 (RAG-System) を先に v0.6.0 に替えてから、AI-Router を入れ替える。入れ替えでは `router.db` を作り直す (トークンは作り直し)・`router.toml` の `[files]` の `total_mb`・`files_per_owner` を消す。**実エンジンでの確認は v0.5.0 のときと同じく未**。

#### 埋め込みを常駐から外した (v0.6.0 に入った)

埋め込み (BGE-M3) を、ほかのモデルと同じ規則にしました (記録は [docs/AI/prs/](docs/AI/prs/) の `embedding-not-resident-*`、呼び手への影響は [docs/ai-router.md](docs/ai-router.md#埋め込みを常駐から外したこと-呼び手への影響))。

- 呼び方 (URL・トークン・`POST /v1/embeddings`・`capabilities`) は変わりません。`ai-contract`・`ai-router-client` の型も変わりません。
- アイドル (600 秒) のあとの最初の `/v1/embeddings` は、モデルを載せ直す分 (数秒) 遅れます。部屋が無いとき、埋め込みの窓も `204` になります。
- `@sskrc/ai-router-types` の `./arbiter` の `ModelSnapshot` から `resident` が消えます (管理画面が読む型)。
- **`[arbiter] embedding_mb` は消えました**。AI-Router の設定に残っていると起動しません。消してください。埋め込みサーバーの鍵 (設定 `LLAMA_CPP_EMBEDDING_SERVER_API_KEY`・行の `api_key`) もありません。ローカルの別の `/v1/embeddings` サーバー (素の `llama-server`・Ollama・TEI) は、行として使えません。

Release を作るとき: `pnpm install --frozen-lockfile` のあと `scripts/pack-packages.sh <空のディレクトリ>` が、型の tarball と crate の tarball と `SHA256SUMS` を作ります。タグを打って `gh release create vX.Y.Z <その中の全部>` で上げます。`v0.3.0` を切ったときの手順と確かめは [docs/AI/prs/ai-router-release-v0.3.0-2026-11-09.md](docs/AI/prs/ai-router-release-v0.3.0-2026-11-09.md) にあります。

## 作業記録

`docs/AI/` に調査・方針・修正内容を置きます (規約は [CLAUDE.md](CLAUDE.md))。分ける前の記録のうち、このリポジトリのコードのコメントが名指すものは、元のリポジトリからの写しとして `docs/AI/` に入っています。インストーラを持ってきた記録は [docs/AI/prs/installer-2026-11-07.md](docs/AI/prs/installer-2026-11-07.md) です。

## ライセンス

[MIT](LICENSE) です。モデルの重みや、AI-Router が呼び出すエンジンは含みません。それらのライセンスは、上の「ライセンスと規約」のとおり、運用者が確かめます。

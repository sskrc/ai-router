# 全二重の音声対話 (`GET /v1/dialogue`・`haru-server`) の AI-Router の分

方針と進みは [dialogue-haru-2026-11-21.md](../plan/done/dialogue-haru-2026-11-21.md)。2026-11-21。バックエンドの実装は `sskrc/haru-server`、RAG-System の側は `voice-call-dialogue-2026-11-21.md`。版は上げていない・Release は切っていない・`ai-router-dev` には触っていない。

## 変えたもの

- **契約** (`contract/src/ai_services.rs`、`deploy/ai-services.json`): `Family::HaruServer` (独自 API の系統に入る)・`ServiceKind::Dialogue` (`dialogue`。`ALL` は 15)。
- **行** (`core/src/config.rs`・`ai_backends.rs`): `AiEndpoint::max_session_seconds` (`session_seconds_limit()`: 既定 1,800、1〜14,400 に丸める)・`RowField::MaxSessionSeconds`。`haru-server` の行の欄は `license_note`・`max_parallel`・`max_session_seconds`。
- **バックエンドの client** (`core/src/ai_service_client/haru_server.rs`): `GET /health` (1 MiB まで・声は 64 個・1 つ 64 字までの文字・数字・`_-. `・空白)・`state` (`ready`→loaded、`busy`、`vram_bytes` は載っているときだけ)・`unload` (`POST /unload`、409 は失敗)・`open_dialogue` (TCP を自分で開き、`X-API-Key` を付けた握手。`http://` だけ。10 秒。1 メッセージ 64 KiB)。`own_api.rs` に登録 (巡回・VRAM の大きさ・GPU のグループの下ろしが系統で引く)。模擬は `mock_haru_server.rs`。
- **ルート** (`router/src/dialogue.rs`、`api.rs` で `GET /v1/dialogue`): upgrade → `start` を待つ (10 秒) → `Call::begin` (方針・同時の数・行) → 枠と GPU の順番 (`calls::engage_row_staged`: 枠と GPU の待ちを分けて `wait` の `slot`/`queue`/`loading` で呼び手に伝える。待つ間に呼び手が切れたら順番待ちから抜ける) → バックエンドを張り `start` をそのまま送る → 中継。会話の間 `Call` と `Engaged` を持ち、終わり方によらず落とす。`ready` から、行の `max_session_seconds` と無音 15 秒を見張る。`ready` の前の呼び手の枠は捨てる。エラーは取り決めの code (`invalid`・`not_allowed`・`busy`・`model_down`・`engine_failed`・`timeout`) に対応づける。
- **`calls.rs`**: `engage_row_noting` は `engage_row_staged` (枠の `Waiting::Slot` と GPU の `Waiting::Gpu` を分けて聞く) の上の薄い包みにした (ジョブ・ベンチマークの呼び出しは変えていない)。`Call::engage_staged` を足した。
- **`GET /v1/engines`**: `dialogue` (`rows`・`sample_rate`・`frame_samples`・`max_seconds`・`voices`・`default_voice`、`/health` から)。`capabilities` は系統の一覧が `ServiceKind::ALL` から出るので種類が増えるだけ。ベンチマークは `haru-server` を測らない (`HEAVY_SERVICES`・`not_measurable`)。
- **`app` の方針** (`setup/lib/ai-services.sh` の `ai_router_app_policy`): `dialogue` を許す (`index` は許さない)。すでにあるトークンは `apply-config` で当て直すまで変わらない。
- **クライアント** (`router/client/src/dialogue.rs`): `Control` (`start`・`wait`・`ready`・`text`・`error`・`end`)・`Start`/`Card`・`Event`・`WaitStage`・`EndReason`・定数 (`FRAME_BYTES` ほか)・`RouterClient::dialogue(&Start, &DialogueOptions) -> Result<Dialogue>`・`Dialogue::split() -> (DialogueSender, DialogueEvents)`。`DialogueEvents` は `Stream<Item = Result<Event>>`、`DialogueSender` は `audio`・`end`・`close`。`Engines::dialogue`。
- **管理画面**: 種類の表 (`haru-server`・音・`PhoneCall` のアイコン)・欄 `max_session_seconds`・方針の種類 `dialogue`・文言 (en/ja)・独自 API の系統の集合・ベンチマークの重い一覧。`apps/ai-types/src/aiSettings.generated.ts` は手で直した (`Family`・`RowField`・`AiEndpoint`・`AI_ENDPOINT_SERVICES`・`AI_SERVICE_TRAITS`)。
- **文書**: `docs/backends/haru-server.md` (実装依頼のプロンプト・模擬サーバー・確かめ方・欄・出どころ。管理画面の文書にも出る)・`backends/README.md`・`ai-service-protocols.md`・`api/reference.md` の 3.16・`api/glossary.md`・`api/admin-api.md`・`ai-router.md`・`connect-apps.md`。

## 決めたこと (指示との違い)

- **文書の名前は `backends/haru-server.md`** (指示は `dialogue.md`)。管理画面の文書は `docs/backends/<サービス名>.md` で引くので、サービス名と同じ綴りにした (`admin_docs` の試験が見張る)。
- **呼び手のクライアントの握手は、呼び手の `reqwest::Client` を使う** (`Response::upgrade`)。理由と制約は `dialogue.rs` の冒頭: HTTP/1.1 を強制し、呼び手のクライアントがリダイレクトを辿らず proxy を使わないのがそのまま効く。HTTP/2 だけのクライアントや upgrade を通さない proxy では使えない。
- **知らないトークンは upgrade の前の HTTP 401** (認証の層。失敗を数える)。取り決めの `unauthorized` は、バックエンドの upgrade の 401 を呼び手が `engine_failed` で受ける形で、呼び手の側の「トークン」は `Error::is_invalid_token()`。
- `MIN_SESSION_SECONDS` は 1 (試験で `time_limit` を 1 秒で確かめるため。運用者が 1 秒にする理由は無いが、害も無い)。
- 呼び手の側の中継の背圧: 呼び手への送りは 10 秒で諦める (遅い呼び手が両方向を止め続けない)。

- 中継の穴を 2 つ塞いだ (レビュー): (1) バックエンドを張っている間に呼び手の枠や ping が来ても切らない (捨てる。待ちの間と `ready` の前と同じ)、(2) バックエンドへの送り・閉じるには 10 秒の上限を付けた (読まなくなったバックエンドが、時計と呼び手の切断を止めて枠とモデルの利用を持ち続けない)。
- `haru-server.md` の `HARU_API_KEY`・ポート 8200 は例で、取り決めには無い (`sskrc/haru-server` の実装に合わせて直す)。
- `ready` の `max_seconds` はバックエンドのものがそのまま届く。行の上限の方が短いことがあるので、呼び手は `GET /v1/engines` の `dialogue.max_seconds` を見る。
- text は `type` だけでなく型の形 (`stage`・`reason` の値を含む) で読むので、知らない値をバックエンドが送ると `invalid` で終わる。ルーターは ping に答えるが、自分からは送らない。
- 管理画面は、ブラウザでは見ていない (vitest と tsc だけ)。

## 検証

- `cargo test -j2 --workspace --no-fail-fast`: すべて通った (router 487・core 402・client 16 ほか)。`dialogue` の試験 6 件 (往復と枠の返却・2 本目が `slot` で待つ・長さの違う枠と方針に無い種類と知らないトークン・`time_limit`・バックエンドが落ちる・`/v1/engines`) と、core の 4 件 (`/health`・鍵・往復・`https` は張らない)。`cargo clippy --workspace --all-targets -D warnings` は、この変更に出ないが、触っていない 2 か所 (`llm-wire/src/llm.rs`・`router/src/row_facts/tests.rs`) の古い警告で止まる。
- 管理画面: `vitest run` 22 ファイル 176 件・`tsc --noEmit`。`scripts/check-doc-links.py` は壊れたリンク 0。
- 本物の haru-server・GPU では見ていない (**未確認**)。

## 残り

Release v0.7.0 (版・タグ・資産)・`ai-router-dev` への導入・RAG-System が先に v0.7.0 を取り込むこと (古い `ai-router-client` は新しい `dialogue` を `capabilities` で読めないことがある)。

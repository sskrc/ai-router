# 全二重の音声対話 (Haru-4B) を AI-Router に足す: 方針と進み

2026-11-21。3 つのリポジトリで共通の取り決め (ブラウザ ⇄ RAG-System ⇄ AI-Router ⇄ haru-server の 3 区間で同じメッセージ) の、**AI-Router の分**。利用者の指示: 「Haru-4B を対話モード (チャットの音声会話・通話の画面) で使いたい。AI-Router に追加の設定と会話周りの実装、バックエンド用のリポジトリを非公開で作って push。この PC ではモデルを動かさない」。

- バックエンドは別の非公開リポジトリ `sskrc/haru-server` (上流 `higurashi-ai/Haru` のコミット `7fe6b7665f8bf035998f401f8cb779fbe53f2751`)。
- RAG-System の側は `voice-call-dialogue-2026-11-21.md` (向こうの `docs/AI`)。
- 実装の記録は [dialogue-haru-2026-11-21.md](../../prs/dialogue-haru-2026-11-21.md)。

## 決めたこと

- **種類と系統**: `ServiceKind::Dialogue` (`dialogue`)、`Family::HaruServer` (`haru-server`)。サービス名は系統と同じ綴り。独自 API の系統 (`X-API-Key`・私的アドレスだけ・`is_own_api_engine`)。バックエンドの文書の置き場は `docs/backends/haru-server.md` (指示は `dialogue.md` だったが、管理画面の文書の並びはサービス名のファイル名で引く (`admin_docs`) ので、サービス名に合わせた)。
- **行の欄**: `max_parallel` (同時の会話)・`max_session_seconds` (既定 1,800、1〜14,400)・`license_note`。
- **upgrade が先**。待ち (枠・GPU) の間に呼び手へ `wait` を送るには、接続が開いている必要があるため。トークンの検査のうち、知らないトークンは認証の層 (HTTP 401、失敗の数え上げが効く) が upgrade の前に断る。`dialogue` が方針に無いのは upgrade の後に `error` `not_allowed`。
- **中継は作り替えない**: 検めるのは長さ (6,400 バイト) と `type` の読めることだけで、送るのは受けた本文そのまま。
- **時計は `ready` から**: 会話の長さの上限と、呼び手の枠が 15 秒来ないことは、AI-Router 自身が持つ。`ready` を待つのは 5 分。
- **呼び手のクライアントの接続**: 呼び手の `reqwest::Client` の `Response::upgrade` (reqwest 0.12.28 にある) で張り、上に `tokio-tungstenite` の `WebSocketStream::from_raw_socket` を載せる。呼び手の「リダイレクトを辿らない・proxy を使わない」クライアントがそのまま効き、トークンは `RouterClient::request` (1 か所) だけが付ける。HTTP/1.1 を強制する。
- **バックエンドへの接続**: `core` が自分で TCP を開き、`tokio-tungstenite` の `client_async_with_config` で握手する (`connect_async` の proxy・リダイレクトは使わない)。`http://` の行だけ (TLS は話さない)。
- 測らない: ベンチマークは `haru-server` の行を測らない (`not_measurable`、名指しでも)。

## 進み

| # | 項目 | 状態 |
| --- | --- | --- |
| 1 | `ServiceKind::Dialogue`・`Family::HaruServer`・`deploy/ai-services.json`・契約の試験 | ✅ |
| 2 | 行の欄 (`RowField::MaxSessionSeconds`・`AiEndpoint::max_session_seconds`・`ai_backends` の線・正規化) | ✅ |
| 3 | `haru_server.rs` (`/health` の読み方・状態・下ろす・WebSocket の張り方) と `mock_haru_server.rs`、`own_api.rs` への登録 | ✅ |
| 4 | `GET /v1/dialogue` (`router/src/dialogue.rs`・`calls::engage_row_staged`)、試験 6 件 | ✅ |
| 5 | `GET /v1/engines` の `dialogue`・`capabilities` の種類・ベンチマークの除外・`app` の方針 (`ai_router_app_policy`) | ✅ |
| 6 | `ai-router-client`: メッセージの型・`RouterClient::dialogue` | ✅ |
| 7 | 管理画面 (種類の表・アイコン・欄・文言・方針の種類) と `aiSettings.generated.ts` | ✅ |
| 8 | 文書 (`backends/haru-server.md`・README・プロトコル・API・connect-apps・glossary) | ✅ |
| 9 | Release v0.7.0 を切る (版を上げる・タグ・資産) | ✅ |
| 10 | dev (`ai-router-dev`) に入れて、本物の haru-server (GPU の機械) で通す | ✅ 2026-11-21 ai-router-dev を v0.7.0 の木で入れ直し `apply-config` でトークンの方針を当て直した。`haru-server` の行 (`http://100.119.12.1:8999`・グループ V100・`max_session_seconds` 1800) を `PUT /admin/endpoints` で足し、27 行すべて up (ほかの行の鍵はそのまま)。RAG-System の demo の WebSocket から通話して、ready 1.1 秒・枠 45 に対して 46・モデルの文字が返った |
| 11 | RAG-System が v0.7.0 を取り込む (古い `ai-router-client` は新しい種類 `dialogue` を読めないことがある。先に取り込む側を替えてからサーバーを入れ替える) | ✅ 2026-11-21 RAG-System `76d8ff26` (`ai-router-v0-7-0-adoption-2026-11-21.md`)。dev と demo に載せてからサーバーを入れ替えた |

## 持ち越し

- `aiSettings.generated.ts` は、この repo に生成の試験が無いので、手で直した (形は ts-rs の出力に合わせた)。
- 本物の haru-server・Haru-4B では一度も動かしていない (模擬のバックエンドだけ)。

# AI-Router 用語集

AI-Router の API・設定・ログに出てくる語と、その意味の対応表です。管理画面は内部の語を利用者の言葉に言い換えるので、「画面では」の欄に画面の呼び名を置きます。API の語は呼び手との契約で、画面の言葉を変えても変わりません。

読む人: 人・AI エージェント。API の使い方は [quickstart-for-agents.md](quickstart-for-agents.md)・[reference.md](reference.md)。

## 画面の呼び名について

- 画面の用語は管理画面の作り直しの段 U1 が決めました。新旧の対応は `docs/AI/prs/admin-redesign-u1-2026-11-16.md` の「用語」にあり、実際の文言は `apps/ai-router-admin/src/locales/ja.json` (英語は `en.json`) です。この表の「画面では」は、その ja の言葉を写したものです。
- 言い換えの候補の出どころは `docs/AI/research/open/admin-ui-audit-2026-11-15.md` の §3.2 です。
- 「画面には出ない」は、画面がその語を言い換えもせず出さないことです。
- API・文書・エラー code・ヘッダの綴りは、画面の言葉が変わっても変えません。

## 1. 呼び手が書くもの (API の語)

| API の語 | 意味 | 画面では | 出てくる場所 |
| --- | --- | --- | --- |
| トークン (`air_…`) | 呼び手ごとの鍵。`Authorization: Bearer` か `x-api-key` で送る。保存されるのはハッシュだけで、作った直後の 1 度しか見えない | アクセストークン | 全部の道・`/admin/tokens` |
| 方針 (policy) | トークンごとの許可: 使えるモデルと系統・クラス・同時数・1 分の回数・ファイルの容量・公開 API の可否・管理の可否 | 利用ルール (トークンの編集画面) | `/admin/tokens`・`GET /v1/capabilities` の `token` |
| `app` | セットアップが作るトークンの型。アプリのサーバーが自分の仕事で呼ぶ。全 14 系統を許し、ファイルの容量がある | 画面には出ない (セットアップが作る、ふつうのアクセストークンとして並ぶ) | セットアップの `AI_ROUTER_APP_TOKENS` |
| `index` | 同じく型。インデックスの裏方のワーカー用。`llm`・`embedding`・`whisper`・`ocr`・`faces`・`clip` だけで、ファイルの容量なし | 画面には出ない (同上) | 同上 |
| 管理トークン (`admin`) | 方針に `admin: true` があるトークン。`/admin/*` を呼べる。アプリには付けない | 管理の権限 (利用ルールのチェック。一覧では「管理」の札) | [admin-api.md](admin-api.md) |
| 系統 (`services` / `kind`) | 仕事の種類。`llm`・`embedding`・`whisper` (文字起こし)・`ocr`・`faces`・`clip`・`tts` (読み上げ)・`separation` (音源の分離)・`upscale` (高解像度化)・`image-gen`・`video-gen`・`mesh-gen`・`music`・`search` の 14。トークンの方針が挙げた系統だけ呼べる | 使える機能 (「チャット (LLM)」「文字起こし」「画像の生成」など) | 方針の `services`・`/v1/capabilities` の `services[].kind` |
| 行 (row) | エンドポイントの表の 1 行。「ある種類のバックエンドの、ある URL の、(LLM なら) ある 1 モデル」。`id` を持つ。LLM は **1 行 = 1 モデル** | バックエンド (チャット用は 1 台のサーバーのカードに、モデルごとの行が並ぶ) | `/admin/endpoints`・`/v1/capabilities` の `rows[]` |
| 行の id | 行の識別子。チャットの `model`・窓の `work.row`・埋め込みの `model` に書く。無ければ種類・URL・モデルから決まる | バックエンドの id | 同上 |
| 束 (bundle) | 同じモデルを動かす複数の LLM の行を、1 つの名前にまとめたもの。呼び手は束の名前を `model` に書き、AI-Router が空いている行を選ぶ | モデルのまとめ | `/admin/bundles` (呼び手には 1 つのモデルに見える。`GET /v1/models`・`/v1/capabilities` の `rows[]` では行と同じ形) |
| モデル (`/v1/models` の項目) | 呼び手が `model` に書ける名前。どの束にも持たれていない LLM の行と、束 (見分ける欄は無い)。束が持つ行の名前は書けない | 使えるモデル | `GET /v1/models` |
| `external` | 公開 API (OpenAI・Anthropic・公開ホスト) の行か (束ならどれかが)。真なら、送った内容が運用者のネットワークの外へ出る。トークンの `external_providers` が必要 | 外部サービス (「外部サービスも使える」) | `/v1/models`・`/v1/capabilities` |
| 死活 (`state`) | `up` (答える)・`down` (落ちている)・`unknown` (まだ見ていない)・`unavailable` (使える行が無い)。15 秒ごとの巡回の結果。**モデルが載っているかとは別** | 状態: 稼働中・応答なし・未確認。モデルが載っているかは別に「GPU に載っている / 載っていない」 | 同上 |
| クラス (`interactive`・`user_job`・`batch`) | 要求の急ぎの度合い。順に高い。`interactive` は人が画面で待つ、`user_job` は人が頼んで待つジョブ、`batch` は裏の処理 (窓の下だけ) | 優先度: 対話・ユーザーの作業・バックグラウンド処理 (最高の優先度・指定がないときの優先度) | `X-AI-Priority`・`priority`・方針の `default_class`・`max_class` |
| `X-AI-Priority` | クラスを言う要求のヘッダ。OpenAI の形は `service_tier` (`flex`・`priority`) でも言える | 画面には出ない (優先度の指定の API の側) | [reference.md](reference.md#14-クラスと優先度) |
| 窓 (window) | 裏の処理 (`batch`) の呼び手が AI-Router に求める「今この分だけ送ってよい」という許可。窓の下でだけ `batch` の要求が通る。更新が止まる (60 秒) と消える | バックグラウンド処理の許可 | `POST /v1/windows`・`X-AI-Window`・エラー `window_required` ほか |
| `pending`・`oldest_age_seconds` | 窓を求める呼び手が言う需要: まだ送っていない件数と、一番古い 1 件が待った秒。やることの中身は送らない | 許可を待っているバックグラウンド処理・送信待ち n 件 | `/v1/windows` |
| `yield` | 窓の更新の答え。「急ぎの仕事が同じ GPU を待っている (`urgent`)・送るものが無くなった (`drained`)・別のモデルに替わる時間になった (`other_model`) ので、返してほしい」 | 別のモデルに場所を空ける依頼中・急ぎの要求に場所を空けている・送るものが無くなった | `/v1/windows/{id}/renew` |
| `max_in_flight` | 窓の下で同時に送ってよい数。トークンの `concurrency.batch` と行の `max_parallel` の小さい方 | 実行中 n / 上限 (ダッシュボードの許可の欄) | `/v1/windows` |
| ジョブ (job) | 数分かかる仕事を頼む仕組み。入力は仮置きのファイル、出力も仮置きのファイル。種類 (`kind`) は `separation`・`music`・`cover`・`upscale`・`video`・`mesh` | 画面には出ない (「ユーザーの作業」の優先度の例として出る) | `/v1/jobs` |
| 仮置きのファイル (files) | ジョブや AI サービスに頼むために一時的に預けるファイル。作ったトークンだけが読める。期限 (`files_ttl_seconds`) で消える | 一時ファイル | `/v1/files` |
| `file_id` | 預けたファイルの id (`file_…`)。ジョブの `input`・文字起こしや OCR の欄に書く | 画面には出ない | `/v1/files` ほか |
| 思考 (`thinking`)・深さ (`thinking_levels`) | モデルが答える前に考えるか (`toggle` 切れる・`always` 切れない・`none` 考えない)と、選べる深さ (`minimal`〜`max`) | 考える機能 (Thinking)・考える深さ (Effort) | `/v1/models` |
| 能力 (`images`・`tools`・`context_length`) | モデルが画像を読めるか・ツールを呼べるか・入力の長さの上限。無い欄は「分からない」 | 画像入力・一度に扱える長さ (コンテキスト長) | `/v1/models` |
| 拡張の見出し | AI-Router が足した `X-AI-End-User`・`X-AI-Wait-Events` (要求) と `X-AI-Class`・`X-AI-Ignored` (応答。`X-AI-Row` は埋め込みと AI サービスだけ) | 画面には出ない | [reference.md](reference.md#15-ヘッダ一覧) |
| `X-AI-End-User` | 1 つのトークンで多くの利用者を中継する呼び手が、利用者の名を言う。行の枠の順番を利用者ごとに回す | 画面には出ない | チャット |
| `error.code` | エラーの判断に使う値。文ではなく、`message` も同じ文字列 | 画面では、code ごとの説明の文に置き換える (知らない code は「予期しないエラー」。router の詳しい理由は文の下に添える) | [reference.md](reference.md#4-エラー-code-一覧) |
| capabilities | そのトークンで使えるものの答え (系統・行・束・上限) | 画面には出ない | `GET /v1/capabilities` |
| engines | エンジンが何をできるか (声・分離のモデル・曲の長さ・絵の大きさ・動画と 3D の取れる値) | 画面には出ない | `GET /v1/engines` |

## 2. 管理・運用の語

| API の語 | 意味 | 画面では | 出てくる場所 |
| --- | --- | --- | --- |
| エンドポイントの表 | 行の一覧全体。`router.db` に置く。管理画面と CLI が編集する | バックエンドの一覧 | `/admin/endpoints` |
| 種類 (`service`) | 行の種類。`ollama`・`openai`・`anthropic`・`strata`・`whisper`・`yomitoku`・`face`・`clip`・`kokoro`・`separator`・`image-gen`・`music-gen`・`yue2-turbo`・`tts-wrapper`・`triposr`・`hyperflow`・`embedding` の 17。**系統 (14) とは別の軸**: 種類がエンジンの名前で、系統が仕事の種類 | 種類 (「使える機能」とは別の軸) | 行の `service` |
| ファミリー (`family`) | 種類が話す約束 (プロトコル) の名前。画面には出ない | 画面には出ない | `deploy/ai-services.json` |
| グループ (`group`) | 同じ GPU (物理リソース) を共有する行の名札。グループの量と、載せるモデルの大きさが分かれば、予算に入るだけ同じグループに一緒に載る。分からなければ 1 つずつ載る | GPU | 行の `group`・`GET /admin/arbiter` |
| 順番待ち (アービター) | GPU の割り振りの係。どのグループにどのモデルを載せるか・下ろすか・窓を出すかを決める | ダッシュボードの「GPU」 | `GET /admin/arbiter` |
| 使用 (use) | モデルを呼んでいる間、アービターが持つ「使っている」の記録。使用のあるモデルは下ろされない | 使用中 (n 件)・待機中 (n 秒使われていません) | `/admin/arbiter` の `users` |
| 枠 (slot, `max_parallel`) | 1 つの行に同時に送れる数。埋まると要求は待つ (最大 32 件・600 秒) | 同時に処理できる数 | 行の `max_parallel`・エラー `queue_full`・`rows_busy` |
| 予算 | グループの GPU メモリから余白を引いた、モデルに使える量 | モデルが使用中のメモリ (使用量 / 上限) | `/admin/arbiter` の `budget` |
| 載せる・下ろす (load・unload) | モデルを GPU に置く・外す。使うときに載り、アイドルか別のモデルが部屋を要るときに下りる | GPU に載っている / 載っていない・アンロード | 行の死活の `loaded`・`POST /admin/endpoints/unload` (計画) |
| `router_mode` | `openai` 行の欄。真なら、その行は llama-server の router mode で、`POST /models/unload` で下ろせる行として扱う | モデルの入れ替えに対応 (llama-server のルーターモード) | 行の欄 |
| 巡回 | 15 秒ごとに、行のサーバーの死活とモデルの能力を調べる裏の処理。要求の中では調べない | 「AI-Router が確かめた時刻」(状態の確認) | `checked_at` |
| 仮置きの上限 (`files_bytes`・`files_ttl_seconds`) | トークンごとの、ファイルの容量 (バイト。0 は預けられない) と期限 (秒) | 利用ルールの「一時ファイル」 | 方針 |
| 外の API の許可 (`external_providers`) | 公開 API の行を使ってよいか | 外部サービス (利用ルール) | 方針 |
| ベンチマーク | 行 (モデル) ごとの速さの測定。GPU の順番待ちを通し、優先度は最低 | ベンチマーク | `POST`・`GET`・`DELETE /admin/benchmarks` ([admin-api.md](admin-api.md) の 6.3) |
| 約束 (protocol) | バックエンド (別の機械のエンジン) が AI-Router に対して話す API の取り決め | 画面には出ない (「別の機械の専用サーバーにつなぐ」などの説明に置き換えた) | [ai-service-protocols.md](../ai-service-protocols.md) |

## 3. 呼び手の側の語 (AI-Router の API ではないもの)

| 語 | 意味 |
| --- | --- |
| 用途の割り当て (`ai_assignments`) | 呼び手のアプリが持つ設定。用途 (チャット・キャプション・字幕の翻訳) ごとに、AI-Router の `/v1/models` の `id` を書く |
| ai-chat | AI-Router とは別のプロダクト (`sskrc/ai-chat`)。チャットのハーネス・ツール・ターン API を持ち、AI-Router を LLM の行き先の 1 つとして互換 API で呼ぶ |
| RAG-System | AI-Router を呼ぶアプリの 1 つ (ファイル共有と検索)。インデックスの裏方に `index` の型のトークンを使う |

## 4. 画面の言い換えの対応

§1・§2 の「画面では」は `docs/AI/prs/admin-redesign-u1-2026-11-16.md` の対応表と `ja.json` に合わせてあります。画面の中でも、使い方・API の「画面の言葉と API の名前」のページ (窓 ↔ バックグラウンド処理の許可 など 10 項目) が同じ対応を表にしています。画面の言葉を変えたときは、`ja.json`・`en.json`・この表を一緒に直します。

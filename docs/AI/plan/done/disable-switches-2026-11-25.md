# トークンと GPU グループ・行・バンドルを一時的に無効にする (2026-11-25)

実装の記録: [disable-switches-2026-11-25.md](../../prs/disable-switches-2026-11-25.md)

## 頼まれたこと

- API キー (アクセストークン) を、取り消さずに**一旦無効**にできるようにする。戻せる。
- GPU グループ・バックエンド (エンドポイントの表の行)・バンドルを、一時的に無効にできるようにする。
- バンドルの振り分け先の 1 つが無効なら、ほかの振り分け先で動かす。全部が無効、またはバンドルに入っていない行が無効なら、エラーにする。

## 読み方 (決めたこと)

- **「バックエンド」は表の行** (`AiEndpoint` の 1 行) と読む。バンドルの振り分け先が行なので。LLM の行だけでなく、文字起こし・OCR・埋め込みなどの行にも効く。
- **行が無効** = その行の id が無効、またはその行の `group` が無効。
- **すでに動いている呼び出しは切らない。** 無効は次の要求から効く (取り消したトークンと同じ)。
- **管理の操作は無効な行にも使える** (ベンチマーク・アンロード・モデルの一覧の取得・名前の付け替え)。無効は呼び手の要求を止めるもので、管理者が直すための操作は止めない。生存確認も続ける (戻したときに状態がすぐ分かる)。

## 決めたこと (形)

### 保存

- `tokens` に列 `disabled_at INTEGER` を足す (末尾)。無効のトークンは「生きている」まま: 名前を持ち続け、方針を変えられ、取り消せる。
- 新しい表 `disabled (kind, name)` (kind は `group`・`row`・`bundle`)。GPU グループは行の `group` の文字列でしかなく、表は `PUT /admin/endpoints` で行ごと置き換わるので、行の本体 (JSON) に旗を持たせると消える。`AiEndpoint`・`ModelBundle` (`ai-router-core`、rag-core の写し) の形は変えない。
- スキーマが替わるので、前の `router.db` は開くときに止まる (移行のコードは書かない。手で足す DDL を `docs/ai-router.md` に書く)。

### 名前が変わる・消えるとき

- 行の名前の付け替え (`endpoints::rename`) は、`disabled` の行の項目も一緒に付け替える。
- 表の置き換え (`endpoints::replace`)・バンドルの置き換え (`bundles::replace`) は、もう無い行・グループ・バンドルの項目を同じトランザクションで消す (同じ名前で作り直したものが、生まれつき無効にならないように)。
- GPU グループの名前の変更は、管理画面が表を `PUT` し直すことで行う。サーバーからは付け替えに見えないので、無効は引き継がない。画面は、無効のグループの名前を変えさせない (下書きの保存まで名前の対応を持ち回るより単純なため)。バンドルの名前の変更はすぐ保存されるので、画面が新しい名前を無効にし直す。

### 要求での効き方

| 要求 | 無効のとき |
| --- | --- |
| トークン | `401 invalid_token` (取り消し・誤りと同じ答え。ログの理由も同じ `refused_token`) |
| LLM の行を名指し (バンドルに入っていない) | `503 model_disabled` |
| バンドル | 無効な振り分け先を除いて選ぶ。バンドル自体が無効、または振り分け先が全部無効なら `503 model_disabled` |
| サービス (文字起こし・OCR など) を行の id で名指し | `503 model_disabled` |
| サービスを種類やモデル名で頼む (行を選ぶのはルーター) | 無効な行は候補から外す。候補が無効な行しか無ければ `503 model_disabled` |
| 埋め込み | 同上 |
| 高解像度化 (この機械の GPU グループで動く) | そのグループが無効なら `503 model_disabled` |
| ウィンドウを開く | 上と同じ |

- 方針で見えないものは、無効でも `404 model_not_found` のまま (無効かどうかを漏らさない)。
- `model_disabled` には `Retry-After` を付けない (`model_down` の 5 秒で呼び手が叩き続けないように)。
- `GET /v1/models`・`GET /v1/capabilities` は、無効なものを**消さずに `down` と言う** (呼び手の設定やメニューが揺れないように。`Availability`・`Reach` は `ai_router_client` の型で、RAG-System が読むので、値を足さない)。
- `GET /v1/engines` は無効な行を出さない。

### 管理の入口

- `PUT /admin/tokens/:id/disabled` `{"disabled": true|false}`。呼んでいるトークン自身は無効にできない (`409 own_token`、取り消しと同じ)。
- `GET /admin/disabled` → `{"groups": [...], "rows": [...], "bundles": [...]}`。
- `PUT /admin/disabled` `{"kind", "name", "disabled"}`。無効にするとき、無い名前は `404 not_found`。有効に戻すのは、無い名前でもよい (片付け)。
- CLI: `token disable|enable <id|name>`、`disable|enable group|row|bundle <name>`、`disabled list`。
- 管理画面: トークンの表に「無効にする / 有効にする」と「無効」の印。モデルのツリーの GPU グループ・モデル (行)・バンドルのペインに切り替え。ツリーに「無効」の印。

## 進捗

| # | 項目 | 状態 |
| --- | --- | --- |
| D1 | スキーマ (`tokens.disabled_at`・表 `disabled`) と `disabled.rs` (読み・切り替え・片付け)、`rename`・`replace` の追従 | ✅ |
| D2 | トークンの無効 (`tokens.rs`・`authenticate`・管理 API・CLI) | ✅ |
| D3 | 要求での効き方 (`models::resolve`・`listing`・`capabilities`・`calls::pick_row`・`begin_builtin`・`embeddings`・`engine_info`・`window_api`・`completion`・`dialogue`) | ✅ |
| D4 | 管理 API (`/admin/disabled`) と CLI (`disable`・`enable`・`disabled list`) | ✅ |
| D5 | 管理画面 (トークン・ツリーのペイン・無効のグループの名前の変更を止める・バンドルの名前の変更での引き継ぎ・ja/en) | ✅ |
| D6 | 文書 (`docs/ai-router.md`・`docs/api/`・`admin_docs`) と `prs/` | ✅ |

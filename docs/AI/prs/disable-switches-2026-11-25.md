# トークンと GPU グループ・行・バンドルを一時的に無効にする (2026-11-25)

方針: [disable-switches-2026-11-25.md](../plan/done/disable-switches-2026-11-25.md)

API キー (アクセストークン) を取り消さずに一旦無効にする切り替えと、GPU グループ・バックエンド (表の行)・バンドルを一時的に無効にする切り替えを足した。バンドルは無効な振り分け先を除いて動き、全部が無効なとき・バンドルに入っていない行が無効なときは `503 model_disabled` になる。

## 読み方

- 「バックエンド」は表の行 (`AiEndpoint` の 1 行) と読んだ。バンドルの振り分け先が行だから。LLM 以外の行 (OCR・文字起こし・埋め込みなど) にも効く。
- 行が無効 = 行の id か、行の `group` が無効。
- 効くのは次の要求から。動いている呼び出しは止めない。
- 管理の操作 (ベンチマーク・アンロード・モデル一覧の取得・名前の付け替え) と死活の巡回は、無効な行にも働く。

## 変えたこと

| 何 | どこ |
| --- | --- |
| スキーマ: `tokens.disabled_at` (末尾) と表 `disabled (kind, name)` | `router/src/schema.sql` |
| 無効の読み書き・行/グループ/束の判定 (`Disabled::row_off`・`llm_off`・`bundle_off`・`group_off`)、表・束の置き換えでの片付け、行の名前の付け替えでの付け替え | `router/src/disabled.rs` (新)、`endpoints.rs` (`replace`・`rename`)、`bundles.rs` (`replace`) |
| トークンの無効 (`set_disabled`・`set_disabled_of`)。`authenticate` は全部のハッシュを比べたあと、取り消したものと同じに無効のものを断る | `router/src/tokens.rs` |
| `models::resolve` が `Result<Target, Unresolved>` を返す (`NotFound`・`Disabled`)。方針で見えないものは無効でも `NotFound`。束は無効でない行だけを `members` に持つ (前のターンの行が無効なら `choose_member` はほかを選ぶ) | `router/src/models.rs` |
| `GET /v1/models`・`GET /v1/capabilities` は無効なものを消さずに `down` と言う (`Availability`・`Reach` は `ai_router_client` の型で、値を足さない) | `models.rs` (`listing`)、`capabilities.rs` |
| サービスの行の選び方: 無効な行を候補から外し、無効な行しか合わなければ `503 model_disabled`。行の id で名指しした行が無効なら、ほかの行の `model` がその名前でも、そちらへ回さずに `503 model_disabled` (行の id はモデルの名前から作るので、同じモデルの 2 行で起きうる) | `calls.rs` (`pick_row`・`load_rows`)、`embeddings.rs` (`pick`) |
| 高解像度化: この機械の GPU グループが無効なら `503 model_disabled`。`GET /v1/engines` は無効な行と、無効なグループの高解像度化を出さない | `calls.rs` (`begin_builtin`)、`engine_info.rs` |
| 窓: 無効な行・束には開けない。開いている窓の束の行が無効になったら `503 model_disabled` | `window_api.rs`、`completion.rs` |
| 対話 (WebSocket) は線の上の決まった code に合わせて `model_disabled` を `model_down` で言う | `dialogue.rs` (`told`) |
| 管理 API: `PUT /admin/tokens/{id}/disabled`、`GET`/`PUT /admin/disabled`。呼んでいるトークン自身は無効にできない (`409 own_token`) | `router/src/admin.rs` |
| CLI: `token disable|enable`、`disable|enable group|row|bundle`、`disabled list`。`token list` の状態に `disabled` | `router/src/cli.rs` |
| 管理画面: トークンの表に一時停止・再開のボタンと「無効」の印。モデルのツリーの GPU グループ・モデル・サーバー (モデル一覧の無い種類)・バンドルのペインに切り替え (すぐ書き込み、トーストで元に戻せる)、ツリーに「無効」の印。無効のグループは名前を変えさせない。無効のバンドルを名前を変えて保存したら、新しい名前を無効にし直す。`/admin/disabled` が無いルーターでは切り替えを出さない | `apps/ai-router-admin/src/` (`api/`・`screens/tokens/TokensScreen.tsx`・`screens/models/` の `ModelsScreen`・`ModelTree`・`useModelsData`・`panes/OffSwitch.tsx` (新)・各ペイン・`locales/`) |
| インストーラ: `ai_router_token_live` が `token list` の状態 `disabled` も生きているトークンと数える (無効のトークンは名前を持ったままなので、作り直そうとすると名前が重なって止まる) | `setup/host/65-tokens.sh` |
| 文書 | `docs/ai-router.md` (「一時的に無効にする」の節・CLI・`router.db` の形)、`docs/api/admin-api.md` (4.1)、`docs/api/reference.md` (`model_disabled`・`invalid_disabled`)、`docs/api/quickstart-for-agents.md` |

## 決めたこと

- **無効は行の外 (`disabled` の表) に持つ。** GPU グループは行の `group` の文字列でしかなく、`PUT /admin/endpoints` は表を丸ごと置き換えるので、行の本体に旗を持たせると消える。`AiEndpoint`・`ModelBundle` (`ai-router-core`、rag-core の写し) の形も変えずに済む。
- **`model_disabled` は 503 で `Retry-After` を付けない。** `model_down` の 5 秒で呼び手が叩き続けないように。404 にしないのは、名前は正しく、管理者が戻せば通るから。
- **一覧からは消さずに `down`。** 呼び手のメニューや設定が揺れないように。`state` に `disabled` を足すと、`ai_router_client` を使う古い呼び手 (RAG-System) が読めなくなる。
- **トークンの無効は `invalid_token`。** 取り消し・誤りと同じ答え (何が悪いかは管理者が見る、という今の決まりのまま)。
- **グループの名前の変更は無効を引き継がない。** 表の置き換えなのでサーバーからは付け替えに見えない。画面は無効のグループの名前を変えさせない。

## 確かめたこと

- `cargo test --workspace`: すべて通過 (router の lib は 508 件。足した試験: `disabled` 3・`tokens` 1・`cli` 1 と解析・`models` 1・`capabilities` 1・`completion` 1 (束の切り替わり・503・一覧の `down`・トークン)・`vision_api` 1 (サービスの行の切り替わり)・`embeddings` 1 (id で名指しした無効な行がモデル名の同じ別の行へ回らない。守りを外すと落ちることを確かめた)・`admin` 1 と権限の表)。
- 管理画面: `typecheck`・`lint`・`vitest` (183 件) が通過。
- 本物の `ai_router` (debug) とビルドした画面を headless Chrome で動かす一度きりの台本 (リポジトリには入れていない) で: トークンを無効にすると 401・戻すと 200、自分のトークンは断られて文が出る、グループを無効にするとツリーに印・名前の変更が止まる・束はほかのグループの行へ行く、もう一方の行も無効にすると束が `503 model_disabled`、トーストの「元に戻す」、束自体の無効と戻し、モデル一覧の無い種類のサーバーのペインに「グループごと無効」。全部通った。
- インストーラ: `python3 -m unittest discover -s scripts/tests` (29 件) が通過。`bash -n setup/host/65-tokens.sh` が通り、`awk` の判定を `live`・`disabled`・`revoked`・無い名前の 4 通りで確かめた。`scripts/check-shell.sh` は、この機械に `shellcheck` が無いので、作業用の場所に `shellcheck-py` を入れて流し、通った。
- 同じ台本を 390px 幅でも流し、トークンの表・グループ・モデル・バンドル・サーバーのペインが横にあふれない (`scrollWidth` が画面の幅以下) ことを確かめた。
- 管理の操作が無効な行にも働くことは、`admin` の試験でアンロードが `model_disabled` で断られないことを見る。ベンチマークは `Call::begin`・`pick_row`・`resolve` を通らない (読んで確かめた)。
- 手で足す DDL: 前の `schema.sql` で作ったファイルに `docs/ai-router.md` の 2 文を流すと、`Db::open` が今の形として開くことを、一時的な試験で確かめた (試験は残していない)。

## 運用者へ

- **スキーマが替わった。** 前の `router.db` は開くときに止まる。作り直すか、`docs/ai-router.md` の「`router.db` の形」の 2 文を流す (先に写しを取る)。dev・本番への配備はまだしていない。
- RAG-System の側で `model_disabled` を見分けたいなら、`ai_router_client::Error::Status` の `code` で見られる (型は変えていない)。

## dev (`ai-router-dev`) への配備 (2026-11-25)

対象は main の `8e2761a` (この記録の 2 つの commit と、key-follows-server-2026-11-25.md の修正を含む)。

- コンテナの中で、`setup/container/60-builds.sh` の dev の手順と同じに (ビルド用の利用者 `ai-dev-build`) `ai_router`・`ai_router_image` と管理画面をビルドし直した。`./ai-router-setup.sh --dev` は使っていない (readable-row-ids-2026-11-24.md の配備と同じ理由)。
- `router.db` (`/srv/ai-data/router/router.db`) を SQLite のバックアップ API でコンテナの `/root/router.db.before-disable-switches-2026-11-25` に写した。`ai-router` を止めて、`docs/ai-router.md` の 2 文 (`ALTER TABLE tokens ADD COLUMN disabled_at`・`CREATE TABLE disabled`) を流し、管理画面を差し替えて起動した。トークン 13・行 27・束 3 はそのまま。**作り直していない。**
- 起動のログにスキーマの食い違いは無く、`/healthz` は `{"status":"ok","version":"0.7.1"}`。`caddy`・`ai-router`・`ollama`・`ai-embedding` は active。
- 一時の管理トークン `check-20261125` とアプリのトークン `check-app-20261125` で確かめ、すぐ取り消した: `GET /admin/disabled` が空の一覧を返す。アプリのトークンは `PUT /admin/tokens/{id}/disabled` で 401 になり、戻すと 200。`token list` の状態の欄が読める。配った画面に切り替えの文がある。
- 行・グループ・束は、どれも無効にしていない (dev の表は変えていない)。

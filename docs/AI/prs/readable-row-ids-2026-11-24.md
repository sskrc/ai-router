# モデルの id を読める名前にする (2026-11-24)

調査: [readable-row-ids-2026-11-24.md](../research/open/readable-row-ids-2026-11-24.md)。方針: [readable-row-ids-2026-11-24.md](../plan/open/readable-row-ids-2026-11-24.md) (N1〜N5。N6 の dev の行の付け替えは残り)。

利用者の指摘「AI のモデル ID が UUID みたいになってる」への対応。行の id は API でのモデルの名前 (`GET /v1/models` の `id`) なのに、管理画面が新しい行に `randomUUID()` を付けていた。

## 変えたこと

### ルーター (N1)

- `POST /admin/endpoints/rename {from, to}` を足した (`router/src/admin.rs` の `rename_endpoint`、`router/src/endpoints.rs` の `rename`)。1 つのトランザクションで、行 (列 `id` と本文の `id`)・束の `members`・トークンの方針の `models` (取り消したものも)・ベンチマークの結果 (`row_id` と本文) の id を替える。鍵は行の本文に入っているので、そのまま残る。
- 名前は `[A-Za-z0-9._:-]` の 1〜64 字 (`is_usable_id`)。`/` は `GET /v1/models/{id}` に入らないので断る。誤りは `400 invalid_id`・`404 not_found`・`409 id_taken` (ほかの行か束の名前)。同じ名前なら何もしない。答えは `GET /admin/endpoints` と同じ形。
- 新しい名前の下に残っていたベンチマークの結果 (消えた行のもの、または元に戻す前のもの) は先に消す (主キーが重なると `500` になるため)。
- 表の `PUT` での付け替えは今までどおり「行を消して足す」扱いのまま (鍵が残らず、束から抜ける)。だから付け替えは別の口にした。
- メモリだけのもの (死活・行の事実・枠・`ModelCatalog` の記録) は触らない。次の巡回 (15 秒) で新しい id で作り直される。それまでの間、管理画面の状態が「未確認」に見えることがある。
- `derive_row_id` (id の無い TOML の行) は変えていない (変えると全部の名前が黙って変わる。`ai-router-core` は RAG-System の写しでもある)。

### 管理画面 (N2・N3)

- 新しい行の id をモデルの名前から作る (`serverModel.ts` の `idOf`・`idMaker`・`takenIds`)。LLM の行は `model`、ほかの行は種類 (`whisper` など)。`[A-Za-z0-9._:-]` 以外の並びは `-` 1 つ (`Qwen/Qwen3-8B` → `Qwen-Qwen3-8B`)。保存済みの行・下書きの行・束の名前・同じ回に足す行と重なれば `<名前>-<GPU グループ>`、さらに `-2`、`-3`…。モデルを足すウィザード (`AddModelWizard.tsx`) と、サーバーのモデルのチェック (`ServerModels.tsx`) の両方。
- モデルの枠 (`ModelPane`) と、モデル一覧の無い種類のサーバーの枠 (`ServerPane`) に「API での名前」の欄を足した (`panes/ApiNameField.tsx`)。保存済みの行だけに出る。下書きに保存していない変更があると押せない (先に保存)。束に入っている行は「API では束の名前で呼ばれる」と書く。付け替えのあとは木の選択が新しい id を追い、下書きの行の id も替える (`renameInRows`。古い id のまま保存すると、行を消して足すことになり鍵と束が落ちる)。トーストの「元に戻す」は名前を戻す付け替えを送り、下書きも戻す。
- `api/client.ts` の `renameEndpoint`、`api/routes.ts` の道、誤りの文 (`invalid_id`・`id_taken`)、ja・en の文。

### 文書

- `docs/api/admin-api.md` §3 に `rename` の行と「行の id は API でのモデルの名前」の項。
- `docs/ai-router.md` の `endpoints import` の節に同じことを 1 行。

## 試験

- `endpoints::tests::a_rename_moves_the_row_and_what_names_it`: 行・束・方針 (`"*"` は替えない)・ベンチマークが替わり、鍵が残る。同じ名前・無い行・重なり (行・束)・使えない文字は、何も変えずに断る。
- `admin::tests::a_renamed_row_is_called_by_its_new_name`: 付け替えのあと、行を名指ししていたトークンの `/v1/models` に新しい名前が出て、古い名前は `404`。答えに鍵が出ない。`only_an_admin_token_gets_in` に道を足した。
- 画面: `serverModel.test.ts` (名前の作り方・重なり・64 字)、`panes.test.tsx` (欄が出る条件・束の文・保存前は押せない)、`contract.test.ts` (道がルーターと揃う)。
- `cargo test -p ai-router` 497 件・clippy 警告 0・`tsc`・eslint・vitest 183 件が通った。

## dev で確かめたこと (N5)

- 利用者の了承を得て、`ai-router-dev` の中で、`setup/container/60-builds.sh` の dev の手順と同じに (ビルド用の利用者 `ai-dev-build` で) `ai_router`・`ai_router_image` と管理画面をビルドし直し、`ai-router` を再起動した。`./ai-router-setup.sh --dev` は使っていない (dev の設定ファイル `ai-router-dev.toml` が作業ツリーに無く、流すと雛形から作り直すため)。先に `router.db` をコンテナの `/root/router.db.before-rename-2026-11-24` に写した。
- 確認用の管理トークンを CLI で作り、終わって取り消した。束 `Gemma4-E4B` の中の行 (`9edb4c73-…`。束の中の行は外から名前で呼べない) を `gemma4-e4b-v100-check` に付け替えて `200`。束の `members` が新しい名前を指し、答えの鍵は `""` (残っている)。束の名前 `Gemma4-12B` へは `409 id_taken`、`a/b` へは `400 invalid_id`。元の名前に戻して `200`、`members` も元どおり。
- 配った管理画面の束に「API での名前」の欄がある。画面からの操作 (選択が追う・元に戻す) は、まだ見ていない。

## まだのこと

- dev の表には UUID の行が 18 本ある。`GET /v1/models` に UUID で出ているのは、束に入っていない LLM の行 6 本。AI サービスの行 5 本 (music-gen・hyperflow・image-gen・tts-wrapper・triposr) は、それぞれの API の `model` に書く名前が UUID。付け替えると、RAG-System などが保存したモデルの名前が変わるので、付け替えるかは利用者が決める (N6)。

# モデルの id (API での名前) が UUID になっている (2026-11-24)

利用者の指摘: 「AI のモデル ID が UUID みたいになってる」。どこで UUID が付き、どこで使われているかの調査。直し方は [readable-row-ids-2026-11-24.md](../../plan/open/readable-row-ids-2026-11-24.md) (方針)。

## 1. UUID を付けているのは管理画面

- 行の `id` を付けるのは管理画面だけ。モデルを足すウィザード (`apps/ai-router-admin/src/screens/models/AddModelWizard.tsx` の `add`) と、サーバーのモデルのチェック (`screens/endpoints/editor/ServerModels.tsx` → `applySelection`) が、`randomUUID()` (`utils/randomId.ts`) を `id` にする。LLM の行は `newServerRows`・`modelRow` (`serverModel.ts`) が `newId()` を呼ぶ。
- ルーター (`core/src/config.rs` の `derive_row_id`) は、id の無い行 (TOML・`endpoints import` の JSON) にだけ `sha256(service|url|model)` の先頭 12 桁を付ける。これも読める名前ではない。
- 画面に id を書き換える欄は無い。行の id は、作ったときから変わらない。
- この UUID の付け方は、RAG-System の時代の `llm-model-rows-2026-09-20.md` (段 4「行追加と LLM 行への切替で `id` を `randomUUID()` で採番」) から来ている。そのときの id は「切替と保存用の識別子」で、利用者に見せるのは `label` だった。

## 2. 今の id は、公開の API のモデルの名前

AI-Router では、行の id がそのまま**呼び手が書くモデルの名前**になっている。

- `GET /v1/models` の `id` は、行の id か束の名前 (`router/src/models.rs` の `listing`)。要求の `model` も同じ名前で引く (`resolve`)。`GET /v1/models/{id}` は id を道の 1 節に置く。
- 文字起こし・読み上げ・画像などの AI サービスの `model` も行の id (`docs/ai-router.md` の「行」の節)。
- Claude Code に向けるときの `ANTHROPIC_MODEL` も、この id (`docs/ai-router.md` 451 行)。

だから UI で足した行は、`c6b2d5d7-3012-4303-b2fe-990ba28c62e0` のような名前で外に出る。

## 3. id を持っているもの

| 持ち主 | 何を持つか | 置き場 |
| --- | --- | --- |
| 行の表 | 行の `id` (列 `id` と本文 JSON の `id` の両方) | `router.db` の `endpoints` |
| 束 | `members` (行の id の列) | `bundles` |
| トークン | 方針の `models` (行の id・束の名前。`"*"` は全部) | `tokens.policy` (JSON) |
| ベンチマーク | 結果 (行ごと) | `benchmarks.row_id` |
| 鍵 | 保存の時に `api_key: ""` で送り返された鍵は、**同じ id で同じ URL の行**にだけ残す (`admin.rs` の `keep_keys`) | 行の本文 |
| (持たない) | `memos` は呼び手 (トークン) ごとの記憶、`size_book` (`model-sizes.json`) はモデルの鍵 (グループ・種類・モデル) で引く。どちらも行の id を持たない | - |
| メモリだけのもの | 死活・行の事実 (`row_facts`)・枠 (`llm_slots`)・思考を断られた記録 (`ModelCatalog`)・窓・動き (`activity`) | 再起動か次の巡回で作り直す |
| 呼び手 | RAG-System などは `GET /v1/models` の `id` をそのまま保存する (`docs/ai-router.md` 1028 行) | 呼び手の側 |

画面は、行を表 1 枚の `PUT /admin/endpoints` で保存し、行の同一性を id で見ている (消えた行の判定 `removedRows`・鍵の判定 `serversNeedingKey`・木のサーバーの鍵 `serversOf` の `key`)。だから、下書きの中で id を書き換えて表ごと保存すると、「古い行を消して新しい行を足した」になり、保存済みの鍵が落ち、束から行が抜ける (`bundles_losing_rows`)。

## 4. 行の id の文字

- ルーターは行の id の文字を検査していない (`trimmed` だけ)。重なりは断る (束の名前とも同じ名前の空間。`check_model_bundles`)。
- 一方で、`allowed_models` の名前は `[A-Za-z0-9_.-]`・長さの上限つき (`config.rs` 201 行)。
- モデルの名前には `/` (`Qwen/Qwen3-8B`、OpenRouter の `org/model`) や `:` (`gemma4:e4b`) が入る。`/` は `GET /v1/models/{id}` の道に入らない。

## 5. dev の実物 (2026-11-24、読み取りだけ)

`ai-router-dev` の `/srv/ai-data/router/router.db` を読み取りで開いた。

- 行 26 本のうち、TOML から来た 8 本 (whisper・yomitoku・face・clip・kokoro・separator・embedding・haru-server) は 12 桁の id、管理画面で足した 18 本は UUID。
- UUID の行のうち、束 (`Gemma4-12B`・`Gemma4-E4B`・`LFM3`) に入っている 7 本は外に名前が出ない。外に UUID で出ているのは、束に入っていない LLM の行 6 本 (strata 2・`qwen3.8-27b`・`jevk5-4b`・`gemma-4-26b`・`bonsai-2-27b`) と、AI サービスの行 5 本 (music-gen・hyperflow・image-gen・tts-wrapper・triposr)。
- トークンの方針の `models` は全部 `"*"` か空 (管理のトークン)。行の id を名指す方針は無い。
- 行の `label` には読める名前 (`Gemma4-26B` など) が既にある。

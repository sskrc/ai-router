# 下ろし方のあるモデルを全部下ろせるようにする (2026-11-30)

調査は [unload-every-model-2026-11-30.md](../../research/done/unload-every-model-2026-11-30.md)。修正は [unload-every-model-2026-11-30.md](../../prs/unload-every-model-2026-11-30.md)。

## 決めたこと

- 自動 (他のモデルのために下ろす) と手 (管理画面の「アンロード」) の両方を直す。
- 独自 API のエンジンの「載っている」は、`/api/ai/status` のサービスと同じ扱いにする (巡回が表に入れ、外す)。TRELLIS.2 は表のモデルがパイプラインごとで、どれが載っているかをエンジンが言わないので、今のまま (外すだけ)。
- 手で下ろすときも、使っているモデルは下ろさない (TRELLIS.2 はどのパイプラインでも)。頼んだあとにエンジンの状態を読み直し、「まだ載っている」と言うときは表に残す。
- YuE2-Turbo は下ろす道が上流に無いので、下ろせないまま。画面にボタンを出さない (`/admin/gpus` の `unloadable`)。
- 対話の最中の Haru を他のモデルのために切ることはしない (会話を途中で切るのは別の判断)。

## 進み

| # | 項目 | 状態 |
| --- | --- | --- |
| 1 | `vram.rs`: 独自 API のエンジン (TRELLIS.2 を除く) の `loaded` を `observe_loaded`/`forget_unloaded` に渡す。試験 `another_model_of_the_group_unloads_the_haru_the_round_found` | ✅ |
| 2 | `gpu_group.rs`: `unload_service_reporting` (結果を返す) を足し、`unload_service` は失敗をログに出す | ✅ |
| 3 | `admin.rs`: `POST /admin/endpoints/unload` が LLM でない行を下ろす (`unload_service_row`)。試験 `a_service_row_is_unloaded_in_its_own_words_and_the_table_follows` | ✅ |
| 4 | `admin.rs`: `/admin/gpus` がサービスの行をグループとサービスで引き、`unloadable` を言う | ✅ |
| 5 | 管理画面: `unloadable` が `false` のモデルに「アンロード」を出さない (古いルーターは言わないので出す)。試験 | ✅ |
| 6 | 文書: `admin-api.md` §5.1・§6.2・`glossary.md`・`backends/haru-server.md` | ✅ |

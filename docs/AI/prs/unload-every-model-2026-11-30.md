# 下ろし方のあるモデルを全部下ろせるようにする (Haru・YuE2)

調査は [unload-every-model-2026-11-30.md](../research/done/unload-every-model-2026-11-30.md)、方針と進みは [unload-every-model-2026-11-30.md](../plan/done/unload-every-model-2026-11-30.md)。2026-11-30。版は上げていない・Release は切っていない・`ai-router-dev` には入れていない。

## 変えたもの

- **VRAM の巡回** (`router/src/vram.rs`): 独自 API のエンジン (haru-server・TripoSR・HyperFlow・`tts-wrapper`) が言う `loaded` を、`/api/ai/status` のサービスと同じく表に伝える (`true` なら使われていないモデルとして入れ、`false` なら外す。答えない・言わないときは変えない)。TRELLIS.2 は今のまま (外すだけ)。これで、ルーターが始まる前から載っていた Haru や、断られた下ろす要求のあとも載ったままの Haru が、次に同じグループの他のモデルが使われるときに下ろされる。
- **下ろす要求** (`core/src/gpu_group.rs`): `unload_service_reporting` (結果と「道が無い」を返す) を足した。アービターの `unload_service` は、失敗をログ (`warn`、行の id とサービス) に出すようになった。
- **手で下ろす** (`router/src/admin.rs` の `POST /admin/endpoints/unload`): LLM でない行も下ろす (`unload_service_row`)。同じグループ・同じサービスの行の URL ごとに 1 回頼み、そのモデル (TRELLIS.2 はどのパイプラインでも) を使う処理があれば下ろさない。頼んだあと状態を読み直し、まだ載っていれば `released: false`。断られた・応えないときは短い理由を返し、エンジンの言葉はログにだけ。YuE2-Turbo は「仕組みが無い」、ホストの API は「こちらの GPU にモデルを持たない」と言う。
- **`GET /admin/gpus`**: サービスの行をグループとサービスで引く (TRELLIS.2 のパイプラインのモデルも行に結ぶ)。各モデルに `unloadable` (下ろし方があるか) を足した。
- **管理画面** (`apps/ai-router-admin`): 「状態」の GPU の「アンロード」は `unloadable` が `false` のモデルに出さない (拡大の `upscaler`・YuE2-Turbo など。言わない古いルーターでは今までどおり出す)。
- **文書**: `docs/api/admin-api.md` §5.1・§6.2 (前から「AI サービスなど」と書いてあったのに実装が断っていた)・`docs/api/glossary.md`・`docs/backends/haru-server.md` の「状態と下ろす」。

## 決めたこと

- 対話の最中の Haru は、今までどおり下ろさない (使っているモデルは下ろさない決まり)。会話を他のモデルのために途中で切ることはしていない。
- YuE2-Turbo (`yue2-turbo`) は上流に下ろす道が無いので、下ろせないまま。dev の「YuE2」は `music-gen` の行 (YuE2-V100) で、こちらは `POST /api/ai/unload` で下りる。
- `tts-wrapper` も巡回が表に入れるようになった。ラッパーは `POST /unload` で止めたエンジンを、次の `/tts` まで起こし直さない (`tts-wrapper.md`) ので、巡回が入れ直し続けることはない。
- 調べる途中で、dev の YuE2-V100 に `POST /api/ai/unload` を 1 回、haru-server に `POST /unload` を 1 回送った (どちらも誰も使っていなかった。`200`)。YuE2-V100 は `loaded: false` になった。

## 検証

- `cargo test -j4 --workspace --no-fail-fast`: すべて通った (router 544・core 436 ほか)。足した試験: `vram::tests::another_model_of_the_group_unloads_the_haru_the_round_found` (巡回が見つけた Haru を、他のモデルが `POST /unload` で下ろす・自分で下りた Haru は表から外れる)・`admin::tests::a_service_row_is_unloaded_in_its_own_words_and_the_table_follows` (Haru は `X-API-Key` で下りる・使用中・`409`・「はい」と言って載ったまま・`music-gen`・YuE2-Turbo・`unloadable`)。`cargo clippy` は変えたファイルに警告なし。
- 管理画面: `vitest run` 24 ファイル 193 件・`tsc --noEmit`。
- 本物の GPU で、他のモデルのために Haru が下りるところは見ていない (**未確認**)。`ai-router-dev` に入れたあとに見る。

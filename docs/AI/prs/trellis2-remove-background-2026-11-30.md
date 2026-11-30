# TRELLIS.2 の `remove_background` の確かめと、TRELLIS.2 の文書の抜け

2026-11-30。調査は [trellis2-remove-background-2026-11-30.md](../research/done/trellis2-remove-background-2026-11-30.md)。版は上げていない・Release は切っていない。`ai-router-dev` には 2026-11-30 20:44 (JST) に `d7d363f` で入れた (`ai_router`・`ai_router_image` をビルドし直し、`ai-router` を再起動。`/healthz` は `{"status":"ok","version":"0.9.0"}`。[dev-redeploy-rule-2026-11-30.md](dev-redeploy-rule-2026-11-30.md))。

## 分かったこと

`remove_background` は、ルーターの側では呼び手の値のまま (無ければ `true`) JSON の真偽値でエンジンの `POST /api/jobs` に届いている。前からの試験 (`mesh_trellis2_tests`) が `false` と既定の `true` を見ていた。本物のエンジンでは見ていない (`trellis2-mesh-2026-11-30.md` の T7)。

## 変えたもの

- **画像の子** (`router/src/bin/ai_router_image.rs` の `copy --format png`): alpha がどこも不透明なら付けず、8 ビット RGB で書く。エンジンが「RGBA なら切り抜き済み」と読むと、`remove_background: true` の背景除去が飛ばされるため。中身の無い alpha なので失うものは無い (`prepare` は前から同じ扱い)。TRELLIS.2 と、TripoSR の背景を除くときの道に効く。試験: `image_helper::a_copy_as_a_png_keeps_the_alpha_or_lays_it_on_a_grey` に、RGBA8・LumaA8・RGBA16 のどこも不透明な画像が RGB になること、1 画素でも 254 があれば alpha が残ることを足した (直す前は落ちることを確かめた)。
- **`docs/backends/trellis2.md`**: `remove_background` の意味 (エンジンの #22 の表)、どこも不透明な alpha を送らないこと、真偽値の欄に文字列は通らないこと、`remove_background` だけのジョブは `triposr` の行へ行きうること (TRELLIS.2 の扱いが要るなら `engine: "trellis2"`)、呼び手の `POST /v1/jobs` の例と流れの形を足した。
- **ずれ**: 「別の機械のエンジン」の列に `trellis2` を足した (`docs/ai-router.md` の節の見出しと本文・`docs/api/reference.md`・`docs/connect-apps.md`・`docs/ai-features.md`)。見出しが変わったので、アンカー `#別の機械のエンジン-tts-wrappertriposrhyperflow` を `…triposrtrellis2hyperflow` に付け替えた (`docs/AI/` の外の 10 ファイル)。`reference.md` の要求の欄 `engine` に、`mesh` の系統を書いた。`docs/api/glossary.md` の種類を 19 (`haru-server` を足す)、系統を 15 に直した。
- `router/src/mesh_job.rs` のモジュールの説明・`docs/ai-router.md` の TripoSR の画像の段落・`docs/backends/triposr.md`・`docs/ai-service-protocols.md` の `triposr` の節に、どこも不透明な alpha のことを書いた (後の追いのコミット)。

## 検証

- `cargo test -j4 --workspace --no-fail-fast`: すべて通った (router 544・core 436・image_helper 9 ほか)。`cargo clippy --workspace --all-targets`: 警告なし。
- `python3 scripts/check-doc-links.py`: 壊れたリンク 0。
- 本物の TRELLIS.2 のエンジンには当てていない (**未確認**)。

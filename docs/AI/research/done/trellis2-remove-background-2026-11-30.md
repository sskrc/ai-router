# TRELLIS.2 で `remove_background` がエンジンまで正しく届くか・TRELLIS.2 の API 文書は揃っているか (2026-11-30)

利用者の問い: 「TRELLIS.2 において `remove_background` パラメータを正しく転送できているのか」「TRELLIS.2 用の API ドキュメントが整っているか」。対象は `1fd51b1` の時点。方針・実装の元は `trellis2-mesh-2026-11-30.md` (sskrc/ai-router#22)。出た直しは同じ日に全部入れた ([prs/trellis2-remove-background-2026-11-30.md](../../prs/trellis2-remove-background-2026-11-30.md))。

## 1. `remove_background` の道筋

| 段 | 場所 | 様子 |
| --- | --- | --- |
| 呼び手の `spec` | `job_api::create` | `engine: "trellis2"` か行の名指しで `trellis2` の行に決まる。どちらも無ければ `mesh_job::family_of_params` で決まる (下の 3) |
| `params` の読み | `mesh_job::trellis2_ask_from` (`Trellis2Params`、`deny_unknown_fields`) | `Option<bool>`。無ければ `true` (エンジンの既定と同じ)。`"false"` などの文字列は `400 invalid_params` |
| エンジンへの本体 | `trellis2::MeshJobRequest::body` | `"remove_background": <bool>` を JSON の真偽値でそのまま送る。ほかの欄と一緒に毎回全部送る |
| 画像 | `mesh_job::run_trellis2` → `Upscaler::copy_png(…, None, …)` | `remove_background` に関わらず灰を敷かない (`--matte` 無し)。alpha は保つ |
| 試験 | `mesh_trellis2_tests::a_trellis2_mesh_is_made_from_the_childs_picture_with_its_transparency` | `false` を送ればエンジンに `false`、書かなければ `true` が届くこと、子に `--matte` を渡さないことを、偽のエンジンが受けた本体で見ている |

**結論: ルーターの側は、呼び手の値をそのままエンジンへ送っている。** 試験で確かめられている。本物のエンジンで値どおりに効くかは見ていない (方針の T7。エンジンの URL がまだ無い)。

## 2. 見つかった危うさ: どこも不透明な alpha

エンジンの仕様 (#22 の表) は `remove_background: true` を「**透明が無ければ** BiRefNet」と言う。一方、子の `copy --format png` は、alpha の**チャンネルがあれば**、中身がどこも 255 でも RGBA のまま書いていた (スクリーンショット・書き出しの PNG に多い)。

- エンジンが「alpha の値に 255 未満があるか」を見るなら、問題は無い。
- エンジンが「RGBA かどうか」だけを見るなら、この画像は「切り抜き済み」と読まれ、`remove_background: true` でも背景が除かれず、四角全体が物体になる。

エンジン (#22 の作者の自作のサーバー) のソースは手元に無く、どちらかは分からない (この調査では、元の TRELLIS・TRELLIS.2 の前処理のソースも読んでいない)。中身の無い alpha を落としても失うものは無い (`prepare` は前から、どこも不透明な alpha を「無い」と扱っている) ので、子の `copy` で落とすことにした (TripoSR の行の、背景を除くときの道も同じ子を通る)。

## 3. `remove_background` だけでは TRELLIS.2 に決まらない

`remove_background`・`foreground_ratio`・`format` は TripoSR と TRELLIS.2 の共通の欄なので、`engine` も行も書かず `params` がこれだけのジョブは、`triposr` の行が表にあればそちらへ行くことがある (設計どおり。`trellis2-mesh-2026-11-30.md` の問い 1)。そのとき `remove_background: false` は灰色に合成される (TripoSR の扱い。#22 の「3. 既定値が不利」の形)。同じ TRELLIS.2 のエンジンを互換の道で `triposr` の行としても登録しているときも同じ。直しは要らないが、文書に書いていなかった → `docs/backends/trellis2.md` に書いた。

## 4. TRELLIS.2 の API 文書

| 文書 | 様子 (`1fd51b1`) |
| --- | --- |
| `docs/backends/trellis2.md` | エンジンの仕様 (実装依頼のプロンプト・道・時間切れ・状態・GPU の順番・`params` の表・流れ・エラー・上限) は揃っている。**足りなかったもの**: `remove_background` の意味 (表は「真偽値」だけ)、上の 3 の注意、呼び手の要求の例 |
| `docs/api/reference.md` | `GET /v1/engines` の `mesh-gen.trellis2` (177 行)、`kind: "mesh"` の `params` (469 行)、`out_of_memory` の案内、`invalid_engine` はある。**ずれ**: 474 行の「別の機械のエンジン」の列に `trellis2` が無い。要求の欄の `engine` が「曲の系統」とだけ書いてある |
| `docs/ai-router.md` | TRELLIS.2 の段落と表の行はある。**ずれ**: 節の見出し「別の機械のエンジン (tts-wrapper・triposr・hyperflow)」と本文の「3 サービス」「3 つとも」 |
| `docs/connect-apps.md`・`docs/ai-features.md` | 「別の機械のエンジン」の列に `trellis2` が無い |
| `docs/api/glossary.md` | 種類を「17」と書き、`haru-server` が無い (実は 19)。系統を「14」と書く (`ServiceKind::ALL` は 15、セットアップの `app` の方針も 15) |
| `ai-router-client` (`router/client/src/engines.rs`) | `MeshEngines.trellis2` で範囲を読める。ジョブは `params` を JSON で渡すので、型の追加は要らない |

## 5. 実機と呼び手 (追記)

- dev の `ai-router-dev` の行の表 (`router.db` を読むだけで開いた): `trellis2` の行 (グループ `V100`) と、別の機械の `triposr` の行 (グループ `P40`) がある。TRELLIS.2 のエンジンは `trellis2` の行として登録されている。ただし `engine` を書かず `params` が共通の欄だけのジョブは、P40 の TripoSR へ行きうる (上の 3)。
- RAG-System の 3D の道具 (`ai_chat/turns/make3d.rs`) は、ジョブに `engine` を書いて系統を選ぶので、上の 3 には当たらない。
- エンジンの `/api/status`・`/api/info` に読むだけの要求を当てようとしたが、この作業の権限で止められたので、当てていない。`remove_background` の `true`・`false` を本物で比べるのは、方針の T7 に残る。
- `"talk"` を前提にしたコードは、RAG-System (Rust・画面) と AI-Router の管理画面には無かった (#24 は AI-Router の core だけ)。

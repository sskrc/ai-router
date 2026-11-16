# Strata の行の種類 (`strata`) とモデルのアンロード (2026-11-16)

利用者の頼み: Strata で動いているモデルをアンロードできるようにする。Anthropic と同じバックエンドの方式をコピーし、それに Strata 独自のアンロード API を足したものを、Strata として足す。動いているコンテナ (`ai-router-dev`) も更新する。

背景の調査は [multi-model-rows-and-strata-2026-11-15.md](../research/open/multi-model-rows-and-strata-2026-11-15.md) (そこでは「Strata 専用の type は要らない」と書いたが、利用者が専用の type を選んだ。Strata は llama.cpp の router mode ではなく**独自のサーバー**で、`GET /health` が `"service": "strata"` を返す)。Strata の API は利用者が文面で渡したもの (`LOCAL-SERVE.md`・`docs/DETAILS.md`)。**実サーバーで動作は確かめていない**。

## 変えたこと

- `LlmProvider::Strata` (`llm-wire/src/llm.rs`): Anthropic の系統と同じ欄・同じ思考の送り方・同じ深さ・`temperature` なし (`speaks_anthropic()` が Anthropic と Strata を同じ側に数える)。チャットの呼び出しは `Wire::Anthropic` をそのまま使う。違いは次の 3 点だけ。
  1. `unloads()` が真。`LlmServer::release` が `strata::unload` を呼ぶ。
  2. キーの環境変数の代わりは無い (行のキーだけ)。
  3. 途中の `system` を本家の形で送るのは `Anthropic` の行だけ (Strata は `Joined`)。
- `llm-wire/src/strata.rs` (新規): `GET /health` の `loaded` が `false` なら何も送らない。`POST /v1/unload` (本文 `{}`・`application/json`・`Authorization: Bearer <行のキー>`) を 1 回送る。`/health` を 0.5 秒おきに最大 10 回読み、`loaded` が `false` になるのを待つ。`?wait=` は付けない (他の呼び手の処理で止めない)。`409` (処理中) は `Release::Refused(409)`。
- `router/src/admin.rs`: 管理画面のアンロードは、`strata` の行を `LlmServer::release` に通す。`409` は「処理中のため断りました」と画面に出す。`router/src/completion.rs`: 思考のブロックを返す・署名つきの流れを返すのは、`speaks_anthropic()` の行。
- `deploy/ai-services.json` に `strata` (17 種になった)。`core/src/ai_backends.rs` は欄を家族の事実から作るので、そのまま Anthropic と同じ欄 + アンロード可。GPU のグループの既定は `cloud` (別の機械の行)。
- 管理画面 (`apps/ai-router-admin`): 種類の表 (`catalog.ts`、アイコンは `Layers`)・サーバーを足す画面 (取得・チェック)・キーの説明・思考の送り方の説明・`canUnloadRow` (strata の行にアンロードのボタン)・日英の文言。`apps/ai-types/src/aiSettings.generated.ts` は手で足した。
- 文書: `docs/backends/strata.md` (新規。`anthropic.md` との違いだけ)・`docs/backends/README.md`・`docs/api/admin-api.md`・`docs/api/glossary.md`。管理画面の文書の一覧 (`admin_docs.rs` の `SOURCES`) に足した。

## 思考の形 (同じ日の追補)

Strata の思考の形 (利用者が渡した文面。`docs/DETAILS.md` の 1418〜1446 行付近。実際に送って確かめてはいない) に合わせた。`anthropic` のコピーのままだと、深さに `xhigh`・`max` が出て、Strata の文面に無い `thinking: {"type": "adaptive"}` を送り、`low` の予算 (2048) を Strata が medium と読むため。

- 深さは `low`・`medium`・`high` の 3 つ (`LlmProvider::Strata.thinking_levels()`)。`thinking_wire` は `disabled` (既定) と `budget_tokens` の 2 つ (`between_tools` は無し)。
- `anthropic_compat::apply_thinking_strata`: 頼む → `output_config.effort` だけ (深さなしは何も送らない)。`budget_tokens` の行 → 深さの帯の中の値 (low 1024・medium 4096・high 8192)。切る → `thinking: disabled`。
- 行の事実は思考を「切れる」(`toggle`) と見なす (Anthropic の行は「いつも考える」)。
- 試験: `strata_is_told_the_depth_alone_or_a_budget_in_its_band` (`anthropic_compat`)・`each_service_has_its_line` (`ai_backends`)。文言 (`rowEditor.thinkingWire.hint.strata`)・`apps/ai-types/src/aiSettings.generated.ts`・`docs/backends/strata.md` を合わせた。

## 検証

- `cargo test --workspace`: 全部通った (`llm-wire` 109 件に `a_strata_row_unloads_through_its_own_command`、`ai-router` 478 件に `a_strata_row_is_unloaded_through_its_own_command`。`ai-router-core` の `each_service_has_its_line` に strata を足した)。
- 管理画面: `pnpm typecheck`・`pnpm lint`・`pnpm test` (167 件)。`python3 scripts/check-doc-links.py`・`python3 -m unittest discover -s scripts/tests`。

## dev (`ai-router-dev`) への配備

`router.db` をコンテナ内で SQLite のバックアップ API で写し (`/root/router.db.before-strata-20261116-135403`)、作業ツリー (コミット前) を `~/ai-router-2026-11-09-clean` に同期して 1 コミットし、`HEAVY_MEM=6G ~/claude-heavy.sh -- env CARGO_BUILD_JOBS=3 DEV_PUBLIC_BIND_ADDRESS=10.172.186.1 ./ai-router-setup.sh --dev` を流した: **rc=0・1 分 57 秒**、`ai-router` は active で、警告なし。スキーマの変更は無い。コンテナの中 (管理は 127.0.0.1:8700) から: `/ui/` 200・`GET /admin/docs` 26 ページに `strata`・`POST /admin/models/discover` の `{"service":"strata","url":"http://100.119.12.1:8080"}` (鍵なし) が実際の Strata に届き `502 discover_refused: HTTP 401 Unauthorized` (鍵が要る Strata が断った。種類 `strata` が通り、Strata へ届くことの確認)。

## 見られなかったこと・利用者に残すこと

- Strata の実機でのアンロード (実際にモデルを下ろしてしまうため、していない)。`/v1/unload` の応答の形・`409` の本文・`/health` の `loaded` の遅れは、文面のとおりと仮定している。
- dev の行 9 本に Strata の行は無かった (`ollama`・`whisper`・`yomitoku`・`face`・`clip`・`kokoro`・`separator`・`embedding`・`anthropic`。配備の前後で同じ)。Strata (`http://100.119.12.1:8080`) を使うには、管理画面で種類 `strata` のサーバーを足し (キーを入れてモデルを取得し、チェックして保存)、行の「アンロード」を押す。
- Strata で思考の深さが実際に効くか (上の「思考の形」)。実機で確かめていない。

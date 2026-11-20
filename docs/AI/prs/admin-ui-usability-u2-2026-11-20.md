# 管理画面の作り直し U2: いまの様子と失敗の文 (2026-11-20)

方針: [admin-ui-usability-2026-11-20.md](../plan/open/admin-ui-usability-2026-11-20.md) の段 U2 (J3・J5)。

## 変えたこと

- **「いまの様子」を作り直した** (`apps/ai-router-admin/src/screens/status/`)。旧ダッシュボード (タイル・バックエンドの一覧・ベンチマークの要約・トークンの数・窓の一覧) は消した。残したのは 2 つ。
  - **困っていること**: 応答の無いサーバーを、理由と次の手つきで並べる。無ければ「すべて動いています」の 1 行。まだ確かめていないときは「確かめています」。モデルがまだ無いときは追加への入口。
  - **GPU ごとの札**: 見出しは GPU の名前、VRAM の棒 (全体か使用量が分からないときは「不明」と書き、棒を出さない)、いま載っているモデル (載せてからの時間・大きさ・使用中か待機か・「下ろす」)、待っている要求の数。
- **失敗の文 (J5)**: `RowStatus.problem` の `code` ごとに、何が起きたかと次の手の 2 文 (`admin.problem.*`)。生の文は「詳しく」の中。部品は `components/ProblemNote.tsx` で、U3 のモデルの画面も使う。`problem` を返さない (取り決めの前の) ルーターには、一般の文と `error` の生の文を出す。
- **管理 API の取り決めへの対応** (`api/types.ts`・`client.ts`): `GET /admin/gpus` と `GET /admin/activity` は、404 を「まだ無い (null)」として返す。`gpus` が無い間は、GPU の札を arbiter (予算・モデルの大きさ・使用数) と行の GPU 名から作る (使用量は、全モデルの大きさが分かるときだけ数字にする)。`discover` の `service` は省略でき、ルーターが断る (400・422) 間は、画面が種類を順に試して判定する。トークンの `last_used_at`・行の `problem` は無くても読める。
- トークンの方針から `files_bytes`・`files_ttl_seconds` を消し、`jobs`・`memo` に替えた (`router-holds-no-files-2026-11-20.md` J6)。フォームの欄は U4 で作り直す。
- 旧ダッシュボードの `format.ts` は `utils/format.ts` へ。ベンチマークの要約 (`BenchmarkSummary`) と旧画面の locale キー (`admin.dashboard.*`) は消した。

## 確かめたこと・残り

- 型・lint・vitest。方針のフィールドの試験 (`contract.test.ts` の「has the fields the form has」) は、ルーター側が `files_bytes` を `jobs`・`memo` に替えるまで落ちる (取り決めの側の担当)。
- 実画面の確認は段 V。

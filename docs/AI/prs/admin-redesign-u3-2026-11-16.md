# 管理画面の作り直し U3: ベンチマークの画面・ダッシュボードの要約 (2026-11-16)

方針は [admin-redesign-benchmark-multimodel-2026-11-16.md](../plan/open/admin-redesign-benchmark-multimodel-2026-11-16.md) の J4〜J6。API の形は [benchmarks-2026-11-16.md](benchmarks-2026-11-16.md) と `docs/api/admin-api.md` の 6.3。骨格・用語・種類の分類は [admin-redesign-u1-2026-11-16.md](admin-redesign-u1-2026-11-16.md)。対象は `apps/ai-router-admin/` だけ (`backend-rs/`・`src/screens/endpoints/`・`src/kinds/` は触っていない)。

利用者が求めたこと: 「どのモデルが速いか・遅いか・測れていないかが一目でわかる」。

## 何を変えたか

### 1. ベンチマークの画面 (`src/screens/benchmark/`)

- **上部「測る」** (`RunPanel.tsx`): 既定 = 課金されない行から重い生成系 (image-gen・music-gen・yue2-turbo・hyperflow・triposr) を除いた全部 (件数つき)。表のチェック (行ごと・サーバーごと) で選んだ行だけ、行ごとの「この行だけ測る」。「課金される外部サービスと、重い生成も測る」のチェックで対象が全行になり、課金・時間の警告が出る。**課金・時間のかかる行が 1 つでも対象に入るとき** (チェック・選択・1 行だけ、のどれでも) は、開始前に確認のダイアログ (`CostDialog.tsx`: 外部サービス n 行・重い生成 m 行を名前つきで) を出し、はいと答えるまで始めない。送るのは常に行 id の明示 (`startBenchmark(ids)`)。
- **走行中**: ボタンの代わりに進捗 (`done / total` の数・棒 (`role=progressbar`)・いま測っている行・「止める」)。止めたあとは「止めています…」(triposr は数分かかりうると書いた)。409 `benchmark_running` は「すでに測定中です。進み具合を表示しています」と案内して進捗の表示に切り替える (他の失敗は `ErrorNote`)。
- **結果の表** (`ServerSection.tsx`): サーバー (種類+URL。URL は名前・パスワード・query を除いて表示) ごとの板に、モデルの行を並べる。行ごとに 段 (`GradeBadge.tsx`: A〜D は**文字+言葉**「A とても速い / B 速い / C ふつう / D 遅い」、失敗は ✕+太い枠+「測れなかった」、未測定は破線+「未測定」、段なし・測らなかった・測定中)・主な指標 (最初の指標を大きく、他は小さく。単位つき: tok/s・ms/s・× ・枚/秒 など `benchmarkFormat.ts`)・`summary`・測定にかかった時間・測った日時 (相対 + 絶対)・失敗は `error.code` の日本語 (何が起きたか + 次の手) と、エンジンの言葉 (`message`) を小さく。内部の語 (`row_id`・`hosted_api`・`error.code` の綴り) は出さない。900px 以下は 1 行ずつのカードに畳む (横スクロールなし)。
- **目安** (`GradeGuide.tsx`): 結果の見出しの横の「目安」で開く。種類ごと (LLM・埋め込み・OCR・顔・CLIP・whisper) の A〜D の境目、段を付けない種類 (読み上げ・分離・生成) の断り、段は合否でない旨。各行の段の title にもその段の条件を出す。
- **並べ替え・絞り込み**: 並べ替え = 表の順 / 問題があるものから (失敗 → 遅い順 → 未測定は最後) / 速いものから / 新しく測った順。絞り込み = 種類 (用途の分類)・段 (A〜D・段なし)・表示 (すべて / 測れなかったものだけ / 未測定だけ)。段ごとの数のバッジの帯 (A〜D・段なし・失敗・未測定)。まだ測っていない行は「未測定」+「この行だけ測る」。**結果が今の行に合わない行** (結果の `service`・`model` が行と違う) は未測定扱いで、「モデルなどが変わったので前の結果は使いません」と出す。
- **更新** (`useBenchmarkData.ts`): バックエンドの一覧とベンチマークの答えを 1 組で取る。走行中は U1 の周期 (`REFRESH_EVERY_MS` = 5 秒)、走行中でないときは 6 倍 (30 秒。他で始まった走りに気づくため)。隠れたタブでは取らない。取得に失敗した本は赤い帯に出し (どの情報・何時のものを表示しているか)、古い表を残す。相対時間は、描くたびの時計でなく、表示している答えが届いた時刻から数える。
- 純ロジック: `benchmarkView.ts` (行の状態・サーバーごとのまとめ・既定の対象・費用の判定・絞り込みと並べ替え・集計)・`benchmarkFormat.ts` (指標・時間の整形)・`grades.ts` (目安の表)。

### 2. ダッシュボードの要約

`BenchmarkSummary.tsx` を、ダッシュボードの「バックエンド」と「GPU」の間に「ベンチマーク」の節として足した: 最後に測った日時 (相対 + 絶対)・何行中何行を測定済みか・段の内訳のバッジ・遅い (D) モデルの名前 (4 つまで、ほか n 件)・測れなかったモデルの名前・走行中は `done / total`・ベンチマークのタブへのリンク (まだ測っていなければ「測りに行く」)。ダッシュボードの周期の仕組み (`useDashboardData`) に 4 本目の `benchmarks` を足しただけで、既存の 3 本・並びは変えていない。取得に失敗したら、ダッシュボードの失敗の帯に「ベンチマークの結果」が出る。数え方はベンチマークの画面と同じ関数 (`benchRowsOf`)。

### 3. 言葉と誤りの code

`admin.benchmark.*` を作り直し (旧の `targets`・`noTargets`・`slot` は消した)、`admin.dashboard.benchmark.*`・`admin.dashboard.sources.benchmarks`・`admin.errors.{benchmark_running,no_rows,unknown_row}` を ja・en の両方に足した。`errorText.ts` の `ERROR_CODES` に 3 つを足した。失敗の code 15 個 (`model_down`〜`internal`) と、知らない code 用の `unknown` の言葉がある。

## 試験

- `grades.test.ts`: 目安の表を**ルーターの `grades.rs`** (定数を読み取る。whisper の換算式も評価) と **`docs/api/admin-api.md` の段の表** から読んで一致を確かめる。境目ちょうどは良い方の段。重い種類の一覧は `benchmark.rs` の `HEAVY_SERVICES` と一致。変異で確かめた (LLM の B の境目を 50 → 51 にすると 2 件落ちる・既定の対象に公開 API を入れると 2 件落ちる)。
- `benchmarkView.test.ts`: 行の状態・古い結果の扱い・測定中の行・サーバーのまとめ・既定の対象と費用の判定・絞り込み・3 つの並べ替え・集計・失敗の言葉。`benchmarkFormat.test.ts`: 指標の整形・相対時間 (ja/en)。`locales.test.ts` に新しい言葉の鍵を足した。
- `e2e/checks.mjs`: 新しいステップは足していない (「過度なテストは行わなくてよい」の指示)。既存の「ベンチマークの画面が開く」ステップは、消した文言「測る対象のバックエンド」を見ていたので「結果」に直しただけ (走らせていない)。

## 検証

- 自分の範囲 (`benchmark/`・`dashboard/`・`components/`・`locales/`): `eslint` 通る。`vitest` (benchmark・dashboard・api・hashTab) 7 ファイル 65 件通る。`pnpm build` 通る。
- パッケージ全体の `lint`・`typecheck`・`test` は、**この段の終わりの時点では落ちている**。原因は U4 が作業中の `src/screens/docs/` (`markdown.ts` の構文の誤り・`DocLink.tsx`・`MarkdownView.tsx`・`docIndex.ts` の lint・`admin.docs.copy.*` の言葉がまだ無いこと) で、U3 のファイルではない。U4 が済んだあとの V の段で全体を通す。

## 見つけたこと

- 結果の `model` は行の `model` そのもの (署名 = 種類・URL・model)。URL は結果に入っていないので、画面は URL の変更を見分けられない (ルーターが次の `GET` で消す。画面は `service`・`model` の食い違いだけを未測定にする)。
- 画面の「既定の対象」は、行の `status.reach` が `hosted_api` の行を除く。ルーターの既定は埋め込みの行だけ別の判定 (鍵が無ければ公開とみなさない) なので、画面の既定はルーターの既定の部分集合で、課金される側に外れることはない。
- 状態が一度も取れていない (`status` が無い) openai・anthropic の行は、種類の既定の場所 (外部) として既定から外れる。
- 失敗の `summary` はそのまま出さず、`error.code` の日本語を出す (summary は成功の要約として書かれている)。

## 見られなかったこと

- **実機のモデルでの測定は見ていない**。段・数字・失敗の文言が実際の結果でどう並ぶかは、模擬の結果 (試験) だけ。この PC に GPU のモデルが無い。
- **画面の見た目は目で見ていない** (明・暗・狭い幅・英語。画像を撮っていない)。表を 900px 以下でカードに畳む CSS も同じ。
- e2e の新しいステップ (画面が開く・未測定の表・測定の 1 回の実走) は省いた。ベンチマークの実走 (模擬の Ollama に測らせる) も走らせていない。画面から POST・DELETE・409 の流れは、実物に対して通していない。
- 取り消しの「止めています…」の長さ (triposr は最長 330 秒) は実機で見ていない。

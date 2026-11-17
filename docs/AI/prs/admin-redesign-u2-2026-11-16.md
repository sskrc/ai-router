# 管理画面の作り直し U2: サーバー + モデルの選択 (チェックマーク)・アンロード・思考の欄 (2026-11-16)

方針は [admin-redesign-benchmark-multimodel-2026-11-16.md](../plan/open/admin-redesign-benchmark-multimodel-2026-11-16.md) の判断 J1・J3 と「取り決め」、API の実際の形は [admin-models-discover-unload-2026-11-16.md](admin-models-discover-unload-2026-11-16.md)、骨格と用語は [admin-redesign-u1-2026-11-16.md](admin-redesign-u1-2026-11-16.md)、事実は [multi-model-rows-and-strata-2026-11-15.md](../research/done/multi-model-rows-and-strata-2026-11-15.md) の §1・§2・§7。対象は `apps/ai-router-admin/` だけ (Rust には触れていない)。内部は 1 行 = 1 モデルのまま (J1)。

要望: 「OpenAI 互換・Anthropic・Ollama 互換の API を指定したとき、モデルをサーバーから自動的に取得し、チェックマークを入れて追加できる。1 つのバックエンドで複数モデル。Strata (別の機械の llama.cpp) のアンロードも使えるように」。

## 何を変えたか

### 1. 主語を「サーバー」に (バックエンド画面)

- 保存済みの行を、**チャット系 (ollama・openai・anthropic) は 種類 + URL (末尾の `/` は無視) + 鍵 (なし / 保存済み / 打った鍵が同じ)** が同じものを 1 つの「サーバー」カードにまとめる (`serverModel.ts` の `serversOf`)。チャット系でない種類は 1 行 = 1 サーバー (モデルの無い同じ形のカード)。カードの React キーは先頭の行の id (他の行が増減しても閉じない)。
- サーバー単位で見せる: アドレス (ホスト)・種類・モデル数・この機械/別の機械/外部サービス (`status.reach`、無ければ種類の既定)・稼働中/応答なし/未確認と応答時間・落ちているときのエラー文。行ごとの状態 (使用中・GPU に載っている) は**モデルの行**に出す。
- 共通の欄 (種類・URL・鍵・GPU・モデルの入れ替えへの対応) をサーバーで 1 回変えると、そのサーバーの全行に書く (`patchServer`)。行の間で GPU が違うときは「違います。ここで選ぶと全部そろえます」と出す。種類を変えると全行に `changeService`、モデルを持たない種類へ変えたときは先頭の 1 行だけ残す。
- モデルごとの欄 (モデル id・表示名・画像入力・コンテキスト長・temperature・考える機能・同時に処理できる数) は、モデルの行を開いて行ごとに直す (`ModelRowCard`)。
- GPU の一覧 (`GroupOverview`) はサーバー名 (種類 @ ホスト) で出す。ソート (列の見出し) は、サーバーの数が少ないので外した (`rowOrder.ts` と試験を消した)。`BackendRowCard` は `ServerCard` + `ModelRowCard` に置き換え、`RowStatusCells` は点つきの状態だけの `StateDot` にした。

### 2. 追加の流れ (openai・anthropic・ollama)

「サーバーを追加」→ 種類 (`KindPicker`) → `AddServerDialog` (チャット系 3 種のみ。ほかの種類は今までどおり 1 行を足して開く):

1. URL・鍵。URL の説明と鍵の説明は、アドレスが**この機械・自分のネットワーク**か**公開サービス**かで変える (`isLocalAddress`。OpenAI の公開 API は「必須・課金」、ローカルの llama-server は「要らない。`--api-key` を付けたときだけ」)。鍵は打った分だけを送り、保存済みの鍵は画面に出さない。GPU の初期値は、外部向けの種類 (openai) でもアドレスがローカルなら `cloud` でなく最初の GPU (`suggestedGroup`)。
2. 「モデルを取得」→ `POST /admin/models/discover`。結果はチェックボックスの一覧: 検索 (8 件以上)・表示中を全部選ぶ/外す・選択数と全件数・`loaded` の「GPU に載っている」バッジ。300 件を超える分は「絞り込むと出ます」。
3. 取得の失敗は、R1 の 5 つの code (`invalid_url`・`discover_unreachable`・`discover_refused`・`discover_timeout`・`discover_unreadable`) ごとに**理由と次にすること**を日本語で出し、router の `detail` を下に残す (`admin.servers.discover.errors.*`)。router に届かない・権限なしは別の文。**どの場合も、一覧の下の「モデル名を直接入れる」欄で手で足せる** (取得しなくても使える)。
4. `router_mode` が `true` なら「このサーバーは llama.cpp のモデル切り替えモードです。アンロードを使えます」と案内し、「モデルの入れ替えに対応」の**初期値**をオンにする (人が触ったらそちらが優先。勝手には変えない)。`note` があれば出す。
5. 「N 件のモデルを追加」→ チェックした数だけ行を作り、URL・鍵・GPU・router mode を引き継ぐ (`newServerRows`)。ページの「保存する」までは router に反映しない (そう書いてある)。

### 3. 既存のサーバーの編集

サーバーカードの「モデル」ブロック: 登録しているモデルの行 + 「モデルを取得し直す」・「名前を直接入れる」。取得し直すと、**今の行はチェック済み**で一覧に出る (「登録済み」)。サーバーが返さなくなったモデルは先頭に「サーバーに見当たりません」の印。チェックの差分は「追加 n 件・削除 m 件」で、「選んだ内容を反映する」でフォームの表に書く (`applySelection`: 外した行は消え、足した行は共通の欄を引き継ぐ。残る行は触らない)。ゴミ箱で行を消すのも同じ (保存までは反映されない)。router mode の案内が出て、まだオフなら「オンにする」ボタンを添える。

**消す行が参照されているとき**: 保存を押すと、消える保存済みの行について `GET /admin/bundles`・`GET /admin/tokens` を読み、モデルのまとめ (空になるかも添える)・取り消されていないアクセストークンの利用ルール (`policy.models` に行 id がある。`*` は参照にしない) を名指しした確認 (`RemovalDialog`) を出す。「それでも保存する」で保存。参照が無ければ確認なしで保存。読めなかったときは、そう言って保存の可否を聞く。保存後の `invalid_endpoints`・`bundles_losing_rows` の扱いは今までどおり。

### 4. アンロード

アンロードできるモデルの行 (`router_mode: true` の openai 行と、ollama 行。Ollama の `keep_alive: 0` も同じ API が通るため) に「アンロード」ボタン → 確認 (最大 30 秒かかる・使用中は下ろされない) → `POST /admin/endpoints/unload` → 結果 (`released`・`detail`) をそのまま日本語で出す (使用中で断られたときは router の理由)。ボタンは**保存済みで、画面の行が保存どおり** (router_mode・model・URL が同じ) のときだけ有効 (`canUnloadRow`。router は保存済みの行で動くため)。

### 5. 思考の欄

`ThinkingFields` の「Thinking の指定方法 (API)」に、R1 の `chat_template_effort`・`reasoning_budget`・`budget_tokens` が出る (`AI_SERVICE_TRAITS.thinking_wires` から)。各値の説明は `rowEditor.thinkingWire.*` (ja・en): 「思考の深さを、モデルのテンプレートに伝える」「思考に使ってよいトークン数の上限で指定する (深さを 1024〜15360 トークンに直す)」「入れるときは enabled とトークン数の上限、切るときは disabled」。選んだ値の説明は欄の下にも出る。`hint.anthropic` (古くなった「切るときの送り方」) は入れるとき・切るときの両方を言う文に直した。**「自動」(欄を書かない) を選べるようにした**: 今までは未指定のとき先頭の値 (`reasoning_effort`) が選ばれているように見えたが、router の実際は未指定ならサーバーの答えから決める (R1 の見つけたこと 3)。

### 6. 試験

- 純ロジック (`editor/serverModel.ts`、`__tests__/serverModel.test.ts`): サーバーへのまとめ方 (種類・URL・鍵・順序)・共通の欄の引き継ぎ・チェックの差分から行を足す/消す・一覧の並びと検索と全選択・手で入れた名前・discover の要求の組み立て (鍵と `row_id`) とエラーの文・保存済みの鍵が新しい行に付かない場合・アンロードできる行・消す行の参照 (まとめ・トークン・空になるまとめ・`*`・取り消し済み)・種類を変えたときの行・アドレスの局所判定・GPU の初期値。
- `__tests__/ServerCard.test.tsx`: 旧 `BackendRowCard.test.tsx` を `ServerCard` に移した (鍵・URL・上限・router mode・深さの欄などの確かめはそのまま通った) うえで、アンロードのボタン・使用中/載っている表示・思考の送り方の説明・サーバーカードの構成・鍵の入れ直しの表示を足した。`locales.test.ts` に新しいキーを足した。
- `e2e/checks.mjs`: 旧の台本の文言と選択子 (`ai-row-N` → `ai-server-N`) を直し、**模擬の llama-server (node で起こす。OpenAI 互換・鍵 `test-key`・`/models`・`/v1/models`・`/models/unload`) を足して、本物の router に向けて** 3 ステップ (取得の失敗の説明→鍵を入れて取得→チェックして追加→保存、取り戻して見当たらないモデルの印・差分・鍵の入れ直しの強制・参照の確認・保存、アンロード) を通した。(これは「過度なテストは不要」の指示が届く前に書いて通した分で、以降は足していない。)

## 検証

`pnpm -C apps/ai-router-admin` の `lint`・`typecheck`・`build` が通る。`test`: 自分の分 (`src/screens/endpoints`・`locales` の言語間の一致・自分のキー) は通り、全体では**別の担当 (U3) が作業中のベンチマークの画面の文言キー (`admin.benchmark.units.*`) が欠けて 1 件落ちる** (この段の変更ではない)。`node e2e/checks.mjs` (本物の `ai_router` の写し + headless Chrome) は 21 ステップ中、自分の分 (サーバー・追加・取得し直し・アンロードを含む 20) が通り、落ちたのは U3 が作業中のベンチマークの画面を見る 1 ステップ (`benchmark` の文言) だけ。画像 (サーバーの追加・取得後の一覧・モデルの選択・参照の確認・アンロード・狭い幅) を撮って目で見た。

## 見つけたこと

- **router は、新しい id の行に保存済みの鍵を引き継がない** (`keep_keys` は同じ id・同じ URL の行にだけ `api_key: ""` で鍵を残す)。保存済みの鍵があるサーバーにモデルを足す・URL を変えると、行の鍵は黙って消える。画面は、そのサーバーの鍵欄に「キーを入れ直してください」を出し、入れ直すまで「保存する」を無効にする (`serversNeedingKey`)。入れ直した鍵はそのサーバーの全行に書かれる。router 側で直すなら、新しい行が同じサーバーの鍵を引き継ぐ道 (または discover の `row_id` のような借り方) が要る。
- 保存した行の `loaded` (「GPU に載っている」) は、`can_unload` が偽の openai 行では `router_mode` のときだけ出すようにした (そうでないと、router mode のモデルの載り具合が画面に出ない)。
- 複数のカードを同時に開いたままにできるので、e2e の「ボタンを押す」は開いているカードの中で探す必要があった (最初に見つかった同名のボタンを押してしまった)。
- LLM 以外の種類にはサーバーの名前の欄が無く、同じ種類が複数あるとホストだけで見分ける (U1 の課題のまま)。サーバーの名前を足すなら行に欄が要る (J1 の外)。

## 見られなかったこと

- **実機のモデルサーバーには繋いでいない**: Strata・本物の llama-server・Ollama・OpenAI・Anthropic の `GET /models` の実物の形、アンロードが通るか、使用中で断られたときの表示 (模擬では「使用中」の状況を作っていない。文は router が返す `detail` をそのまま出す)。思考の送り方が実際に効くかも未確認 (R1 と同じ)。
- 英語の画面の見た目 (折り返し・幅) は、文言が出ることしか確かめていない。サーバー数・モデル数が多いとき (数百モデルの一覧の動き) は、300 件で打ち切る作りにしただけで、実際には見ていない。
- 「過度なテストは不要」の指示により、新しいステップ以上の e2e (使用中で断られる・取得の timeout・Anthropic と Ollama の追加の流れの通し) は足していない。
- `discover` の URL 入力が `https://` のクラウドのときの実際の応答 (鍵の誤り・課金) は見ていない。

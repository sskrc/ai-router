# 管理画面の作り直し U1: 骨格・ダッシュボード・用語・アイコン・種類の分類 (2026-11-16)

方針は [admin-redesign-benchmark-multimodel-2026-11-16.md](../plan/done/admin-redesign-benchmark-multimodel-2026-11-16.md) の判断 J7・J9 と「取り決め」。調査は [admin-ui-audit-2026-11-15.md](../research/done/admin-ui-audit-2026-11-15.md)。対象は `apps/ai-router-admin/` だけ (Rust・`api/routes.ts`・`client.ts`・`contract.test.ts` には触れていない。この 3 つの変更は別の担当のもの)。API は足していない。

利用者の言葉 (2026-11-15): 「UI がわかりにくい。種類が全部一覧になっていてアイコンも適当。ダッシュボードも作り直す。窓・束など抽象的な表現が多すぎる。デザインは今のものを真似なくてよい」。

## 何を変えたか

### 1. 骨格と情報の設計

- タブは 6 つ: **ダッシュボード** (`#/dashboard`・既定。知らないハッシュも、古い `#/arbiter` もここ)・**バックエンド** (`#/endpoints`)・**モデルのまとめ** (`#/bundles`)・**アクセストークン** (`#/tokens`)・**使い方・API** (`#/docs`)・**ベンチマーク** (`#/benchmark`)。ハッシュの名前は旧のまま (`endpoints`・`bundles`・`tokens`) で、リンクが切れない。
- 順番待ち (arbiter) の画面は消し、中身はダッシュボードの「GPU」に入れた (モデル・使用中・メモリ・許可・許可待ち)。
- 見た目は作り直し: 左のメニュー (900px 以下は上の帯で、タブが折り返す。横スクロールなし)・平らな板と細い枠・青の差し色。明暗は今のテーマの仕組み (`data-theme`) のまま。`.glass` は元から CSS の無い名前で、5 か所の `className` は何もしていなかったので `.panel` にし、`--glass-blur` も消した。`.glass-input` は `.ui-input`、`.file-context-menu-item` は `.ui-select-option` にした (名残を消した)。
- **未保存の編集は保持**: バックエンドとモデルのまとめの 2 画面は、別のタブへ移っても外さず隠す (`hidden`)。編集を持っている間はメニューに黄色の点 (読み上げは「保存していない変更があります」)、ページを閉じる・再読み込みするときはブラウザが確認する (`beforeunload`)。入る前の画面の状態を押しつぶさないよう、新しい答えは**編集が無いときだけ**フォームに入れる。モデルのまとめは入るたびにバックエンドの一覧を読み直す (一覧が変わっているため)。画面の置き場は `src/UnsavedContext.ts` と `App.tsx` の `Shell`。
- 使い方・API (`src/screens/docs/`) は骨だけ: 左に文書の一覧・右に本文。中身は 1 ページ「画面の言葉と API の名前」(J9 の対応表。窓 ↔ バックグラウンド処理の許可、など 10 項目) だけ。U4 が `/admin/docs` の答えをこの一覧に入れる。ベンチマーク (`src/screens/benchmark/`) は題と説明、測る対象のバックエンドを用途の分類で並べたもの (今ある `GET /admin/endpoints` だけで描く) と、実行・結果の置き場の 1 行だけ。U3 が中身を作る。

### 2. ダッシュボード (`src/screens/dashboard/`)

今ある 3 本の答え (`/admin/endpoints` の `rows`・`status`・`checked_at`、`/admin/arbiter` の `gpu`・`windows`・`demands`、`/admin/tokens`) だけで作る。

- 全体の状態の帯: **すべて正常 / 一部が落ちている / 全部落ちている**、ほかに確認中・登録なし・不明 (取得できていない)。
- 4 つの数字: 稼働中のバックエンド (m / n)・GPU に載っているモデル (使用中 k)・待っている処理 (モデルの空き待ち + 許可待ち)・アクセストークン (有効・うち管理用)。
- バックエンドを**用途の分類ごと**に: 稼働中 n / 全 n・落ちているものを先頭 (分類も、落ちているものがある分類が先)・応答時間・ローカル/別の機械/外部サービス (`status.reach` から。無ければ種類の既定)・落ちているものはエラー文。
- GPU ごとに: メモリの使用 (載っているモデルの大きさの合計 / 使える量・棒)・載っているモデル (使用中 n 件 / 待機中・何秒使われていない / 場所を空ける依頼中)・「いま使っている相手と、待っているもの」(バックグラウンド処理の許可を持つトークン・実行中 n / 上限・送信待ち・期限、許可を待つ処理、モデルが載るのを待つ要求)。内部語でなく、トークン名とバックエンドの名前で言う。
- 更新は**1 つの周期 (5 秒、`src/refresh.ts`)**。3 本をまとめて取り、失敗した本だけを赤く出し (どの情報が・何時のものを表示しているか)、古い答えは残す。最終更新の時刻・手動の「いま更新する」・隠れたタブでは取らない。
- 純ロジックは `dashboardView.ts` (集計・分類・GPU の整理)・`useDashboardData.ts`。表示は `DashboardScreen.tsx`。

### 3. 種類の分類とアイコン (`src/kinds/`)

`src/kinds/catalog.ts` が**唯一の表**。ダッシュボード・ベンチマーク・バックエンド画面・U2 が読む。語 (名前・1 行の説明・分類の名前) は `admin.kinds.*` (ja/en)。`rowEditor.services.*` と `serviceIcons.ts` は消した (種類の情報を持つ場所が 3 つあったのを 1 つにした。トークンの許可の 14 種 `admin.policy.services.kinds` は別の軸なので残し、名前を「使える機能」にそろえた)。

| 分類 (id) | 名前 | アイコン | 種類 (アイコン・既定の場所) |
| --- | --- | --- | --- |
| text | 文章・チャット (LLM) | MessageSquareText | ollama (Server・この機械/別の機械)・openai (Plug・外部/この機械/別の機械)・anthropic (Cloud・外部) |
| search | 検索用ベクトル (埋め込み) | Search | embedding (Binary・この機械/別の機械)・clip (Images・同) |
| vision | 画像を読み取る | ScanEye | yomitoku (ScanText・同)・face (ScanFace・同) |
| audio | 音声 | AudioLines | whisper (Mic・同)・kokoro (Volume2・同)・tts-wrapper (Speech・別の機械)・separator (AudioWaveform・この機械/別の機械) |
| image | 画像を作る | Palette | image-gen (ImagePlus・別の機械) |
| music | 音楽を作る | Music | music-gen (Disc3・別の機械)・yue2-turbo (MicVocal・別の機械) |
| video3d | 動画と 3D を作る | Clapperboard | hyperflow (Film・別の機械)・triposr (Box・別の機械) |
| other | その他 | CircleHelp | この画面が知らない service (新しい router に古い画面を当てたとき) |

- 16 種 + 7 分類 + `other` の 24 個のアイコンに**重複なし** (`catalog.test.ts`)。lucide だけで足り、自前の SVG は要らなかった。旧の重複 (Music×2・Volume2×2・Cloud×2・Images×2) は無い。
- 場所の既定は `deploy/ai-services.json` と突き合わせる (runtime を持つ種類は先頭が「この機械」、それ以外は `openai` を除いて「この機械」を含まない)。実際の場所は、ダッシュボードでは router が答える `reach` を使う。
- 選ぶ部品 `src/kinds/KindPicker.tsx`: 分類ごとの見出し → 種類のカード (アイコン・名前・1 行の説明・場所の札)。16 本の平らなメニューではない。バックエンド画面の「バックエンドを追加」と、開いた行の「種類」(押すと同じ部品が開く) に使う。

### 4. 用語

ja.json・en.json を全面的に見直した (キーは `locales.test.ts` で同じ集合)。API 名 (`/v1/windows`・`X-AI-Window`・`/admin/bundles`) は変えず、説明文に括弧書きで併記し、使い方・API の対応表にも書いた。`arbiter` のキーは全部消え、en の "Arbiter" も無い。説明文 (lead・hint) から「窓」「束」「約束」「仮置き」「ループバック」などの語を除いた (ja.json に「窓」が残るのは対応を言う 1 か所だけ)。

| 旧 (ja) | 新 (ja) | 新 (en) |
| --- | --- | --- |
| 窓 | バックグラウンド処理の許可 (API では「窓」: `/v1/windows`) | Background-work permit |
| 窓を待つ要求 | 許可を待っているバックグラウンド処理 | Background work waiting for a permit |
| 裏の処理 (batch) | バックグラウンド処理 | Background work |
| 束 | モデルのまとめ (タブ・見出し)・まとめの名前 | Model set |
| 束の「入れる行」 | 振り分け先のバックエンド | Backends in this set |
| グループ | GPU (同じ GPU を使うバックエンドの名前) | GPU |
| 順番待ち (en: Arbiter) | ダッシュボードの「GPU」 | GPUs (on the dashboard) |
| エンドポイント・行・サービス (同じ物の 3 つの呼び名) | バックエンド | Backend |
| サービス (行の種類・16) | 種類 | Kind |
| サービス (トークンの許可・14) | 使える機能 | Features it may use |
| モデルと束 | 使えるモデル | Models it may use |
| 方針 | 利用ルール | Usage rules |
| トークン | アクセストークン | Access token |
| 度合い (急ぎの度合い・最も急ぎ) | 優先度 (最高の優先度) | Priority (highest priority) |
| ユーザーの仕事 | ユーザーの作業 | User task |
| 仮置き | 一時ファイル | Temporary files |
| 約束 (「tts の約束で話す」ほか) | 削除し、説明を「別の機械の専用サーバーにつなぐ」などに | (same) |
| 外部の API | 外部サービス | Outside service |
| 並列実行数 | 同時に処理できる数 | Requests at once |
| llama-server のルーターモード | モデルの入れ替えに対応 (llama-server のルーターモード) | Model switching (router mode) |
| Thinking・Effort | 考える機能 (Thinking)・考える深さ (Effort) | Thinking, thinking depth (effort) |
| 接続: オンライン / オフライン | 状態: 稼働中 / 応答なし (未確認はそのまま) | Running / No answer / Not checked |
| モデル: 読み込み済み / 未読み込み | GPU 上のモデル: GPU に載っている / 載っていない | On the GPU / Not loaded |
| 使用中 (数と状態の両方) | 使用中 (n 件) / 待機中 (n 秒使われていません) | In use / Idle |
| 譲る依頼中・急ぎに譲る | 別のモデルに場所を空ける依頼中・急ぎの要求に場所を空けている | Asked to make room |
| ループバックか私的なアドレス | この機械 (127.0.0.1 など) か自分のネットワーク内のアドレス | (same, in English) |
| 表 (エンドポイントの表) | 一覧 (バックエンドの一覧) | list |

### 5. 試験・台本

- 追加した試験: `kinds/catalog.test.ts` (16 種を 1 回ずつ・`deploy/ai-services.json` と一致・アイコンの重複なし・場所・語がある)・`screens/dashboard/dashboardView.test.ts` (集計・状態・並び・GPU・トークン)・`format.test.ts` (応答時間)・`hashTab.test.ts` (既定と知らないハッシュ)。`locales.test.ts` は新しいキー (タブ・分類・種類・ダッシュボード・対応表) を見る。`BackendRowCard.test.tsx` は新しい props に合わせた。
- `e2e/checks.mjs` は新しい画面と文言に合わせて直し (16 ステップ → 18)、確かめを足した (入ると最初にダッシュボード・種類の選択の見出し 7 とカード 16・保存前に移っても編集が残り印が出る・ダッシュボードの内容と知らないハッシュ・使い方とベンチマークの置き場)。台本の説明は `e2e/README.md`。

## 検証

`pnpm -C apps/ai-router-admin` の `lint`・`typecheck`・`test` (15 ファイル 77 件)・`build` が通る。`node e2e/checks.mjs` (本物の `ai_router` の写し + headless Chrome) は **18 ステップすべて通った**。画像 (暗・明・狭い幅) を撮り、ダッシュボード (明・暗・狭い幅)・種類の選択・バックエンド・使い方の画面は目で見て直した (狭い幅の数字のカードを 2 列に・対応表の列の幅。この 2 つは直したあとの画像を見ていない)。

## 見つけたこと

- 画面の `.glass` は CSS の規則が元から無く、5 か所は何もしていなかった。
- ダッシュボードで「いま使っているのは誰か」が言えるのは、**バックグラウンド処理の許可を持つトークンだけ**。arbiter のモデルの行は使用数 (`users`) しか持たず、チャット・ユーザーの作業の呼び手の名前は出せない (API を足さないと出ない。足すなら `ModelSnapshot` に使用者を)。
- `checked_at` は**ミリ秒**。arbiter は `gpu` にモデルの無い GPU 名も返す (e2e で `gpu1` と使える量 12 GiB が出る)。`media` は返さない (画面も使わない)。
- 保持する 2 画面は DOM に残るので、`type('input[id$="-label"]')` のような id の末尾での検索が隠れた画面のものに当たる。台本は id で絞った。送信中は保存・追加のボタンが disabled で、台本の押下が捨てられる (台本は有効になるのを待つようにした)。
- 別の担当が同時に `ja.json`・`en.json` (思考の送り方 3 つの文言)・`routes.ts`・`client.ts`・`types.ts`・`aiSettings.generated.ts` を直していた。文言は「今のファイルを読んで、自分の分だけ入れて書く」やり方で入れたので、相手のキーは残っている (`chat_template_effort`・`reasoning_budget`・`budget_tokens` の文言の「Effort」だけ「深さ」にそろえた)。
- LLM 以外の行には名前の欄が無く (監査 2.5-5)、同じ種類が複数あると、ダッシュボードでも見分けは GPU 名だけになる。U2 の課題。

## 見られなかったこと

- **実機の画面は見ていない** (この PC は GPU もモデルも無い。dev への配備もしていない)。ダッシュボードの GPU の「載っているモデル・使用中・許可・許可待ち」の描画は、実データでは見ておらず、整理の論理 (`dashboardView.test.ts`) だけを確かめた。e2e の本物の router はモデルが載らないので、モデルの行・許可の行は画面にまだ出ていない。
- 英語の画面の見た目 (折り返し・幅) は、文言が出ることしか確かめていない。ベンチマークの置き場の画像は撮ったが見ていない。
- 保存前にサインアウトしたとき (自分で押す・401 で外される) は、保持している編集も捨てられる。ここは確認していない。

## 追記: 用語集の「画面では」の欄 (2026-11-16)

`docs/api/glossary.md` の §1・§2 の「画面では」の欄を、上の対応表と `ja.json` の実際の文言で埋めた。画面に出ない語 (`file_id`・`X-AI-Priority`・`family` ほか) は「画面には出ない」と書いた。API の語 (窓・`X-AI-Window` ほか) は変えていない。冒頭と §4 の「記録ができるまで空けてある」という注意は、対応の出どころ (この記録と `ja.json`) の説明に直した。

# 管理画面 (`apps/ai-router-admin`) の監査 (2026-11-15)

利用者の言葉 (2026-11-15): 「UI がわかりにくい。エンドポイントの種類 (type) がすべて一覧になっていてアイコンも適当。ダッシュボードもわかりやすく作り直したい。『窓』『束』など抽象的な表現が多すぎる」。

この文書は、作り直しの前に、今の管理画面の**事実**を並べる。コードは読むだけで変えていない。直し方・新しい画面の案は書かない (方針は別の `plan/open/` の文書が持つ)。
パスは `apps/ai-router-admin/` からの相対 (`src/...`)。Rust 側は `apps/backend-rs/` からの相対。行番号は 2026-11-15 の `main` (4ea5123) のもの。

## 0. 要約

- 画面は 4 つ (トークン・エンドポイント・束・順番待ち)。**ダッシュボードという名の画面は無い**。最初に開くのは「トークン」(`src/hashTab.ts:13`)。
- エンドポイントの表の「種類」は、UI の言葉では「サービス」。**16 種が 1 本の平らな一覧**で、追加のメニューと、行ごとの種類の選択の両方に同じ 16 件が出る。分類 (見出し・グルーピング・検索) は無い。
- 種類には 3 つの分類軸が別々に存在する (16 のサービス名・12 の family・14 の方針の「サービス」種別)。画面の「サービス」という語は、**行の種類 (16)** と**トークンの方針の種類 (14)** の両方に使われ、数も中身も違う。
- アイコンは lucide-react の汎用アイコンを `family` (と 5 サービスの例外) に当てただけ。**同じアイコンが別物に重複** (Music×2・Volume2×2・Cloud×2・Images×2) し、`openai` 行はローカルの llama-server でも雲のアイコン。
- 利用者に伝わりにくい語は、ja.json に「窓」「束」「行」「グループ」「順番待ち」「方針」「度合い」「仮置き」「約束」「Effort」「譲る」など多数。en.json にだけ "Arbiter" (タブ名・見出し) がある。
- 管理 API は 6 ルートだけで、**リクエスト数・使用量・履歴の API は無い**。画面が受け取りながら描いていない値がある (`reach`・`latency_ms`・`busy`・`checked_at`)。

## 1. 画面の構成

### 1.1 シェルとルーティング

- `src/App.tsx`: `ThemeProvider` → `SignedIn` (トークンを `src/session.ts` の `sessionStorage` から読む。401 を受けるとサインアウト、`App.tsx:94-125`) → `Shell` (`App.tsx:55`)。
- ヘッダ: `AI-Router` の文字・4 つのタブ・言語切替 (ja/en)・テーマ切替・サインアウト。ロゴは文字のみ (`App.tsx:62`)。
- タブは `src/hashTab.ts:4` の `TABS = ['tokens','endpoints','bundles','arbiter']`。場所は URL のフラグメント (`#/endpoints`)。未知のハッシュは**先頭 (tokens)** になる (`hashTab.ts:13`)。
- タブのアイコン (`App.tsx:21`): トークン=KeyRound・エンドポイント=Network・束=Layers・順番待ち=Gauge。
- `main` は `overflow-y: auto` の 1 カラム (`src/App.module.css`)。ブレークポイントは 640px 他数か所のみ (`@media` は 8 か所)。

### 1.2 画面ごとの中身

| タブ | ファイル | 見せるもの | 操作させるもの | 更新 |
| --- | --- | --- | --- | --- |
| トークン (`tokens`) | `src/screens/tokens/TokensScreen.tsx` (139 行)・`TokenDialog.tsx`・`PolicyFields.tsx`・`SecretDialog.tsx` | トークン一覧 (名前・id・作成日時・有効/取り消し・チップ: 管理・外部 API・許したサービス種別・「最も急ぎ」のクラス) | 作る (名前+方針)・方針の編集・取り消し。秘密は作った直後に 1 度だけ表示 (`SecretDialog`) | 手動の再読み込みのみ |
| エンドポイント (`endpoints`) | `src/screens/endpoints/EndpointsScreen.tsx` (215 行)・`editor/*` | (a) グループ一覧 `GroupOverview` (b) 行の表: サービス名+種類+ホスト・グループ・接続 (オンライン/オフライン/未確認)・モデル (読み込み済み/未読み込み/—) | 行の追加 (サービスを選ぶメニュー)・展開して編集・削除・並べ替え (名前/グループ/接続)・まとめて 1 回の保存/元に戻す | 状態を 15 秒ごと (`EndpointsScreen.tsx:25`) |
| 束 (`bundles`) | `src/screens/bundles/BundlesScreen.tsx` (130 行)・`bundleDraft.ts` | 束の一覧 (名前・表示名・入れる行) | 束の追加・編集・削除・まとめて保存。入れる行は LLM 行 (モデル指定あり) から複数選択 | 読み込み時のみ |
| 順番待ち (`arbiter`) | `src/screens/arbiter/ArbiterScreen.tsx` (161 行)・`arbiterView.ts` | GPU グループごとのカード (使えるメモリ量・待っている要求・載っているモデル/使用数/大きさ/状態)、「窓」の表、「窓を待つ要求」の表 | 無し (読み取り専用) | 3 秒ごと (`ArbiterScreen.tsx:13`) |
| (サインイン) | `src/screens/SignIn.tsx` | 管理トークンの入力 | 入力して `GET /admin/tokens` で試す | - |

### 1.3 ダッシュボードに当たる画面

- 名前としては無い。状態を見せる画面は 2 つ:
  - 「順番待ち」(`arbiter`): GPU の割り振りの様子。**日本語のタブ名・見出しは「順番待ち」だが、中身は「どのグループにどのモデルが載っているか」「使用中/アイドル」「メモリ予算」を含む** (en は "Arbiter")。ホーム的な総覧ではなく、GPU 側の内部状態の表。
  - 「エンドポイント」: 各行の死活 (接続) とモデルの読み込みが行ごとに見える。ただし 1 行ずつ。**全体の要約 (何台中何台が上か・GPU の空き・直近の失敗) はどこにも出ない**。
- トークン一覧は静的で、トークンごとの使用量・最近の呼び出しは出ない (API が無い。§4.1)。

## 2. エンドポイントの表の「種類」

### 2.1 「type」の正体

行 (`AiEndpoint`, `apps/ai-types/src/aiSettings.generated.ts:12`) に `type` という欄は無い。種類を決めるのは `service` (文字列)。コード上の名前は 3 通りある:

| 軸 | 数 | 出どころ | 画面での語 |
| --- | --- | --- | --- |
| `service` (行の種類) | 16 | `AI_ENDPOINT_SERVICES` (`aiSettings.generated.ts:192`)・`deploy/ai-services.json` | 「サービス」(`rowEditor.fields.service`, ja.json:254) |
| `family` (話すプロトコル) | 12 | `Family` (`aiSettings.generated.ts:150`)・`core/src/ai_backends.rs` が `ai_services::Family` から | 画面には出ない。アイコンと欄の出し分けにだけ使う |
| `ServiceKind` (方針の許可の単位) | 14 | `contract/src/ai_services.rs:89`・画面側 `src/api/types.ts:13` | 「サービス」(`admin.policy.services.label`, ja.json:91) |

- `src/screens/endpoints/editor/kinds.ts:16` の `SERVICE_KINDS` (= 16 件の `AI_SERVICE_TRAITS`) と `src/api/types.ts:13` の `SERVICE_KINDS` (= 14 件の方針の種別) は、**同じ名前で中身の違う 2 つの定数**。

### 2.2 16 のサービス、family、方針の種別、アイコン、ラベル

`ServiceKind::of_service` (`contract/src/ai_services.rs:135`) の対応と、`src/screens/endpoints/editor/serviceIcons.ts` のアイコン、`rowEditor.services.*` (ja.json:356-421) のラベルと 2 行目 (`meta`)。

| service | family | 方針の種別 | アイコン (lucide) | 選択肢の見出し (ja) | 2 行目 (ja, 要旨) |
| --- | --- | --- | --- | --- | --- |
| ollama | llm | llm | Server (family 既定) | Ollama | ローカルの LLM・画像を読むモデル |
| openai | llm | llm | **Cloud** (サービス例外) | OpenAI 互換 | llama-server・OpenAI・Gemini |
| anthropic | llm | llm | **Cloud** | Anthropic | Claude (Messages API) |
| whisper | whisper | whisper | AudioLines | Whisper | 音声・動画の文字起こし |
| yomitoku | ai-worker | ocr | ScanText | Yomitoku | 日本語の OCR |
| face | ai-worker | faces | ScanFace | Face | 顔の検出と顔のベクトル |
| clip | ai-worker | clip | **Images** | CLIP | 画像のベクトル (意味検索) |
| kokoro | tts | tts | **Volume2** | 読み上げ | 文を声にする (tts の約束で話すエンジン) |
| separator | separation | separation | AudioWaveform | 音源分離 | 音を声と伴奏などに分ける |
| image-gen | image-gen | image-gen | ImagePlus | 画像生成 | image-gen の約束で話す別の機械のエンジン |
| music-gen | music-gen | music | **Music** | 音楽生成 | music-gen の約束で話す別の機械のエンジン |
| yue2-turbo | yue2-turbo | music | **Music** | 音楽生成 (YuE2-Turbo) | YuE2-Turbo の API で話す別の機械のサーバー (速い・2 本・音からのカバー) |
| tts-wrapper | tts-wrapper | tts | **Volume2** | 読み上げ (ラッパー) | VOICEVOX・COEIROINK のラッパーの API で話す別の機械のエンジン |
| triposr | triposr | mesh-gen | Box | 3D メッシュ (TripoSR) | TripoSR の API で話す別の機械のエンジン (画像 1 枚から) |
| hyperflow | hyperflow | video-gen | Clapperboard | 動画生成 (HyperFlow) | HyperFlow H3 Flash の API で話す別の機械のエンジン (音つき) |
| embedding | embedding | embedding | Binary | 埋め込み | 文のベクトル (意味検索) |

- 方針の種別のうち `upscale` と `search` に対応する行は無い (アップスケーラーと SearXNG は表の外。`contract/src/ai_services.rs:130-133`)。
- 実行の場所は 2 通り (`deploy/ai-services.json`): runtime を持つ 8 つ (ollama・whisper・yomitoku・face・clip・kokoro・separator・embedding) はこのリポジトリのセットアップが入れる。ほかの 8 つ (openai・anthropic・image-gen・music-gen・yue2-turbo・tts-wrapper・triposr・hyperflow) は他の機械や外の API。この区別は**選択肢の見出しにも並びにも出ない** (2 行目の文に「別の機械の」と書かれているものがある程度)。

### 2.3 アイコンの出どころ

- `lucide-react` ^0.564.0 (`package.json`) の汎用アイコンを `src/screens/endpoints/editor/serviceIcons.ts` が当てる。
  - `FAMILY_ICON` (`serviceIcons.ts:8`): family → アイコン (12 件)。
  - `SERVICE_ICON` (`serviceIcons.ts:24`): ai-worker の 3 つ (yomitoku・face・clip) とホスト型 (openai・anthropic) だけサービス名で上書き。
  - 表に無い service は `Server` (`iconOf`, `serviceIcons.ts:32`)。
- ブランドのロゴ・画像・SVG の資産は無い (`assets/` は `theme-init.js` のみ)。
- 重複 (別の種類に同じ絵): Music (music-gen・yue2-turbo)・Volume2 (kokoro・tts-wrapper)・Cloud (openai・anthropic)・Images (clip と ai-worker の既定)。
- `openai` 行は、ローカルの llama-server (2 行目の文にもそう書いてある) でも Cloud。`default_group` が `cloud` なことはアイコンの理由として書かれていない (コメント `serviceIcons.ts:23` は「ホスト型の API は雲」)。
- Layers は 2 つの別概念に使われる: 「束」(タブ・見出し `BundlesScreen.tsx:74`) と「グループ」(`GroupOverview.tsx:17`・`GroupPicker.tsx:28`)。Cpu は arbiter のグループカード (`ArbiterScreen.tsx:20`)、Gauge は順番待ちのタブと見出し (`App.tsx:21`、`ArbiterScreen.tsx:80`)。グループは画面ごとに Layers と Cpu の別の絵。

### 2.4 画面でどう一覧化されているか

- 行の追加 (`EndpointsScreen.tsx:71-76, 171-185`): `SERVICE_KINDS.map` の 16 件を `SelectMenu` (`src/components/SelectMenu.tsx`) にそのまま渡す。順序は `AI_SERVICE_TRAITS` の順 (ollama・openai・anthropic・whisper・…・embedding)。見出し・区切り・検索・「ローカル/外部」の別は無い。プレースホルダは「サービスを追加」(`rowEditor.row.add`, ja.json:236)。
- 行の種類の変更 (`ConnectionFields.tsx:45-47`): 展開した本体の「サービス」欄で、同じ 16 件のメニュー。変えると、グループが `cloud` に動く・種類に無い欄が消える、という通知が出る (`changeService`, `endpointRows.ts:27`; ja.json:351-355)。
- 表の行 (`BackendRowCard.tsx:92-109`): アイコン (18px) + 名前 (`label` → `model` → サービスのラベル の順, `rowName`, `endpointRows.ts:68`) + 2 行目「サービスのラベル · ホスト」(名前がサービスのラベルと同じなら省く)。表の列は 名前(見出しは「サービス」)・グループ・接続・モデル。**「種類」の列は無く、種類で並べ替え・絞り込みもできない**。並べ替えは名前・グループ・接続の 3 つだけ (`rowOrder.ts:5`)。
- グループの一覧 `GroupOverview` が表の上にあり、グループ名と中の行名を「・」でつなぐ。
- 行を開いた本体 (`BackendRowCard.tsx:132-156`): 「接続」「モデル」「Thinking」「上限と出どころ」「動かし方」の 5 ブロックを、種類の `fields` で出し分ける (`kinds.ts:23-26`)。種類ごとに見える欄:
  - llm 系 (ollama/openai/anthropic): モデル・表示名・温度・コンテキスト長・画像入力・Thinking 各種・並列実行数・(openai のみ) ルーターモード。
  - image-gen: 1 回の最大枚数・最大の辺・ライセンスの注記。music-gen: 最大の長さ・注記。yue2-turbo/tts-wrapper/triposr: 注記だけ。hyperflow: 注記・最大の長さ。separator: 許したモデル。embedding: モデル・並列実行数。whisper/yomitoku/face/clip/kokoro: 追加の欄なし (接続のブロックだけ)。
- 状態 (`RowStatusCells.tsx`): 接続 (up/down/unknown の 3 状態、点の色)・モデル (`can_unload` かつ `loaded` が非 null のときだけ。それ以外は「—」)。新しい行は「保存すると状態が出ます」。

### 2.5 何がわかりにくいか (観察)

1. 16 種が 1 本の列。LLM の 3 系統 (ollama/openai/anthropic) と、生成系・読み取り系・読み上げ系・別の機械の独自 API が同じ階層に混じる。何をするものかを言う 2 行目は、固有名詞とプロトコル名 (「tts の約束で話す」「image-gen の約束で話す」「YuE2-Turbo の API で話す」) で書かれたものがある。
2. 種類を言う 3 つの語 (サービス/種類/family) が混ざる。「サービス」は行の種類 (16) と方針の許可 (14) の両方。方針のほうは「チャット (LLM)」「文字認識 (OCR)」「顔」「音楽」「Web 検索」など、行の選択肢とは別の言い方。
3. アイコンが重複し、`openai` は用途 (ローカル llama-server か外部 API か) に関わらず雲。ollama は汎用の Server。
4. ローカルか外部か (`RowStatus.reach` = this_machine / other_node / hosted_api) をサーバーは答えているが、画面は使っていない (§4.1)。
5. 行の名前は `label` → `model` → サービス名の順で決まり、LLM 以外の行は名前の欄がない (`label` の欄は LLM 系だけ。`ai_backends.rs` の `fields`)。そのため、同じ種類の行が複数あるとき (例: whisper が 2 台) の見分けはグループとホストだけになる。

## 3. 抽象的・内部用語の洗い出し

### 3.1 内部の概念の正確な説明

- **行 (row)**: エンドポイントの表の 1 件 (`AiEndpoint`)。`service` + `url` + `group` + `api_key` + `id` (+ 種類ごとの欄)。「どこで AI サービスが動いているか」の 1 件。`id` はモデルの呼び名として使われる (束のメンバー・方針の `models`・呼び出しの `model`)。ja の画面では「行」「サービス」「エンドポイント」の 3 つが同じ物を指す (タブは「エンドポイント」、追加ボタンは「サービスを追加」、表の中身は「行」)。
- **グループ (group)**: 行の `group` 欄 (文字列、既定 `gpu1`/ホスト型は `cloud`)。`core/src/arbiter/gpu.rs:1-6` では「グループは 1 つの物理デバイス」。同じグループの行は同じ GPU を共有し、アービターがそのグループに載せるモデルを管理する。(1 つの GPU のメモリに収まらなければ載せ替え。`core/src/arbiter/models.rs:1-42` の規則 1〜4)。画面の説明は「同じ機械の同じ GPU で動く行を、同じグループにします」(`rowEditor.group.hint`)。自由入力だが、既存から選ぶメニューが先に出る (`GroupPicker.tsx`)。`can_unload` が偽の種類 (yue2-turbo、router_mode でない openai など) はグループを 1 つで占める必要がある (`ServiceTraits::needs_group_alone`, `ai_backends.rs:100`)。この制約は画面には書かれていない。
- **アービター (arbiter)**: `core/src/arbiter/mod.rs`。マシンの希少な資源 (GPU グループのモデルと、メディアの重い処理のスロット) の割り振りの 1 か所。誰かがモデルを使うとき「使用」を頼み、使用中のモデルは下ろされない。ja の画面の名前は「順番待ち」、en は "Arbiter"。ja.json には「アービター」の語は無い。
- **使用 (use)・クラス (lease class)**: 方針の `LeaseClass` (`contract/src/lease.rs`): `interactive` (人が待つチャット)・`user_job` (人が始めて待つ変換など)・`batch` (インデックスなど)。画面では「度合い」(`admin.policy.classes.*`: 対話/ユーザーの仕事/裏の処理)。
- **窓 (window)**: 裏の処理 (`batch`) の呼び手が AI-Router に頼む「今この分だけ送ってよい」という許可 (`router/src/windows.rs:1-40`、`router/src/window_api.rs:1-10`、`docs/ai-router.md` の「窓」)。
  - 呼び方: `POST /v1/windows` で `{work: {model か row}, pending, oldest_age_seconds}`。最長 20 秒待ち、200 (窓) か 204。
  - 窓は、アービターに対する「そのモデルの使用の貸し出し」(`GpuGroups::use_model_leased`)。窓の間はモデルが載ったままで、別のモデルに下ろされない。
  - `max_in_flight` = トークンの `concurrency.batch` と行の `max_parallel` の小さいほう。
  - 更新 (renew) が `lease_seconds` (既定 60) 来ないと消える。更新の答えは `ok` か `yield`。`yield` の理由: `urgent` (チャットなど急ぎが同じグループの別モデルを待つ)・`drained` (送るものが 0 になった)・`other_model` (上限 20 分を過ぎて別モデルが待つ)。
  - 最低 3 分 (`min_hold`) は別のモデルに替えられない。
  - 画面の「窓」の表 = いま開いている窓の一覧 (トークン名・行・待ちの数・実行中/上限・開いてからの時間・状態 = 残り時間か譲る理由)。
- **需要 (demand)**: 呼び手が「窓を待っている」と言った記録 (`pending` の数・一番古い待ちの秒・点数・最後に言ってからの秒)。最後に言ってから 60 秒覚える。次にどの窓を開くかは、窓を一番古くもらったトークンから (順に回る)、同じトークンでは点数の大きいほう。画面の「窓を待つ要求」の表がこれ。ja/en に「デマンド」「demand」の語は無い。
- **リース (lease)**: 窓が更新なしで続く時間 (`ArbiterConfig.lease_seconds`、既定 60、`router/src/config.rs:121`)。画面の語としては出ず、窓の状態欄の「あと {{span}}」(`renewsIn`) になっている。
- **束 (bundle)**: `ModelBundle {id, label?, members}` (`core/src/llm_bundles.rs:1-60`)。管理者が「同じモデル」と宣言した LLM 行 (モデル指定あり) を 1 つの名前にまとめたもの。呼び手は束の名前で頼み、AI-Router が、動いていて空いている行を選ぶ (前の回の行が空いていればそれ、なければグループの負荷が小さい行、同じなら並びの順 = `choose_member`, `llm_bundles.rs:116`)。ベストの答えを選ぶ・複数モデルを混ぜるものではない。束の能力は、メンバーが全員できることだけ (画像・ツール・思考の深さ・コンテキストの最小。`least`, `llm_bundles.rs:138`)。方針の `models` は行の id も束の名前も同じ書き方で指す。
- **枠 (slot)**: `core/src/llm_slots.rs` の、行ごとの同時実行の数 (`max_parallel`)。呼び出しごとに 1 枠を持ち、空いたらトークン (呼び手) ごとに順番に回す。**画面には「枠」の語は無く**、「並列実行数」(`rowEditor.fields.maxParallel`) になっている。ja.json の「枠」は 0 件。
- **メディアのスロット**: アービターの `media` (`MediaJobSnapshot`)。`arbiter.generated.ts` に型はあるが、`GET /admin/arbiter` の答え (`window_api.rs:arbiter`) には入らず、画面も使わない。
- **ルーターモード (router_mode)**: `openai` 行で、モデルを指定せず起動した llama-server (`POST /models/unload` がある) のとき「はい」にする設定。はいのとき AI-Router が GPU の切り替えでモデルを下ろす。
- **Thinking / Effort / 送り方 (wire)**: モデルが考えるか、その深さ、API への送り方 (`reasoning_effort` など)。画面は英語のまま (Thinking, Effort)。

### 3.2 語の表

ja.json の行番号つき。en は en.json の同じキー。言い換えの案は「伝わる言い方の候補」で、決定ではない。

| キー | 現在の文言 (ja / en) | 何を指すか | 言い換えの案 |
| --- | --- | --- | --- |
| `admin.tabs.bundles` (ja.json:23) | 束 / Bundles | 同じモデルを 1 つの名前にまとめた LLM 行の集合 | 「モデルのまとまり」「同じモデルの複数の置き場所」「モデルの別名 (複数台)」 |
| `admin.bundles.title` (:176)・`add` (:180)・`saveBar` (:190)・`saved` (:191)・`remove` (:188)・`unnamed` (:189) | 束・束を足す・束 {{name}} を消す・名前のない束 / Bundle … | 同上 | 同上 |
| `admin.bundles.lead` (:177) | 同じモデルとして扱う LLM の行を 1 つの名前にまとめます。呼ぶ側は束の名前で頼み、AI-Router が動いていて空いている行を選びます。 | 束の説明 | 「複数台で動かしている同じモデルに 1 つの名前を付け、空いている台に振り分けます」 |
| `admin.bundles.members` (:185)・`membersHint` (:186) | 入れる行 / 表の順に試します。/ Rows | メンバー行。順に試す | 「使うサーバー」。「並び順に試す」は、実際は前回の行・負荷が先 (`choose_member`) で、文と挙動に差がある |
| `admin.bundles.nameHint` (:182) | 行の id と同じにはできません。方針は行も束も、この名前で指します。 | 束の id は行の id と名前空間が共通 | 「呼び出し側が `model` に書く名前です」 |
| `admin.bundles.noRows` (:178) | 束に入れられる行がありません。… | メンバーに選べる行が無い | - |
| `admin.errors.invalid_bundles` (:32)・`admin.endpoints.bundlesLosing` (:173) | この束は使えません。/ 表から消えた行が、束に残っています: … | 束の保存拒否・表の保存で束が壊れる警告 | - |
| `admin.tabs.arbiter` (:24)・`admin.arbiter.title` (:200) | 順番待ち / Arbiter | GPU の割り振りの現在の状態の画面 | ja は中身の一部 (待ち) だけを言い、en は内部の部品名。「GPU の使われ方」「GPU とモデルの状況」など |
| `admin.arbiter.lead` (:201) | GPU の割り振りの、いまの様子です。グループごとに載っているモデルと使っている相手、裏の処理の窓、窓を待つ要求を見られます。 | 同上 | - |
| `admin.arbiter.windows` (:214)・`noWindows` (:215) | 窓 / 開いている窓はありません。/ Windows | 裏の処理に与えた「送ってよい」許可 | 「裏の処理の実行許可」「バッチの実行枠」「許可中の裏の処理」 |
| `admin.arbiter.demands` (:216)・`noDemands` (:217) | 窓を待つ要求 / Requests waiting for a window | 窓を待つ呼び手の記録 | 「許可待ちの裏の処理」 |
| `admin.policy.classes.batch.meta` (:139) | インデックスなど。窓の中だけで動く / … Runs only inside a window | batch は窓がないと 429 | 「許可を得てから動く」 |
| `admin.arbiter.yielding.*` (:228-230) | 急ぎに譲る / 送るものがない / 別のモデルに譲る | 窓が `yield` と言われた理由 (urgent/drained/other_model) | 「急ぎの要求に場所を空けている」「送るものが無くなった」「ほかのモデルに場所を空けている」 |
| `admin.arbiter.yieldRequested` (:211) | 譲る依頼中 / Asked to yield | モデルの使用者が「手放して」と頼まれている | 「手放すよう依頼中」 |
| `admin.arbiter.renewsIn` (:226) | あと {{span}} / {{span}} left | 窓の期限 (リース。更新で延びる) | 「あと {{span}} で期限 (更新があれば延長)」 |
| `admin.arbiter.age` (:222)・`oldest` (:223)・`seen` (:224)・`pending` (:220)・`inFlight` (:221) | 開いてから・最も古い待ち・最後の連絡・待ちの数・実行中 | 窓の経過・需要の古さ・最後に言ってからの時間・未送信の件数・実行中の件数 | 「待ち」が「未送信の件数」の意味だと表からは分からない |
| `admin.arbiter.budget` (:203) | モデルに使える量 / Room for models | グループの GPU メモリ − 余白 | 「モデルに使えるメモリ」 |
| `admin.arbiter.waiting` (:204) | 待っている要求 / Waiting | そのグループのモデルの空きを待つ要求の数 | - |
| `admin.arbiter.users` (:208)・`inUse` (:212) | 使用中 (列見出しと状態の両方) | そのモデルを使っている呼び出しの数 / 使われているか | 同じ語が数と状態で使われている |
| `admin.arbiter.row` (:219)・`token` (:218) | 行・トークン / Row, Token | どの行(のモデル)・どのトークン | 「サービス」 |
| `rowEditor.group.*` (:241-245)・`rowEditor.fields.group` (:255)・`rowEditor.columns.group` (:433)・`rowEditor.group.new` (:242) | グループ / 新しいグループ… / Group | 同じ GPU を共有する行の名札 | 「GPU」「GPU の名前」「同じ GPU を使うまとまり」 |
| `admin.arbiter.noGroups` (:202) | グループはまだありません。 | - | - |
| `admin.endpoints.title` (:164) | エンドポイントの表 / Endpoint table | 行の表 | 「AI サービスの接続先」 |
| `admin.endpoints.empty` (:166)・`saved` (:172)・`rowEditor.row.add` (:236) | 行がありません・{{count}} 行の表・サービスを追加 | 「行」「サービス」が同じ物の別名 | 語の統一 |
| `admin.endpoints.lead` (:165) | 保存では、鍵が設定済みの行は、表示のまま送れば鍵が残ります。 | 鍵は返さない・空で送ると維持の挙動 | 画面の言葉としては実装の説明 |
| `rowEditor.fields.service` (:254)・`rowEditor.columns.name` (:436) | サービス / Service | 行の種類 (16)。表の「名前」列の見出しにも使われる | 「種類」 |
| `admin.policy.services.label` (:91) | サービス / Services | トークンに許す仕事の種類 (14) | 「使える機能」「許可する機能」 |
| `admin.policy.models.label` (:87) | モデルと束 / Models and bundles | 方針で許す行の id と束の名前 | - |
| `admin.tokens.lead` (:51)・`admin.policy.*` | 方針 / Policy | トークンごとの許可 (モデル・サービス・クラス・同時数・レート・ファイル) | 「権限」「利用ルール」 |
| `admin.policy.sections.urgency` (:83) | 急ぎの度合いと数 | クラスごとの同時数 | - |
| `admin.policy.classes.*` (:128-141)・`maxClass` (:120)・`defaultClass` (:124) | 対話 / ユーザーの仕事 / 裏の処理・度合い | `LeaseClass` の 3 つ。順に優先度が高い | 「優先度」 |
| `admin.tokens.classChip` (:65) | 最も急ぎ: {{class}} | トークンが指定できる最大の優先度 | - |
| `admin.policy.sections.files` (:84)・`filesMb` (:149)・`ttl` (:153) | ファイルの仮置き・仮置きの容量・ファイルを残す秒数 | `/v1/files` の一時保管 | 「一時ファイル」 |
| `admin.policy.external.*` (:110-114) | 外部の API・「外部の API の行を使ってよい」 | 行が hosted_api (OpenAI 等) のとき使えるか | - |
| `rowEditor.fields.maxParallel` (:267)・`maxParallel.hint` (:339) | 並列実行数 / 同時に受けられるバックエンドのときだけ、1 より上げます。 | 行の同時実行の上限 (内部では「枠」) | - |
| `rowEditor.fields.routerMode` (:268)・`routerMode.hint` (:331) | llama-server のルーターモード … | `router_mode` | 専門語。説明文は「ルーターモード」を前提 |
| `rowEditor.services.kokoro.meta` (:387) 他 (:391, :395, :399, :403, :407, :411) | 「tts の約束で話すエンジン」「image-gen の約束で話す別の機械のエンジン」「…のラッパーの API で話す…」 | プロトコル (`docs/ai-service-protocols.md`) の名前 | 「約束」は contract/protocol の訳 |
| `rowEditor.services.tts-wrapper.label` (:402) | 読み上げ (ラッパー) | VOICEVOX/COEIROINK の HTTP ラッパー | - |
| `rowEditor.blocks.thinking` (:249)・`fields.thinking` (:260)・`thinkingLevel` (:261)・`thinkingLevels` (:262)・`thinkingWire` (:263)・`thinkingWire.*` (:314-323) | Thinking・Effort・利用者が選べる Effort・Thinking の送り方・disabled/between_tools/reasoning_effort/chat_template_kwargs | 考えるモデルの設定とその API 上の綴り | 英語・API 上の語がそのまま出る |
| `rowEditor.blocks.limits` (:250)・`operation` (:251) | 上限と出どころ・動かし方 | 欄のまとまりの名前 (上限と出どころ = 最大値・ライセンス・許可モデル。動かし方 = 並列数とルーターモード) | 中身と名前が合っているかは画面で確かめていない |
| `rowEditor.fields.licenseNote` (:272)・`allowedModels` (:273) | エンジンと版・ライセンス・許したモデル | `license_note`・`allowed_models` | - |
| `rowEditor.status.liveness.*` (:344-346) | オンライン / オフライン / 未確認 | 死活 (up/down/unknown) | - |
| `rowEditor.status.loaded` (:348)・`unloaded` (:349)・`columns.loaded` (:435) | 読み込み済み / 未読み込み・列見出し「モデル」 | そのサービスのモデルが GPU に載っているか。列見出しは「モデル」だが値は「読み込み済み」 | 列見出しと値の語が違う |
| `rowEditor.apiKey.hint*` (:280-284) | 「AI ノードのゲートウェイ」「AI_GATEWAY_API_KEYS」「ループバックの番人」 | 他の機械の AI ノード・環境変数名・内部の守り | 運用者向けの内部語 |
| `admin.reasons.needs_private_address` (:41)・`rowEditor.url.hintPrivate` (:277) | ループバックか私的なアドレスだけです。 | URL の制約 | 「ループバック」は専門語 |
| `admin.tokens.secretOnce` (:73) | AI-Router はハッシュしか持たない | 秘密は 1 度だけ | - |
| `admin.errors.own_token` (:34) | いま使っているトークンは、ここでは取り消せず… | 自分自身は外せない | - |

- ja.json の語の件数 (行ではなく出現する行数): 窓 6・束 19・行 23・グループ 7・順番待ち 3・方針 6・度合い 8・仮置き 2・約束 3・Effort 7・譲る 3。「アービター」「リース」「デマンド」「需要」「枠」は 0 件。en.json には "Arbiter" が 4 か所 (タブ・見出し・lead・`nameHint` の "arbiter screen")。
- 1 つの語が 2 つの意味: 「使用中」(数と状態、ja.json:208, 212)・「サービス」(行の種類とトークンの許可)・「表」(エンドポイントの表/「表の順」/「表から消えた行」)・「モデル」(列見出しと、LLM のモデル名の欄)。

## 4. 技術基盤

### 4.1 API ルート (`src/api/routes.ts`・`client.ts`)

`adminRoutes` (`routes.ts:6`) は 6 ルート。`contract.test.ts` が Rust の `.route("/admin/...")` の行と突き合わせる (`ROUTE_PATTERNS`, `routes.ts:16`)。

| クライアント関数 | メソッドとパス | 使う画面 |
| --- | --- | --- |
| `tokens` | GET `/admin/tokens` | トークン・順番待ち (名前引き)・サインイン |
| `createToken` | POST `/admin/tokens` `{name, policy}` | トークン |
| `setTokenPolicy` | PUT `/admin/tokens/:id/policy` | トークン |
| `revokeToken` | DELETE `/admin/tokens/:id` | トークン |
| `endpoints` / `saveEndpoints` | GET / PUT `/admin/endpoints` (`{rows}` で全置換) | エンドポイント・束 (行の選択肢) |
| `bundles` / `saveBundles` | GET / PUT `/admin/bundles` | 束 |
| `arbiter` | GET `/admin/arbiter` | 順番待ち |

- すべて `Authorization: Bearer <管理トークン>`・`cache: 'no-store'`・`credentials: 'omit'`。`AdminApiError {status, code, detail}`。401 はサインアウト。
- 受け取って描いていない値: `RowStatus.reach`・`latency_ms`・`busy` と `EndpointsAnswer.checked_at` (`src/api/types.ts:61-77`; 使うのは `liveness`・`error`・`loaded` だけ。`reach` などはテストの値にだけ現れる)。`ArbiterSnapshot.media` は `/admin/arbiter` が返さない (`router/src/window_api.rs:arbiter` は `gpu`・`windows`・`demands`)。
- 無い API: トークンごとの使用量・呼び出しの数・直近のエラー・履歴・ログ・システム情報 (版・稼働時間)・`/v1/capabilities` の集約。ダッシュボードに必要な総覧の数字を取る管理 API は今は無い (Vite の dev プロキシは `/healthz` も通す `vite.config.ts`)。
- エンドポイント画面は同じ `GET /admin/endpoints` を 2 つの `useLoad` (`first` と `latest`、`EndpointsScreen.tsx:39-41`) で呼ぶ。束の画面も `endpoints` を呼ぶが、状態 (`status`) は使わない。

### 4.2 スタイル基盤

- `src/styles/tokens.css` (131 行): 余白 (`--space-1..9`)・文字 (`--text-1..6`、10〜24px)・角丸・色 (ダーク/ライトの両方に同じ名前を定義。`[data-theme='dark'|'light']`)。色は `--accent-primary`・`--success/warning/danger/info` と各 `-soft`/`-border`。`--glass-blur` で「ガラス」風 (`.glass`)。
- `src/styles/base.css` (429 行): `.ui-*` の共通部品 (ボタン・タブ・SelectMenu・入力 `.glass-input`・アイコンボタン)。`global.css` が `@layer global` に `tokens`・`base`・`shell` を読む。CSS Modules (`*.module.css`、13 本) が画面ごと。
- 名残: `SelectMenu` の選択肢が `.file-context-menu-item` (RAG-System の名前) を再利用 (`src/components/SelectMenu.tsx:179`、`base.css:41`)。ui-kit は 2026-11-14 に解体済 (`docs/AI/plan/done/ui-kit-dissolution-2026-11-14.md`)。
- テーマ: `src/theme/` (`ThemeProvider`・`theme.ts`)・`assets/theme-init.js` を `index.html` が `<script src="/ui/theme-init.js">` で読む (インラインのスクリプトを CSP が禁じるため。`vite.config.ts`)。言語切替は `src/i18n.ts` (ja/en、既定は利用者の選択 → ブラウザ → ja)。
- 部品: `Dialog`・`ErrorNote`・`RowField`・`SelectMenu` (自前のドロップダウン)・`useLoad`。UI ライブラリ (MUI など)・チャート・テーブルのライブラリは `package.json` に無い。依存は react 19・i18next・lucide-react のみ。

### 4.3 テスト

- vitest 5 (`vitest.config.ts`): `environment: 'node'`、`src/**/*.test.{ts,tsx}`、DOM 無し。12 ファイル:
  - `src/api/contract.test.ts` (Rust のソース `router/src/admin.rs`・`api.rs`・`policy.rs`・`contract/src/*.rs` を読み、ルート・方針の欄・種別・クラスと突き合わせる)・`src/shared.test.ts`・`src/e2eKitCopy.test.ts` (e2e-kit の写しの指紋)。
  - `src/locales/locales.test.ts`: ja/en のキーの一致・空文字なし・コードが名前で頼むキーが存在・組み立てるキー (`admin.tabs.*`・`admin.policy.services.kinds.*`・`rowEditor.services.*.label` ほか)。
  - 画面ロジック: `arbiterView.test.ts`・`bundleDraft.test.ts`・`policyForm.test.ts`・`errorText.test.ts`・`themeInit.test.ts`・`endpointRows.test.ts`・`rowOrder.test.ts`。
  - `BackendRowCard.test.tsx`: `renderToStaticMarkup` で 1 行を描いて文字列を見る。クリックなどの操作を試す DOM テストは無い。
- e2e (`e2e/README.md`・`e2e/checks.mjs`): 本物の `ai_router` を一時のデータ置き場で起動し、`dist/` を headless Chrome で動かす (`../e2e-kit/chrome.mjs`)。模擬の API は使わない。Node 22・`google-chrome`・ビルド済みの `ai_router` と `dist/` が要る。台本 (16 ステップ): サインイン拒否/成功・トークン作成 (秘密 1 度)・方針エラー・方針変更・取り消し・自分の取り消し拒否・エンドポイントの表 (鍵は出ない)・鍵の保持/置換/削除・行の追加と拒否・束・順番待ちのグループと予算・英語・ダーク・狭い幅の横スクロール無し・サインアウト。画像は `e2e/out/` (git の外) に暗/明/狭。

### 4.4 ビルド

`package.json` の scripts (`apps/ai-router-admin/package.json`): `dev` (`vite`)・`build` (`vite build`)・`typecheck` (`tsc -p tsconfig.app.json --noEmit`)・`lint` (`eslint .`)・`test` (`vitest run`)。パッケージマネージャは pnpm 10.30.1 のワークスペース (ルート `package.json`・`pnpm-workspace.yaml` の `apps/*`)。`@sskrc/ai-router-types` (`apps/ai-types`) をワークスペースのソースとして読む (`aiSettings.generated.ts` ほか)。

- `vite.config.ts`: `base: '/ui/'`・`outDir: 'dist'`・`sourcemap: false`・`theme-init` プラグイン・dev サーバーは `/admin`・`/healthz` を `AI_ROUTER_URL` (既定 `http://127.0.0.1:8700`) に中継。
- `apps/ai-types/src/aiSettings.generated.ts` は、名前は generated だが、先頭のコメントのとおり**手書きで保つ** (生成したテストは無くなった)。`arbiter.generated.ts` は Rust の試験 `the_frontend_types_are_generated_from_the_snapshot` が書く (`AI_ROUTER_WRITE_GENERATED=1 cargo test --lib -- the_frontend_types`、`core/src/arbiter/mod.rs`)。`AI_SERVICE_TRAITS` (16 件) は `core/src/ai_backends.rs:traits` が元で、表の変更はこのファイルにも手で写す。

### 4.5 dist と Rust からの配信

- `dist/` は git の管理外 (`apps/ai-router-admin/.gitignore:2`)。いまの作業木には `dist/index.html`・`theme-init.js`・`assets/index-*.js|css` の 1 組がある (未追跡)。
- セットアップが組み立てて載せる: `setup/container/60-builds.sh` の `build_admin_ui` (root なら `/opt/ai-router` で `pnpm install --frozen-lockfile --filter 'ai-router-admin...'` と `pnpm build`、ソースのハッシュが前回と同じなら飛ばす。dev の木はビルド用ユーザーが写しを作って組む)。`publish_ai_router_admin` (`setup/container/92-ai-router.sh`) が `current` のリンクを新しいディレクトリに張り替える。設定の `admin_ui_dir` (`router/src/config.rs:84`) がそこを指す。
- `router/src/admin_ui.rs`: `admin_ui_dir` が無ければ画面を出さない。有れば `/` と `/ui` を `/ui/` に転送 (307)・`/ui/` で `index.html`・`/ui/*path` でファイル (`routes`, `:31`; `file`, `:54`)。拡張子のない未知のパス (`/ui/tokens` など) は `index.html` (フロントのハッシュのルーティングと別に、サーバー側もページを返す)・拡張子のある欠けたファイルは 404。
  - 配信前に `resolve` (`:67`) が `..`・隠しファイル・外に出るリンクを拒む。ファイルは 32 MiB まで (`:28`)。`assets/` の下は `immutable` の長期キャッシュ、それ以外 `no-cache`。
  - 付けるヘッダ: CSP (`:25`: `script-src 'self'`・`style-src 'self' 'unsafe-inline'`・`img-src 'self' data:`・`connect-src 'self'`・`frame-ancestors 'none'` ほか)・`nosniff`・`Referrer-Policy: no-referrer`・`X-Frame-Options: DENY`。外部の CDN・Web フォント・外部画像は使えない (`font-src 'self'`)。
  - 画面のファイルにトークンは要らない。`/admin/*` の呼び出しがトークンで守られる。

## 5. 今の画面の弱点 (観察) と作り直しで押さえる点

直し方は書かない。事実に基づく観察と、設計に影響する制約の一覧。

### 5.1 弱点の観察

1. 総覧が無い。開いて最初に見えるのはトークン一覧。システム全体の健康 (上の行/全行・GPU の載せ方・待ち)・最近のできごとを 1 画面で見る場所が無い。状態は「エンドポイント」の行ごとと「順番待ち」の表に分かれる。
2. 種類が 16 本の平らな列で、追加・変更の両方に同じメニュー。分類・説明・ローカルか外部かの別が無い (§2.4, 2.5)。
3. アイコンは family 単位の汎用 lucide に 5 つの例外を足したもので、重複と不一致がある (§2.3)。ブランドや用途で見分ける仕組みは無い。
4. 内部の概念が画面の主語になっている: 窓・束・グループ・順番待ち (en は Arbiter)・度合い (§3)。説明文 (`lead`・`hint`) も内部の用語を前提にして書かれている (例: 「裏の処理の窓」「窓を待つ要求」「モデルの使用」)。
5. 同じ物を「行」「サービス」「エンドポイント」と呼び、別の物を「サービス」と呼ぶ。
6. グループ・束は、それを理解しないと作れない。グループは自由入力の文字列 (既存から選ぶ補助はある)。同じ GPU を共有する、という説明があるが、画面にはそのグループが占める GPU のメモリ量や、グループ内の「単独で占める」制約が出ない。
7. 順番待ちの画面は読み取り専用で、3 秒ごとに全部を読み直す。窓・需要の表は、「窓が開いていない」のが普通の状態 (呼び手がいないとき) で、そのときは `none` の 1 行になる。
8. 状態の更新の周期が画面でばらばら (トークン=手動・束=読み込み時のみ・エンドポイント=15 秒・順番待ち=3 秒)。
9. 画面が受け取りながら使っていない値がある (`reach`・`latency_ms`・`busy`・`checked_at`)。
10. 保存は画面ごとの「全置換」: エンドポイントは全行を送って 1 回で置き換え、束も全体。未保存の変更はエンドポイント/束の画面内にだけ保たれ、タブを移ると捨てられる (状態は各画面の `useState`)。
11. 英語と日本語の語感の差: en の説明は api の用語に近く、ja のほうは「約束」「仮置き」のような独特の訳がある。ja.json は en.json と同じ 445 行で、キーは試験で一致が保たれる。
12. 名残: `.file-context-menu-item` (RAG-System の名前)。

### 5.2 作り直しで押さえるべき制約・事実

- 画面は管理トークンで `/admin/*` を呼ぶだけの静的 SPA。サーバーは CSP でインラインの script・外部の資産を禁じる (§4.5)。ビルドの出力は `dist/` で git の外、セットアップが組み立てて配る。
- ルーティングは URL のフラグメント (`#/tab`)。サーバーは `/ui/<拡張子なし>` に `index.html` を返す。
- 管理 API は 6 ルート。ダッシュボードに数字が要るなら、今ある値 (`status` の `liveness`・`loaded`・`reach`・`latency_ms`・`busy`・`checked_at`、arbiter の `gpu`・`windows`・`demands`、トークン一覧) の範囲か、API の追加が要る。API の追加は `contract.test.ts` の `ROUTE_PATTERNS` と Rust の `.route` の一致の試験の対象 (§4.1)。
- 種類の情報の元は Rust の `ai_backends.rs`・`deploy/ai-services.json`・`contract/src/ai_services.rs`。TS 側の `aiSettings.generated.ts` は手で保ち、`src/locales/locales.test.ts` が `rowEditor.services.<service>.label` の存在を見る。種類のラベル・説明・アイコンを持つ場所は今 3 つ (`locales/*.json` の `rowEditor.services`・`serviceIcons.ts`・方針の `admin.policy.services.kinds`)。
- ja と en の両方のキーが同じ集合でなければ試験が落ちる (`locales.test.ts`)。コードが名前で頼むキーが無くても落ちる。
- 試験は node 環境の純ロジックと `renderToStaticMarkup`。画面の操作の確認は e2e (`e2e/checks.mjs`) で、`e2e/checks.mjs` は文言 (例: `設定済み (空欄のままなら変更しない)`) と画面の構造に依存するステップを持つ。作り直すと e2e の台本も追随が要る。
- 依存は少ない (react・i18next・lucide-react)。チャート・UI ライブラリは無い。
- `RowStatus`・`GpuGroupSnapshot` などの型は Rust 側の構造体と対応している (`arbiter.generated.ts` は生成物。`api/types.ts` の `RowStatus`・`WindowRow`・`DemandRow` は手書き)。
- 「窓」は呼び手 (裏の処理を回すアプリ) と AI-Router の間の API の語でもある (`/v1/windows`・`X-AI-Window`・エラーコード `window_required` など。`docs/ai-router.md`)。管理画面の語を変えても、API・文書の語とは別になる。
- ホスト型 (`openai`・`anthropic`) と別の機械の 6 種は、今の表ではアイコンと 2 行目の説明以外に区別が出ない。`RowStatus.reach` は `row_reach(url)` が URL から決める (`core/src/config.rs:667`): ループバック=this_machine・私的なアドレス=other_node・公開=hosted_api。
- 日本語が既定 (`index.html` の `lang="ja"`、`i18n.ts` の最後の手段)。

# 自作バックエンドの PR に合わせた AI-Router 側の追従 (段 R4)

2026-11-16。方針は [admin-redesign-benchmark-multimodel-2026-11-16.md](../plan/open/admin-redesign-benchmark-multimodel-2026-11-16.md) の「R4」。根拠は調査メモ 4 本 ([tts-wrapper](../research/done/tts-wrapper-contract-gap-2026-11-15.md)・[hyperflow](../research/done/hyperflow-contract-gap-2026-11-15.md)・[qwenimage21-v100](../research/done/qwenimage21-v100-contract-gap-2026-11-15.md)・[yue2-v100](../research/done/yue2-v100-contract-gap-2026-11-15.md))。バックエンドの PR は未マージで、**AI-Router の docs と client を PR の実際の仕様に合わせた** (約束の側を PR に寄せた)。

## 共有の型を変えた (ai-chat・RAG-System が読む)

`apps/backend-rs/router/client/src/engines.rs` の `ImageEngines` に、省略できる欄 `steps: Option<Vec<u32>>`・`negative: Option<bool>`・`min_side: Option<u32>` を足した (`#[serde(default, skip_serializing_if = "Option::is_none")]`)。**答えの JSON は、エンジンが言わなければ今までと同じ** (`max_side`・`max_count` だけ)。ただし Rust の型として次の 2 つが変わる。

- 構造体リテラル `ImageEngines { max_side, max_count }` は、足した 3 欄が要るので書き直しが要る。
- 文字列の一覧を持つので `Copy` を外した。

依頼は `contract/src/engine.rs` と書いていたが、`GET /v1/engines` の型は `router/client` にある (contract の `engine.rs` は `EngineAbout`・`Voice` など)。ai-chat・RAG-System が `ai-router-client` を更新するときに見ること。

## 項目ごと

### 1. エンジンの 4xx を呼び手に届ける (`router/src/calls.rs`)

- `upstream_failed` は、エンジンの **`400` か `422` で、プロトコルの `error.code` が付いたもの** (client が書く行 `HTTP 400 invalid_request: <message>`) を、**`422 engine_rejected`** にし、エンジンの言葉を `error.detail` に `<code>: <message>` で入れる。それ以外 (`401`・`404`・`409`・`5xx`・code の無い 4xx・接続の失敗) は今までどおり `502 upstream_error` で、エンジンの言葉は答えに出ない。
- HTTP を 422 にした理由: 本体の形は合っていて、エンジンがその値を取れないだけ (意味の誤り) なので 422 が合い、ルーター自身の `400 invalid_*` (ルーターの検査) と見分けられる。`invalid_request` を `400` で通すと、ルーターの検査を通ったのに 400 になり、呼び手がルーターの誤りと取り違える。reference の誤りの表の流儀 (400 = 直さないと通らない・502 = 再試行) のうち、再試行 × で値を直す側。
- `detail` は 300 字まで・制御文字なし・URL とパスに見える語 (`://`・`/` 始まり・`~/`・`\`・`C:\`) は `<removed>` (プロトコルは message に URL・パスを入れないよう求めるが、エンジンは信じない)。
- `invalid_score` を別の code で通す案は、今 `upstream_failed` を通る音楽の経路が無いので入れなかった (下の「見つけたこと」)。
- 試験: `calls::refusal_tests` (2)・`image_api::an_engines_refusal_of_a_value_is_told_to_the_caller`。

### 2. hyperflow client

- ジョブの `code` (と `error` が `{code,message}` のオブジェクトで来たときの中の code) を読む。`HyperflowJob.code`。`await_job` の誤りを `JobEnd` (`OutOfMemory` か `Other`) にし、`video_job` が `out_of_memory` を `Failure::Code("out_of_memory")` にする (メッシュの 507 と同じ扱い。エンジンの言葉は答えに出ずログへ)。ほかの code・code なしは `engine_failed`。
- `429` + `Retry-After` を待つのは**元から実装済み** (調査メモの「変更は要らない」のとおり)。変えたのは、エンジンの誤りの本体 `{"error":{"code","message"}}` を `HTTP 429 queue_full: <message>` の 1 行に読むこと (期限切れの失敗の行に code と理由が入る)。
- 取得後に `DELETE /api/jobs/<id>` を送る (`Hyperflow::delete_job`、`video_job` が `fetch_output` の後に、取れなかったときも呼ぶ)。**どの答えも失敗にしない** (古い版の `404`・`405`・`409`・500・接続の失敗は無視)。失敗した・取り消したジョブの DELETE は送らない (PR のエンジンは失敗・取り消しのファイルを自分で消す)。
- 模擬 (`mock_hyperflow.rs`) を PR の形に: 誤りの本体は `{error:{code,message}}`、`/api/status` は `status`・`running`・`queue`・`max_queue`、ジョブの `error` (1 行) と `code` (`HyperflowBehavior::fail_code`)、`DELETE /api/jobs/<id>` (`no_delete`・`delete_fails`・動いていれば 409)。`cancelled` をプロセス終了の後にする (`stop_takes`) と `running`/`queue` は元から PR と同じだった。
- 試験: `hyperflow::tests` の 3 本 (code の読み分け・誤りの 1 行・DELETE の無視)、`video_job::tests` の 2 本 (out_of_memory の写し・DELETE と失敗しないこと)。

### 3. `fetch_output_into` の `Content-Type`

応答 (`Content-Type`) と `outputs[].content_type` の**両側**から `;` 以降を落として (小文字にして) 比べる (`heavy.rs` の `essence`)。以前は応答側だけ落としていた。試験: `heavy::tests::an_outputs_kind_is_compared_without_its_parameters` (模擬に `type_parameters`)。

### 4. tts-wrapper client

- `failure` は `error.message` を優先し (無ければ `detail`、配列なら最初の `msg`)、`error.code` があれば `HTTP 404 unknown_voice: <message>` の行にする。`says_no_voice`: `HTTP 404 unknown_voice` を声の誤りとし、`error` の無い古いラッパーのために「`HTTP 404:` で `style` を含む」も残す。**code が別の 404 は、message に `style` があっても声の誤りにしない**。
- `GET /engines` の `starting` を読み、`true` なら `busy: true`・`loaded: false`。起動中は `running: false` なので VOICEVOX の声は聞かない (元から)。
- 模擬 (`mock_tts_wrapper.rs`): `voicevox_starting`・`error_bodies` を足した。
- 試験: `tts_wrapper::tests` の 2 本。

### 5. `GET /v1/engines` の `image-gen`

- **どこから取れるか**: QwenImage の PR の API (`/api/ai/about` は `engine`・`version`・`model`・`license`・`credits`、`status` は `loaded`・`busy`・`vram_bytes`・`queued`・`engine`) には、受ける `steps`・`negative`・最小の辺を答える道が**無い**。エンジンの README の表に書いてあるだけ。そこで、`music-gen` の `GET /api/ai/music` と同じ作りの**任意の** `GET /api/ai/image` を約束に足した (`{"steps":[2,3,4],"negative":false,"min_side":64}`、どの欄も省いてよい、無ければ 404)。
- AI-Router は巡回で聞き (`AiService::image_capabilities`、404・405・失敗は「言わない」で、行は上がったまま)、`GET /v1/engines` の `image-gen` に、**答える全部の行が言うときだけ**出す (`steps` はどれかの行が受けるものの和、`negative` はどれかが効くか、`min_side` は最小)。1 行でも言わなければその欄は出ない。経路 (`Need::Picture`) は変えない。
- **QwenImage の PR はまだ `GET /api/ai/image` を持たない**ので、今のままでは欄は出ない。PR の側に足してもらう (steps `[2,3,4]`・negative `false`・min_side 64)。
- 試験: `heavy::tests::what_a_picture_engine_takes_...`・`engine_info::tests::what_the_picture_engines_say_...`・`engines.rs` の読み書き。

### 6. router が `image-gen` に `load` を送るか

**送っていない** (画像・音楽の生成は `engage` のあと `generate` だけ。`unload` が GPU を渡すときに出るだけ)。YuE2-V100 の調査メモの「`load` は使われない」は正しい。ベンチマーク (R2、`router/src/benchmark/measure.rs`) だけは時間を測る前に `load` を送り、`404` は `load_failed` になっていた。約束に「`load` は省いてよい」と書くので (docs の項目 7)、ベンチマークの `load` は **`404`・`405` を失敗にしない**ように変えた (R2 のファイルの 1 か所。試験 `an_engine_with_no_load_is_measured_all_the_same`、模擬に `no_load`)。通常の呼び出しは変えていない。

### 7. 文書

`docs/ai-service-protocols.md` (誤りの表に `invalid_score`・出力の取得の `404`・背後が落ちているときの HTTP・`engine_rejected`、状態の `load` 省略・`vram_bytes` の別プロセス・`busy`、tts-wrapper の `running`/`starting`・誤り本体の `error`/`detail`・WAV の形、hyperflow の欄の名前と `running`/`queue`/`code`/`cancelled`/`429`/DELETE/中央切り出し/out_of_memory、image-gen の `GET /api/ai/image`・行の上限はエンジン以下、music-gen の `invalid_score`・YuE2-V100 と `:18500` の層・`load` 省略・Content-Type のパラメータ)、`docs/backends/{tts-wrapper,hyperflow,image-gen,music-gen}.md`、`docs/api/reference.md` (誤りの表の `422 engine_rejected`・`/v1/engines` の欄・動画の `out_of_memory`)、`docs/api/quickstart-for-agents.md`、`docs/ai-router.md` (動画の失敗・向こうに残るもの・画像の失敗・`image-gen` の欄)。`admin.rs`・`admin_docs` は触っていない (R3 の担当)。

## 見つけたこと

- `ImageEngines` は `contract` でなく `router/client` にある (上)。
- 音楽の `400 invalid_score` を呼び手の job の code にする経路は無い: `compose` の開始の失敗は全部 `engine_failed` になる。調査メモ (yue2) の「`invalid_score` の責任」は、ルーターの解析器の話を含めて持ち越し。
- `await_job` の型を変えたので、R2 のベンチマーク (`measure.rs` の動画の 1 行) を `error.to_string()` に直した。
- HyperFlow の PR の `frames` の既定は 124、AI-Router の約束は 56 だが、AI-Router は `frames` をいつも送るので当たらない。

## 見られなかったこと

- 4 つの PR のバックエンドの実機 (GPU・ComfyUI・実エンジン)。client は模擬サーバーだけで確かめた。
- 本物の HyperFlow・QwenImage・YuE2-V100・tts-wrapper を向けた通し。調査メモの scratchpad の通し試験は、この変更の前の client のもの。
- `GET /api/ai/image` を答える実エンジン (まだ無い)。

# 重い AI サービスの約束 (tts・separation・image-gen・music-gen・yue2-turbo・tts-wrapper・triposr・hyperflow・haru-server)

バックエンドが、読み上げ・音源の分離・画像の生成・音楽の生成のエンジンと話す約束です。
エンジンを替える人は、この文書だけを読めば足りるように書いています。

この文書の「バックエンド」は、エンジンに要求を送る側のコードです。AI-Router の `ai_service_client` (`apps/backend-rs/core/src/ai_service_client/`) がそれで、利用者のファイルを音声や画像に直して渡す・楽譜を作るといった一部は、ジョブを頼む呼び手のアプリがします。ジョブの API で何を誰がするかは [ai-router.md の「ジョブ」](ai-router.md#ジョブ) にあります。

バックエンドはエンジンの名前を見ません。見るのは、エンドポイント表の行の `service` が
[deploy/ai-services.json](../deploy/ai-services.json) で属する**系統** (`family`) だけです。
同じ系統の約束で話すエンジンなら、表の行の URL を替えるだけで、バックエンドのコードは変わりません。

| 系統 | 何をするか | 形 | このリポジトリが動かすもの |
| --- | --- | --- | --- |
| `tts` | 文から音声 | 1 回の要求で返す | 最初のエンジンは Kokoro (ai-worker のモード) |
| `separation` | 録音を声・伴奏などに分ける | ジョブ | 最初のエンジンは python-audio-separator (ai-worker のモード) |
| `background-removal` | 画像の背景を消す | 1 回の要求で PNG を返す ([backends/birefnet.md](backends/birefnet.md)。状態・下ろす・誤りの形はこの文書の「共通」) | 最初のエンジンは BiRefNet (ai-worker のモード `birefnet`) |
| `image-gen` | プロンプトから画像 | ジョブ | 無い。別の機械に用意する |
| `music-gen` | タグと歌詞から音楽・楽譜 | ジョブ | 無い。別の機械に用意する |
| `yue2-turbo` | 同じく音楽・楽譜、音からのカバー | YuE2-Turbo の API そのもの | 無い。別の機械に用意する |
| `tts-wrapper` | VOICEVOX・COEIROINK で文から音声 | ラッパーの API そのもの (下の「自分の API で話すエンジン」) | 無い。別の機械に用意する |
| `triposr` | 画像から 3D のメッシュ | TripoSR の API そのもの。ジョブで包む | 無い。別の機械に用意する |
| `trellis2` | 画像から PBR テクスチャ付きの 3D メッシュ | TRELLIS.2 の非同期の API そのもの ([backends/trellis2.md](backends/trellis2.md)) | 無い。別の機械に用意する |
| `hyperflow` | プロンプト (と先頭の画像) から動画 | HyperFlow の API そのもの | 無い。別の機械に用意する |
| `haru-server` | 全二重の音声対話 (Haru-4B) | haru-server の API そのもの (HTTP と WebSocket。[backends/haru-server.md](backends/haru-server.md)) | 無い。別の機械に用意する |

音楽には系統が 2 つあります。

- `music-gen`: この文書の約束 (下の「`music-gen`」)。YuE2 単体の層 (公式の `yue2-infer` の `pipe.plan()` を直に使うもの、`:18500`) や、ComfyUI 上の YuE2 (`sskrc/YuE2-V100`。ComfyUI の前に立つ別プロセスの API が `:18500`)、秒で作るエンジン。
- `yue2-turbo`: YuE2-Turbo の API そのもの (下の「`yue2-turbo`」)。話し方が違うので別の系統で、この文書の他の節 (状態・ジョブ・誤り) は使いません。

チャットは 2 つを別の道具として出し、どちらを使うかはモデルが選びます。

方針は `docs/AI/plan/` の chat-features-2026-10-22.md の S と、yue2-music-backends-2026-10-29.md。

## 1 回で返すか、ジョブにするか

**読み上げは 1 回の要求で返し、分離と生成はジョブにする。** ジョブは、作る・様子を聞く・結果を取る・消すの 4 つの要求でできています。

ジョブにした理由は、出来上がりの質です。

- **進み具合を出せる。** 曲の生成は数分、長い録音の分離も分単位でかかります。利用者のジョブの画面とチャットのツールのカードに、何 % まで進んだかを出せます。1 回の要求で待つ形では、終わるまで何も分かりません。
- **取り消しが効く。** 取り消すと、バックエンドが `DELETE` を送り、エンジンは GPU の仕事をそこで止めます。1 回の要求の形では、接続を切っても、エンジンが気づかずに最後まで GPU を使い続けることがあります。その間、同じ GPU のグループの他の仕事は待たされます。
- **長い接続を持たない。** AI-Router や途中のプロキシの時間切れに、生成の長さが左右されません。
- **結果を 1 つずつ、上限付きで受け取れる。** 分離の stem や複数の画像を、ファイルごとに大きさの上限を決めて、ディスクへ直接書きます。

読み上げは 1 文ごとに数百ミリ秒で終わり、最初の音が早く出ることが大事なので、1 回の要求で返します。

## 共通

### つなぎ方と認証

- 鍵は、エンドポイント表の行の「API キー」です。行に鍵があれば、バックエンドはその行の URL への要求にだけ `Authorization: Bearer <鍵>` を付けます。鍵が空なら、認証のヘッダを何も付けません。
- 鍵を確かめるのはエンジンの前に立つもの (AI-Router) か、エンジン自身です。合わない要求は `401` で断ります。このリポジトリのエンジン (ai-worker のモードと whisper と埋め込みのサービス) は自分では鍵を確かめず、ループバックでだけ待ち受けます。別の機械からは AI-Router を通り、AI-Router がトークンを確かめます。同じ機械では、繋げる利用者を nftables が絞ります。
- エンジンは、要求の本文で受け取ったものだけを読みます。呼び出し元のファイルシステムを前提にしません (パスを受け取って読まない)。1 つの AI ノードを、複数のアプリやほかのサービスが使えるようにするためです。
- バックエンドはリダイレクトをたどりません。`3xx` は誤りとして扱います。

### 状態・読み込み・下ろす

今の AI サービス (ai-worker・whisper・埋め込みのサービス `ai-embedding`) と同じです。埋め込みのサービスも、同じ `/api/ai/{status,load,unload,about}` を話すので、AI-Router は埋め込みのモデルを、ほかのモデルと同じ規則 (使うときに載せ、アイドルと別のモデルの要求で下ろす) で扱います。違いは 3 つです: `status` に `"mode": "embedding"` と、子の `llama-server` が載っているかどうか (`loaded`) が出る・`unload` は進行中の要求が終わるのを待ってから子を止め (`409` で断らず、返ったときプロセスは無い)・`load` と最初の `POST /v1/embeddings` が子を起こす (数秒かかる)。`vram_bytes` は子が使っている量で、CPU で動かすときは `null` です。`/health`・`/v1/models` は持ちません。

この 3 つの要求の約束は、例が 1 つの JSON にあります: [ai-service-lifecycle.json](ai-service-lifecycle.json)。ai-worker (Python) の試験と、whisper サービスと埋め込みのサービス (Rust) の試験が、同じこの例で確かめます。実装は 2 つ (Python と Rust) のままです。約束を変えるときは、表とこの例を直します。

| 要求 | 応答 | 意味 |
| --- | --- | --- |
| `GET /api/ai/status` | `200 {"status": "ok", "loaded": bool, "busy": bool, "vram_bytes": int \| null, ...}` | モデルを載せているか、仕事中か、載せているモデルが GPU のメモリをどれだけ使っているか。**この要求でモデルを載せてはいけません** (15 秒ごとの死活の巡回が呼びます)。`busy` は、要求かジョブを処理している間 `true`。`vram_bytes` は、載っていて、機械が答えられるときだけ数 (ドライバが見せる、モデルを動かすプロセスの量。PID 名前空間の中のサービスは、モデルを載せる要求の前後でドライバの一覧を比べ、増えた 1 つのプロセスを自分として知る。モデルを別プロセスの推論サーバー (ComfyUI など) が持ち、その前に立つ層が API を話すときは、その推論サーバーが申告する量 (推定でよい。PyTorch の確保量など、やや少なくてよい) を使ってよい)、そうでなければ `null`。`busy` は、同じ GPU を使う他の呼び手の仕事を含めてよい (AI-Router からは見えない)。AI-Router の順番待ちが、予算に入るだけ同じグループに一緒に載せるために読む (なくても動く: そのときは 1 つずつ) |
| `POST /api/ai/load` | `200 {"status": "ok"}` | モデルを載せる (前もって温める)。載っていれば何もしない。**省いてよい**: AI-Router は、画像・音楽の生成の前に呼ばない (最初の `generate` が載せてよい)。呼ぶのはベンチマークだけで、`404`・`405` は気にしない |
| `POST /api/ai/unload` | `200 {"status": "ok"}` | モデルを下ろし、GPU のメモリを空ける。GPU のグループを別のサービスに渡すときに呼ばれる。ジョブの最中なら `409 busy` で断ってよい |
| `GET /api/ai/about` | `200` 下の形 | エンジンの名前・版・ライセンス・クレジット |

`about` の形:

```json
{
  "engine": "kokoro",
  "version": "0.9.4",
  "model": "hexgrad/Kokoro-82M",
  "license": "Apache-2.0",
  "credits": [{ "text": "Training data includes ... (CC BY 3.0)", "url": "https://..." }]
}
```

- `credits` は、画面の「クレジット」にそのまま出す行です。学習データの帰属のように、表示を求められるものを入れます。無ければ空の配列。
- `text` は 1 行 500 字まで、`credits` は 32 行まで。`url` は `https://` か `http://` で始まるものだけを、バックエンドがリンクにします。

### 誤り

`2xx` でない応答の本体は次の形にします。

```json
{ "error": { "code": "unsupported", "message": "unknown voice: jf_beta" } }
```

| HTTP | `code` | いつ |
| --- | --- | --- |
| 400 | `invalid_request` | 項目の形・範囲が違う |
| 401 | `unauthorized` | 鍵が無い・違う (鍵を確かめるエンジンだけ) |
| 404 | `not_found` | ジョブが無い (消した・期限が切れた)・`done` でないジョブの出力を取る・範囲外の `index` |
| 409 | `busy` | 別のジョブの最中で受けられない、ジョブの最中に `unload` が来た |
| 400 | `invalid_score` | 楽譜が方言に合わない・その楽譜からは作れない (`music-gen`。エンジンは入口の検査だけでよい) |
| 413 | `too_large` | 文・音声が上限より大きい |
| 415 | `unsupported_media` | 送られた音声が約束の形でない |
| 422 | `unsupported` | 知らない声・モデル・stem |
| 500 | `failed` | エンジンの中の失敗。エンジンの背後 (ComfyUI など、前に立つ層の後ろ) が落ちているときの `status`・`generate`・`unload` もこれ (`503` と `Retry-After` でもよい。バックエンドは HTTP の状態だけで「落ちている」と見る) |

- `message` は 1,000 字までの、人が読む説明です。バックエンドは記録に残し、利用者には要約を出します。サービスの場所 (URL・パス) を入れないでください。
- **エンジンの `400`・`422` で `code` があるもの** (範囲外の値・効かない `negative`・受けない `steps` など) は、同期の呼び出し (画像の生成・読み上げ) で、呼び手に `422 engine_rejected` と理由 (`error.detail`: `<code>: <message>`、300 字まで、URL・パスは `<removed>`) で届きます。それ以外の失敗は `502 upstream_error` で、エンジンの言葉は出ません。だから `message` には、何がなぜ受けられないかを書いてください。
- 本体が読めない誤りも、バックエンドは HTTP の状態だけで扱います。

### バックエンドが守る上限

エンジンからの応答は信じません。バックエンドは、どの応答も上限まで読み、形を確かめてから使います。上限を超えた応答は誤りとして捨てます。

| 応答 | 上限 |
| --- | --- |
| JSON (状態・about・声・モデル・ジョブ) | 1 MiB |
| 読み上げの WAV 1 つ | 32 MiB |
| 画像 1 枚 | 64 MiB |
| 音楽 1 曲 | 512 MiB |
| 楽譜 1 つ | 256 KiB |
| 採譜のイベント (JSON) 1 つ・MIDI 1 つ | 8 MiB |
| 分離の stem 1 つ | 送った WAV の 2 倍 + 1 MiB (32 bit の WAV で返してよい) |
| ジョブの出力の数 | 16 |

形の確かめ:

- 音声は、`Content-Type` と先頭のバイト列が合うものだけを受けます。WAV (`audio/wav`、`RIFF....WAVE`)・FLAC (`audio/flac`、`fLaC`)・MP3 (`audio/mpeg`、`ID3` かフレームの同期)・Ogg (`audio/ogg`、`OggS`)。そのあと、保存する前に ffmpeg で読めることを確かめます。
- 画像は PNG (`image/png`、PNG の署名) だけを受けます。保存する前に、デコードできて寸法が要求の内にあることを確かめます。
- 楽譜は `text/vnd.abc` (または `text/plain`) で、NUL を含まない UTF-8 だけを受けます。YuE2 の ABC の方言として読めるかは確かめません (楽譜を読む呼び手が確かめます)。エンジンの楽譜は直しません。

## ジョブ (separation・image-gen・music-gen)

### 流れ

1. 作る: 系統ごとの要求 (下) → `202 {"job": <ジョブ>}`
2. 様子を聞く: `GET /api/ai/jobs/{id}` → `200 <ジョブ>`。バックエンドは 1 秒ごとに聞きます。
3. 結果を取る: `state` が `done` になったら、`GET /api/ai/jobs/{id}/outputs/{index}` で 1 つずつ取ります。
4. 消す: `DELETE /api/ai/jobs/{id}` → `204`。終わったジョブの結果を取り終えたとき、取り消したとき、バックエンドが送ります。走っているジョブなら、エンジンはその場で GPU の仕事を止めて捨てます。

ジョブの形:

```json
{
  "id": "4f0c2a9e",
  "state": "running",
  "progress": 0.42,
  "stage": "separating",
  "error": null,
  "outputs": []
}
```

| 項目 | 意味 |
| --- | --- |
| `id` | `[A-Za-z0-9_-]` の 1〜64 字 |
| `state` | `queued`・`running`・`done`・`failed`・`cancelled` |
| `progress` | 0〜1 の進み具合。分からなければ `null` |
| `stage` | 今していること (人が読む、80 字まで)。無ければ `null` |
| `error` | `failed` のとき、誤りの節と同じ `{code, message}` |
| `outputs` | `done` のときだけ。`[{ "name": "vocals", "content_type": "audio/wav", "bytes": 52428800 }]` |
| `warnings` | 省いてよい。`done` のジョブの、利用者に伝えること `[{code, message}]` (8 つまで)。音楽の `truncated` (上限で切れた) など |

- `outputs` の `name` は `[a-z0-9_-]` の 1〜32 字です (分離なら stem の名前、画像なら `image-1` など)。バックエンドはファイル名の手がかりにだけ使います。
- 出力を取る要求の応答は、`Content-Type` と `Content-Length` を付け、本体にそのバイト列を入れます。`bytes` と食い違えば、バックエンドは誤りとして捨てます。`done` でないジョブの出力を取る・範囲外の `index` は `404 not_found` です。`outputs[].content_type` と応答の `Content-Type` は、パラメータ (`;` 以降) を落として比べます (どちらに付けてもよい。楽譜の `text/vnd.abc; charset=utf-8` はそのままの文字列で出してよい)。
- エンジンは同時に 1 つのジョブを走らせれば足ります。走っている間に来た次のジョブは、順に待たせるか `409 busy` で断ります。バックエンドは、同じ GPU のグループの中で 1 つずつ送ります。
- 終わったジョブ (`done`・`failed`・`cancelled`) は、少なくとも 15 分は残し、そのあとは消してかまいません。バックエンドが落ちて `DELETE` が来ないジョブも、こうして片づきます。

### `separation`: 音源の分離

- `GET /api/ai/models` → `200 {"models": [{"id": "UVR-MDX-NET-Inst_HQ_3", "label": "UVR-MDX-NET Inst HQ 3", "stems": ["vocals", "instrumental"]}]}`
  - エンジンが使えるモデルの一覧です。**先頭が既定のモデルです。** 行に管理者が許したモデルの一覧 (`allowed_models`) があり、バックエンドは許したもの以外を送りません。一覧が無い行は、先頭の 1 つだけを許したことになります。
- `POST /api/ai/separate` (`multipart/form-data`)
  - `options` (JSON の文字列): `{"model": "<id>", "stems": ["vocals", "instrumental"]}`。`stems` を省くと、モデルの全部の stem。
  - `audio` (ファイル): `audio/wav`。**バックエンドが ffmpeg で作った PCM の WAV** (16 bit・44.1 kHz・ステレオ) だけが届きます。利用者のファイル (mp4 など) の容れ物は届きません。エンジンはそれ以外の形を `415` で断ります。
  - 長い音声は、エンジンの中で区切って処理します (python-audio-separator の `chunk_duration`)。長さの上限はバックエンドの設定にあり、エンジンには上限の内のものしか届きません。
- 出力: stem ごとに 1 つ。`name` は stem の名前、形は WAV か FLAC。

### `image-gen`: 画像の生成

- `POST /api/ai/generate` (JSON)

  ```json
  { "prompt": "a lighthouse at dawn", "negative": null, "width": 1024, "height": 1024, "count": 1, "seed": null, "steps": null }
  ```

  | 項目 | 範囲 |
  | --- | --- |
  | `prompt` | 1〜4,000 字 |
  | `negative` | 4,000 字まで、または `null` |
  | `width`・`height` | 64〜4,096 の 16 の倍数。行の上限 (管理者が決める) の内に、バックエンドが切って送る |
  | `count` | 1〜8。行の上限の内 |
  | `seed` | 0〜2^32-1、または `null` (エンジンが決める) |
  | `steps` | 1〜200、または `null` (エンジンの既定) |

  エンジンが受けない値 (使えない寸法・効かない `negative`・受けない `steps` など) は `400 invalid_request` で断ります。黙って変えないでください。`message` に理由を書くと、呼び手に `422 engine_rejected` で届きます (誤りの節)。行の `max_image_side`・`max_images` は、エンジン自身の上限以下にします。
- 任意の `GET /api/ai/image` → `200 {"steps": [2, 3, 4], "negative": false, "min_side": 64, "image_input": true}`: エンジンが受けるもの (どの欄も省いてよい。省けば「言わない」)。`steps` は受ける値の一覧 (蒸留したモデルは少数)、`negative` は効くか、`min_side` は最小の辺 (64〜4,096 の 16 の倍数)、`image_input` は入力画像からも作れるか (省けば作れない)。無ければ `404` でよい。AI-Router は巡回で聞き、`GET /v1/engines` の `image-gen` (`steps`・`negative`・`min_side`・`image_input`) に出します。
- 入力画像付きの要求 (`image_input: true` のエンジンだけ): `POST /api/ai/generate` を `multipart/form-data` でも送ります。欄は `options` (上の JSON を文字列で。`strength`: 0 より大きく 1 以下、省けばエンジンの既定) と `image` (入力画像 1 つ)。画像は AI-Router の画像の子 (`ai_router_image`) が向きを直し、長辺を要求の長辺までにし、透明な所を白に合成した **PNG** です (子が無い機械では、呼び手の PNG・JPEG が 8 MiB までそのまま)。受けないエンジンは `400`・`422` で断ります。黙ってプロンプトだけで作らないでください。
- 出力: 画像ごとに 1 つ。`name` は `image-1` から順に、形は PNG。

### `music-gen`: 音楽の生成

サービス `music-gen` の行のエンジンです (YuE2 単体の層など)。手元の実装の例は `sskrc/YuE2-V100` (ComfyUI 上の YuE2。ComfyUI の前に立つ別プロセスの API が `:18500` で、鍵は行の API キー) です。公式の `yue2-infer` の `pipe.plan()` を直に使う単体の層 (`yue2` 0.1.5) とは別の実装で、同じ約束で話します。ACE-Step 1.5 の前に立つ層 (秒で作り、楽譜を扱わない) も同じ約束で話しますが、呼び手が名指せるように、別のサービス `ace-step` (family は `music-gen`) の行に置きます ([backends/ace-step.md](backends/ace-step.md))。

- `GET /api/ai/music` → `200` 下の形。エンジンが何をできるか。死活の巡回が `status` に続けて聞きます。**この要求でモデルを載せてはいけません。** 答えないエンジンは、この約束で話していないものとして使いません。

  ```json
  { "length": "lyrics", "max_seconds": 360, "score": "abc-yue2", "plans": ["full", "melody", "off"], "instrumental": false, "audio_input": false, "qualities": ["draft", "standard", "high"] }
  ```

  | 項目 | 意味 |
  | --- | --- |
  | `length` | `duration` = 要求の `duration` (秒) に従う。`lyrics` = 歌詞と楽譜で長さが決まり、`duration` を受けない。`capped` = 歌詞と楽譜で長さが決まり、`duration` (秒) を受けたらそこで止める (無ければエンジンの最長。歌詞が短ければ早く終わる) |
  | `max_seconds` | 作る最も長い曲 (秒、5〜3,600) |
  | `min_seconds` | 省いてよい。秒を受けるエンジン (`duration`・`capped`) が作る最も短い曲 (秒、5〜`max_seconds`)。省くと 5。バックエンドはこれより短い `duration` を送りません |
  | `score` | 楽譜の形。`null` = 楽譜を扱わない。`abc-yue2` = YuE2 の ABC の方言 (下) |
  | `plans` | 受ける `plan`。`score` が `null` なら空 |
  | `instrumental` | `lyrics: null` を受けて歌の無い曲を作るか。`false` のエンジンには `null` を送りません。楽譜を扱うエンジンなら、バックエンドが楽譜の歌の旋律を楽器へ移してから作らせます |
  | `audio_input` | 参照音声付きの要求 (下) を受けるか。`false` のエンジンには音声を付けません |
  | `qualities` | 省いてよい。受ける `quality` (下) の段。省く・空なら、バックエンドは `quality` の欄そのものを送りません |

- `POST /api/ai/generate` (JSON)

  ```json
  { "tags": "j-pop, female vocal, piano", "lyrics": "[verse]\n...", "duration": null, "seed": 42,
    "plan": "full", "score": null, "only_score": false }
  ```

  | 項目 | 範囲 |
  | --- | --- |
  | `tags` | 1〜2,000 字。ジャンル・楽器・声・言語・テンポ |
  | `lyrics` | 16,000 字まで。`null` は `instrumental` のエンジン、または `only_score: true` のときに送る |
  | `duration` | `length: "duration"` のエンジンには秒 (`min_seconds`〜`max_seconds`)。`length: "lyrics"` のエンジンには `null`。`length: "capped"` のエンジンには止める秒 (`min_seconds`〜`max_seconds`) か `null` |
  | `seed` | 0〜2^32-1。バックエンドがいつも決めて送る |
  | `plan` | `plans` のどれか、または `null` (エンジンの既定)。楽譜を扱わないエンジンには `null` |
  | `score` | 楽譜の文字列 (64,000 字まで) か `null`。渡すと、エンジンは楽譜を自分で書かずにこれに従う。`plan` が `full` か `melody` のときだけ |
  | `only_score` | `true` なら楽譜だけを作り、音を作らない。`score` と `plan: "off"` とは組めない |
  | `quality` | `qualities` を言うエンジンにだけ、呼び手が頼んだときだけ付ける (付けなければ欄が無い)。`draft` = 速さを取る・`standard` = エンジンのいつもの作り方 (欄が無いのと同じ)・`high` = 時間をかけて質を取る。段を何に当てるか (YuE2 の拡散のステップ数・サンプラーなど) はエンジンが決める。生の値 (`steps`・`cfg`・`temperature` など) は約束に無い (同じ系統に違うエンジンが並び、値の意味がエンジンごとに違うため) |

  `plan` と `score` の扱いの細かいところ:

  - 参照音声付きの要求 (下) で `plan` が `null` なら、楽譜を扱うエンジンの既定は `melody` です (YuE2 の推奨: 旋律だけを楽譜から取り、伴奏に自由度を残す)。`only_score: true` の採譜も同じなので、和音も要るなら `plan: "full"` を送ります。参照音声の無い要求の既定はエンジンが決めます (YuE2 は `full`)。
  - `plan: "melody"` に `score` を渡したときは、エンジンはその楽譜のコード記号 (`"Am7"` など) を外してから使ってかまいません (YuE2 の `cot="melody"` は自分では外さないため)。それ以外で、渡された楽譜を直しません。
  - `score` は `abc-yue2` (ABC) の文字列だけです。MIDI・JSON などの楽譜は渡せません (YuE2 は ABC しか読めません)。

  受けない組み合わせ (`lyrics` の空文字・空白だけ・知らない欄・`qualities` に無い `quality` も) は `400 invalid_request` で断ります。楽譜が方言に合わない・その楽譜からは作れないときは `400 invalid_score` で断ります。エンジンの検査は入口 (`K:` の行・`V: Vocal` が無い・NUL) だけでよく、ノードの中で落ちたものは `failed` のジョブにしてかまいません。黙って変えないでください。
- 参照音声付きの要求 (`audio_input: true` のエンジンだけ): `POST /api/ai/generate` を `multipart/form-data` でも送ります。欄は `options` (上の JSON を文字列で) と `audio` (参照音声ファイル 1 つ)。エンジンは音声を楽譜に起こして (YuE2 では SheetSage2) その楽譜で作り、出力の `score` は起こした楽譜です。`plan` が起こし方を兼ねます (`melody` = 旋律だけ、`full` = 和声も)。`score` とは組めませんし、`plan: "off"` とも組めません (どちらも `400 invalid_request`)。`only_score: true` なら起こした楽譜だけを返します。`lyrics: null` (instrumental のエンジン) と組めば、参照曲の旋律で歌の無い曲になります。音声の形は「形の確かめ」の音声の範囲 (WAV・FLAC・MP3・Ogg) で、大きさの上限はエンジンが決めます (超えたら `413 too_large`)。
- 出力:
  - `music`: 音。形は WAV・FLAC・MP3・Ogg のどれか。`only_score` のときは無い。
  - `score`: 楽譜。`text/vnd.abc; charset=utf-8`。楽譜を扱うエンジンで `plan` が `off` でないときは、必ず付ける。
- 曲や楽譜が上限で切れたら、ジョブの `warnings` に `{"code": "truncated", "message": "..."}` を入れます。
- 採譜の道 (下の「採譜の道」) は省いてよい部分です。それ以外の、この約束の外の道をエンジンが持つのはかまいませんが、バックエンドは呼びません。

### 採譜の道 (`music-gen`、省いてよい)

録音を楽譜に起こすだけの道です。ABC だけなら、参照音声付きの `POST /api/ai/generate` の `only_score: true` で足ります (上)。この道は、ABC に畳む前の**イベント (JSON)** と、それを書いた **MIDI** を作るためのものです。形は `sskrc/YuE2-V100` (`88014be`) の道そのものです。方針は AI-Router の `docs/AI/plan/` の music-gen-transcribe-formats-2026-12-14.md。

- `GET /api/ai/transcribe` → `200` 下の形。**この要求でモデルを載せてはいけません** (巡回が `GET /api/ai/music` に続けて聞きます)。道が無ければ `404` (そのエンジンには頼みません)。

  ```json
  { "score": "abc-yue2", "modes": ["melody", "full"], "formats": ["all", "abc", "json", "midi"], "input": "multipart/form-data", "max_bytes": 67108864, "max_files": 8 }
  ```

  バックエンドが読むのは `formats` だけです。知らない値は読み飛ばします (答え全体は捨てません)。ほかの欄 (`defaults` など) はあってよく、読みません。
- `POST /api/ai/transcribe` (`multipart/form-data`) → `202 {"job": <ジョブ>}`。ジョブの様子・出力・消すは、ほかのジョブと同じ道です。欄:
  - `audio`: 録音のファイル 1 つ (バックエンドは 24 kHz・モノラルの FLAC にして 1 つだけ送ります)。
  - `mode`: `melody` (旋律だけ) か `full` (旋律とコード記号)。ABC にだけ効きます。バックエンドは呼び手の `plan`、無ければ `full` を**いつも**送ります。
  - `format`: `abc`・`json`・`midi`・`all` (3 つとも)。バックエンドは**いつも**送ります (エンジンの既定は当てにしません)。
- 出力は、名前でなく **`content_type` で見分けます** (YuE2-V100 は `format: midi` の 1 つも `score` と名づけます)。
  - `text/vnd.abc; charset=utf-8`: ABC の楽譜 (上の楽譜と同じ確かめ、256 KiB まで)。
  - `application/json`: イベント。UTF-8 で、オブジェクトとして読め、`notes` が配列であること。8 MiB まで。YuE2-V100 の形は `{"duration", "beats": [{time, eighth_position, meter}], "keys": [{start, end, key}], "chords": [{start, end, chord}], "structure": [{start, end, label}], "notes": [{start, end, pitch, track}]}` (時刻は秒。同時に鳴る音・重なりを削らない)。バックエンドは中身を直さず、そのまま呼び手に渡します。
  - `audio/midi`: 標準 MIDI ファイル (`MThd` で始まる)。8 MiB まで。
  - `format: all` ならこの 3 つ。どれも同じ録音から起こしたものです。
- 限界: YuE2-V100 の SheetSage2 が起こすのは、旋律 2 本 (`Vocal`・`Ins`)・コード・調・構造・拍だけです。ベース・ドラム・伴奏の和音は、どの形でも出ません。

### 楽譜の方言 (`abc-yue2`)

YuE2 が書き、読む ABC 記譜法の方言です。正本は YuE2 のスキルの
[abc-editing.md](https://github.com/multimodal-art-projection/YuE/blob/main/skills/yue2-music/references/abc-editing.md)
と `abc_tools.py` です。

- 声は `Vocal` と `Ins` の 2 つで、どちらも単旋律です。和音の記号 (`"Am7"`) は `Vocal` に書きます。
- `% verse` などの注釈が曲の区切りです。歌詞は楽譜に入れず、`lyrics` で渡します。
- 臨時記号は、音名ごとにオクターブをまたいで、小節の終わりまで効きます。
- AI-Router は、送る楽譜の長さ (1〜64,000 字) だけを確かめ、この方言として読めるかは見ません。確かめるのは、楽譜を作る・読む呼び手です (`router/src/job_api.rs`・`core/src/ai_service_client/heavy.rs`)。
- フォルダに保存する楽譜には、`X:` の行より前に、作ったときの要求を `%` の注釈で書きます。ABC では `X:` より前は曲の外です。この注釈を書くのは、楽譜を保存する呼び手です。AI-Router は楽譜の中身を直さず、`X:` より前を落とすこともしません (長さを見て、そのままエンジンに送ります)。

### `yue2-turbo`: YuE2-Turbo の API

系統 `yue2-turbo` の行 (サービス `yue2-turbo`) には、バックエンドは
[YuE2-Turbo](https://github.com/NoizAI/YuE2-Turbo) (コミット 7c88813b) の API で話します。
この約束の他の節 (状態・ジョブ・誤りの形) は使いません。

- **鍵**: 行の「API キー」を `Authorization: Bearer` で送ります。Turbo の `YUE2_API_KEY` (16 字以上) と同じ値にします。
- **使う道**:

  | 道 | 使い方 |
  | --- | --- |
  | `GET /internal/load` | 死活。`ready` が `true` なら使える。鍵の誤りもここで分かる |
  | `POST /v1/jobs` | 曲を作る。`style` (= `tags`)・`lyrics`・`cot` (= `plan`)・`seed`・`abc` (= `score`)・`n` (1 か 2)。`cfg_scale` は送らない |
  | `POST /v1/covers` | 音からのカバー (multipart)。`audio`・`style`・`lyrics`・`seed` |
  | `GET /v1/jobs/{id}` | 1 秒ごとに様子を聞く |
  | `POST /v1/jobs/{id}/cancel` | 取り消す |
  | `GET /v1/jobs/{id}/audio`・`/score` | FLAC と楽譜を取る |

- **`Idempotency-Key`** に利用者のジョブの id を入れます。送り直しても、Turbo で二重のジョブになりません。
- **`429`・`503`** は `Retry-After` だけ待って送り直します。
- **状態**: `succeeded` は成功、`truncated` は成功して「上限で切れた」と添える、`failed` は `error.code` を言葉にして失敗、`cancelled` は取り消し。`n: 2` の組の `partial_failed` は、できた方を渡して失敗を添えます。
- **カバーの音**は、バックエンドが ffmpeg で 24 kHz・モノラルの FLAC にして送ります (40 MiB まで)。Turbo の中の SheetSage2 は、どの入力もこの形に直してから読みます。
- **下ろさない**: Turbo には重みを下ろす道がありません。バックエンドは `yue2-turbo` の行の GPU のグループを下ろさず、共有で並べて送ります。そのため、`yue2-turbo` の行のグループに他のサービスを置くと、設定の検査で断ります。
- **消さない**: Turbo にはジョブを消す道がありません。作ったものと受けた音は、Turbo の設定 (既定 24 時間・5 GiB) で片づきます。

## 自分の API で話すエンジン (tts-wrapper・triposr・hyperflow・haru-server)

次の 4 つの系統は、この文書の約束ではなく、**エンジンの API そのもの**で話します (`yue2-turbo` と同じ考え方。方針は new-backends-2026-11-15.md)。4 つとも別の機械で動かし、このリポジトリは入れも起こしもしません。共通の決めは次のとおりです。節は、段 T1・M1・V1 が書きました。呼び手から見た使い方は [ai-router.md の「別の機械のエンジン」](ai-router.md#別の機械のエンジン-tts-wrappertriposrtrellis2hyperflow)です。

- 行の「API キー」があれば、**`X-API-Key`** で行の URL にだけ送ります (4 つのエンジンはどれもこれを読みます。ほかの系統の `Authorization: Bearer` は変わりません)。
- 行の URL は**ループバックか私的アドレス**だけです。鍵があっても、公開アドレスの URL は設定の検査が断ります (`needs_private_address`)。TLS のプロキシを置くなら、その私的な名前を書きます。
- エンジンからの応答は信じません (上限まで読み、形を確かめます)。

### `tts-wrapper`: VOICEVOX・COEIROINK のラッパー

系統 `tts-wrapper` の行 (サービス `tts-wrapper`) には、バックエンドは VOICEVOX と COEIROINK を 1 つの HTTP API で扱う**ラッパー** (既定のポート 50031) の API で話します。種類は `tts` で、呼び出しは既存の **`POST /v1/audio/speech`** と、`GET /v1/engines` の声の一覧です。新しい口は足しません。

- **鍵**: 行の「API キー」を **`X-API-Key`** で行の URL にだけ送ります (ラッパーの `TTS_API_KEY` と同じ値)。鍵が無い行は何も付けません。リダイレクトは辿りません。
- **使う道**:

  | 道 | 使い方 |
  | --- | --- |
  | `GET /health` | 死活。認証不要・エンジンを起動しない。`{"ok": true}` なら上がっている |
  | `GET /engines` | どのエンジンが動いているか・処理中の数 (`busy`・`loaded` に写す)。**`running` は、そのエンジンが要求に答えられるときだけ `true`** (プロセスを作っただけ・起動の待ち中は `false`。`true` と言うと、巡回が答えない VOICEVOX の声を聞きに行って `502` になる)。任意の `starting` が `true` なら `busy`・`loaded: false` と読む (起動の待ち中も `inflight` に数える)。RSS だけで VRAM は言わないので、大きさは arbiter に渡さない。鍵を断られたら「API キーを断られた」と言って下がる |
  | `GET /speakers?engine=coeiroink` | COEIROINK の声。ディスクから読むので何も起動しない。巡回のたびに聞く |
  | `GET /speakers?engine=voicevox` | VOICEVOX の声。**起動してしまう**ので、`GET /engines` が `running` のときだけ聞く |
  | `POST /tts` | 読み上げ。`text`・`voice`・`speed` を送り、呼び手が `POST /v1/audio/speech` で頼んだときは `pitch`・`intonation`・`volume`・`pre_phoneme_length`・`post_phoneme_length`・`kana` も送る (ほかは既定)。WAV を 1 つ返す |
  | `POST /unload` | 動いているエンジンを止める。`force` は付けない |
  | `POST /tts/stream` | 読み上げを作りながら流す (任意)。呼び手が `stream: true` を付けたときだけ |
  | `POST /kana` | 文の既定の読みとアクセント (任意)。呼び手の `POST /v1/audio/accent-phrases` のとき |
  | `/raw/voicevox/{accent_phrases,mora_data,synthesis,speaker_info}`・`/raw/coeiroink/v1/{speakers,speaker_policy}` | エンジンの API の中継 (任意)。VOICEVOX の声の高さと長さ・アクセント句からの合成・話者の画像と規約のときだけ。エンジンを起動する |

  ほかの `/raw/*` は使いません。どの任意の道も、無ければそれを使う要求だけが `502 upstream_error` になります。長い文は、バックエンドが文で区切って 1 つずつ読み、1 つの WAV に繋ぎます (`speech_text`)。アクセントと話者の画像の道の約束は [backends/tts-wrapper.md](backends/tts-wrapper.md) の「アクセントと話者の画像」。

- **声の `id`**: ラッパーの `voicevox:3` を **`voicevox.3`**、`coeiroink:<uuid>:<スタイル>` と `coeiroink:<スタイル>` を **`coeiroink.<スタイル>`** と書きます (`Voice.id` に `:` が無いため。COEIROINK のスタイル番号はキャラの間で一意)。`name` は `<話者名> (<スタイル名>)` を 64 字まで、`lang` は `ja`。VOICEVOX の歌のスタイル (`type` が `talk` でないもの) は出しません。声は最大 2,000 件で、100 件を超えても (VOICEVOX と COEIROINK の全部) 同じ道で出ます。並びは COEIROINK が先です (VOICEVOX が動いているかで先頭の声が変わらないため)。
- **VOICEVOX の声の写し**: ラッパーは `GET /speakers` で VOICEVOX を起動します。巡回 (15 秒ごと) がこれを聞くと、arbiter の外で GPU を使い続けるので、**VOICEVOX が動いている間だけ**聞き、**最後の答えをメモリに覚えます** (行の URL ごと)。動いていない間は覚えた分を出します。再起動のあと一度も聞けていない間は COEIROINK の声だけが出ます。
- **`voicevox.<数>` の形の声**: 読み上げの要求の `voice` が `voicevox.<数>` (数は 10 桁までの `u32`。符号と先頭の 0 は断ります。`voicevox.3` の 1 通りの綴りだけ) なら、一覧に無くても**形の検査だけで通し**、一覧を聞かずにラッパーへ送ります (VOICEVOX が起動します)。ラッパーの `404` のうち、**`error.code` が `unknown_voice`** のもの (`error` の無い古いラッパーは `detail` に `style` を含むもの) だけ `400 unknown_voice` です (`error.code` が別の `404` は、`style` と言っていても声の誤りではない。ほかの `404` と `422` のうち code が無いものは `502 upstream_error`。`400`・`422` で code があるもの、例えば範囲外の `text`・`speed` は `422 engine_rejected` と理由)。ただし `error.code` が `invalid_kana` の `422` (kana: true の記法が読めない) は、記法の誤りとして呼び手へ `422 invalid_kana` で返します (ラッパーの `detail.problems` を確かめて、`error.problems` に `[{"position", "character", "reason"}]` で、`error.detail` に 1 行の文で入れます。`position` は 0 始まりの文字の位置、`reason` は `accent_notfound` などの短い語。100 件まで)。この形でも `coeiroink.<数>` でもない声が一覧に無いときも `400 unknown_voice`。行を選ぶときも、この形の声は `tts-wrapper` の行が引き受けます。
- **`about`**: ラッパーは答えないので、バックエンドが作ります。`engine: "tts-wrapper"`、`credits` は VOICEVOX と COEIROINK の公式 URL の 2 行と、「キャラクターごとの利用規約がある。選んだ人と生成物を使う人の責任」の 1 行です。
- **利用規約は呼び手の責任**: VOICEVOX・COEIROINK のキャラクターごとの利用規約 (クレジットの表記・商用の可否・用途の制限) は、キャラによって違い、AI-Router は一律には扱えず、**判断しません**。クレジットを要求の側で足すことも、声を断ることもしません。声を選び、できた音を使う側 (呼び手と運用者) が、キャラごとの規約を読んで従います。行の `license_note` (管理者の言葉) に、使ってよい声の範囲や表記の約束を書いておけます。
- **誤りの本体**: ラッパーは `{"detail": ..., "error": {"code", "message"}}` の両方を返します。`detail` は FastAPI の形 (文字列、または入力の検査では `[{"msg": ...}]`)、`error` は共通の誤りの形です。バックエンドは `error.message` を先に読み (無ければ `detail`)、`error.code` があれば `HTTP <状態> <code>: <message>` の 1 行にします。`detail` だけの古いラッパーも読めます。
- **応答の WAV**: 16 bit・1〜2 チャンネル・8〜192 kHz の PCM で、`fmt ` が RIFF の直後、RIFF の長さが実長以下 (ストリーム用の `0xFFFFFFFF` は不可)、32 MiB まで。1 回の読み上げの全ての片は同じ形 (ラッパーの既定は 24 kHz・モノラル)。
- **エンジンの起動の時間**: 読み上げの最初の 1 片は、エンジンの起動 (最大 120 秒) の分だけ長く待ちます (240 秒)。2 片目からは 120 秒です。
- **COEIROINK が無い構成**: COEIROINK の一覧が取れなくても、VOICEVOX の声が出せるとき (動いているか、写しがあるとき) はそれが答えです。どちらの声も出ず、一方が失敗したときだけ、その失敗が答えです。
- **GPU**: ラッパーは VRAM を言いません。GPU 版 (`*_DEVICE=gpu`) の行は GPU のグループに、CPU 版の行は**専用のグループ** (例 `voice-cpu`) に入れると、順番待ちの相手になりません (グループは管理者が決めます)。下ろすのは `POST /unload` で、**`409` (他の呼び手が使っている) は 5 秒おきに最大 3 回やり直し**、それでもだめなら諦めます。
- **信じない**: 応答はどれも上限まで読みます (声の一覧は 4 MiB・ほかは 1 MiB・音は 32 MiB)。声の番号は `u32` に収まる数だけ・同じ番号は 1 つ・名前は前後の空白を除いて 64 字に切り、見えない文字 (制御文字・行と段落の区切り・向きを変える文字や幅の無い文字などの書式文字) を除き、何も残らない名前の声は出しません。音は、`Content-Type` が WAV で、先頭が `RIFF`・`WAVE`・`fmt `、16 bit の PCM (1〜2 チャンネル)、RIFF の長さが受けた大きさに収まるものだけです (`0xFFFFFFFF` の流れ用のヘッダは断ります)。入力の文は 1〜1,000 字・速さは 0.5〜2.0・pitch は −1〜1・intonation と volume は 0〜4 を、送る前に検べます。
- **ラッパーだけの欄**: `pitch`・`intonation`・`volume`・`pre_phoneme_length`・`post_phoneme_length`・`kana` はラッパーの行だけに送ります。ほかのエンジン (`tts` の約束) の行に頼まれたときは送らず、呼び手への応答の `X-AI-Ignored` に書きます。`kana: true` の文は切らずに 1 片で送ります。受ける欄と範囲は `GET /v1/engines` の `tts.params` に出します。

### `triposr`: 画像から 3D のメッシュ

系統 `triposr` の行 (サービス `triposr`、種類 `mesh-gen`) には、バックエンドは TripoSR の `api_server.py` の API で話します。呼び手が使うのは `POST /v1/jobs` の `kind: "mesh"` だけで、バックエンドが TripoSR の同期の `POST /generate` をジョブで包みます。行の URL は `http://<機械>:8000` (TripoSR の既定は `127.0.0.1` なので、向こうで `--host` を変えます)。鍵は行の「API キー」を `X-API-Key` で送ります (向こうの `TRIPOSR_API_KEY`)。

- **使う道**:

  | 道 | 使い方 |
  | --- | --- |
  | `GET /status` | 死活。`model_on_gpu` が `loaded`。`vram_reserved_mb` (MiB) は `model_on_gpu` のときだけ、モデルの大きさとして順番待ちに渡す (名前からの推測で、**実機の確認はまだ**) |
  | `POST /generate` | メッシュを作る (multipart)。`image`・`format`・`mc_resolution`・`remove_background`・`foreground_ratio`。1 本の接続を答えが来るまで開けておく (時間切れ 330 秒) |
  | `POST /unload` | 下ろす (`full` は付けない: モデルは RAM へ退く)。推論中は終わるまで答えない (時間切れ 120 秒) |

- **ジョブ `mesh`**: 入力は画像が必須 (part `input`)。`params` は `format` (`glb` 既定・`obj`)・`mc_resolution` (32〜320、既定 256)・`remove_background` (既定 真)・`foreground_ratio` (0.5〜1.0、既定 0.85)。エンジンが取れない値・知らない名前・型の違いは、頼むときに `400 invalid_params`。`engine` を名指すと `400 invalid_engine`。進み具合は無く、`stage` は `uploading`・`generating`・`receiving`。出力は 1 つ、`mesh.glb` (`model/gltf-binary`) か `mesh.obj` (`model/obj`。TripoSR は `text/plain` と言うが、保存の型はバックエンドが決める)。
- **画像は子が整える**: バックエンドは呼び手の画像を読みません。`ai_router_image` (子) が読んで、向きを直し、長辺を 2,048 以内にして **PNG** に書き直したものを送ります (`copy --format png`)。エンジンの PIL・rembg には呼び手のバイトが届きません。透明の扱い: `remove_background` が真 (既定) のときは、rembg が透明を使えるので **RGBA のまま** (どこも不透明な alpha は中身が無いので付けず、RGB)。偽のときは、透明な部分の下の色をエンジンが読んでしまうので、**灰 (128) に合成した 8 ビット RGB** にします (TripoSR 自身も背景を灰で埋めます)。縮めるときは、alpha を残す経路は **前乗算してから縮めて戻し**、灰に合成する経路は **合成してから縮める** (どちらも、透明な縁の下の色が縁を暗くしません)。エンジンの文書は alpha の読み方を書いていないので、これは筋からの決めで、**本物での確認はまだ**です。画素数・辺・メモリの上限は子が持ちます。画像として読めない・大きすぎるときは、**ジョブを頼むときに** `400 unreadable_image`・`400 image_too_large` (待たせません)。画像を読む子が入っていない機械では `503 model_down` です。
- **割り切り (子の変換は順番を取ってから)**: 子の変換 (数秒) は、ジョブが行の順番 (`Engaged`) を取ってから走るので、そのあいだ同じ行の次のジョブは待ちます。事前の検査 (上) で読めない画像は弾くので、残るのは時間だけです。変換を順番の前に出すには、全部のジョブの種類の実行の流れを変えるので、しません。
- **取り消しても手放さない**: 接続を切っても TripoSR の推論は止まらず、ロックを持ち続けます。そこで、呼び手が接続を切ってジョブが取り消されても、作業ファイルと出力は即座に消えますが、**行の枠とモデルの使用は、エンジンへの要求が返る (答え・切断・時間切れ) まで手放しません**。同じ行の次のジョブや同じ GPU の別のモデルは、その後に始まります。要求を送る前に消したジョブは、何も送りません。
- **応答が無いときも手放さない**: 要求が 330 秒で時間切れになったり、エンジンの応答が始まる前に接続が切れたりしても、エンジンが推論中のことがあります (ロックを持ったまま)。そのときバックエンドは、`POST /unload` (推論が終わるまで答えない) を最大 10 分待ってから、順番を手放します。待っても終わらなかったエンジンは、ログに残して諦めます。モデルは RAM へ退きます。**応答が始まったあと**は、エンジンは推論を終えているので待ちません: 本文が遅い (時間切れ)・途中で切れる・HTTP の誤り・形の違う出力は、そのまま失敗です (遅い転送のためにモデルを RAM へ退かせません)。接続できなかったときも、何にも届いていないので待ちません。
- **待っているあいだは down にしない**: `/status` が推論中に答えないエンジンでも、**バックエンド自身がその行に要求を開けているあいだ**は、行を「動いていて忙しい」と見ます (次のジョブは `503 model_down` でなく、行の順番を待ちます。`GET /v1/capabilities` とモデルの一覧の表も同じです)。保持の間に始まった巡回が、保持が切れたあとに終わるときも、その巡回の「down」は 1 回だけ信じません (エンジンが巡回の問いを待たせたかもしれないため)。次の巡回からは見つけたとおりです。
- **失敗**: 507 (CUDA メモリ不足) は `out_of_memory`。`mc_resolution` を自動で下げて送り直すことはしません (出来上がりが変わるため。呼び手が下げて頼み直す)。そのほかのエンジンの失敗・不正な出力は `engine_failed` (エンジンの言葉は答えに出さず、ログに行の id と一緒に残す)。
- **エンジンの言葉を信じない**:
  - 出力は **256 MiB** まで (`[files] max_file_mb` が小さければそちら)。それ以上は読まず、`Content-Length` が言う長さは受け取った長さと照らす。
  - `Content-Type` は、glb が `model/gltf-binary`、obj が `text/plain` (または `model/obj`) のときだけ受ける。
  - glb は先頭が `glTF`・版 2・ヘッダの全長が受け取った大きさで、チャンク (4 の倍数・16 個まで) を最後までたどってちょうど全長になり、最初が空でない `JSON` チャンク (64 MiB まで・JSON の文法として正しい)。obj は NUL なし・UTF-8・1 行 64 KiB 以内・2,400 万行以内で、各行が obj の文 (`v`・`vn`・`vt`・`f`・`l`・`p`・`o`・`g`・`s`・`usemtl`・`mtllib`・コメント) と数の形で、`usemtl`・`mtllib` の語は英数と `._-` だけ (`/`・`..` なし)、頂点と面が 1 つ以上。形が違えば捨てる。エンジンの言葉をログに出すときは、制御文字を空白にして 1 行にします。
  - `/status` は 1 MiB まで。メモリの大きさは、有限で 0 より大きく 1 TiB 以下のときだけ。
- **向こうの機械の仕事**: 鍵を設定し (`--no-auth` にしない)、`--host` を AI-Router の機械から届くアドレスにし、ファイアウォールで AI-Router の機械のアドレスだけを通します。TripoSR は HTTPS ではなく、認証は鍵 1 つだけです。
- **ライセンス**: TripoSR は MIT。

### `hyperflow`: 動画 (映像と音声)

種類は `video-gen`、呼び出しは `POST /v1/jobs` の `kind: "video"` です。HyperFlow H3 Flash (MiniMax-H3 の小型版、映像と音声を同時に作る) の WebUI サーバー (`:7861`) の API をそのまま話します。**行の URL は `http://<機械>:7861`**、行に「API キー」(`H3UI_API_KEY`) を書き、向こうの機械では AI-Router の機械のアドレスからの接続だけを通してください。コードは `core/src/ai_service_client/hyperflow.rs`、ジョブは `router/src/video_job.rs` です。

**メモリ不足**: ジョブの `code` が `out_of_memory` なら、呼び手のジョブは `out_of_memory` で終わります (`triposr` の `507` と同じ。短く・小さくして頼み直す)。ほかの `code` と `code` の無い失敗は `engine_failed` です。

**ジョブ**: 入力 (part `input`) は先頭の画像で、**あっても無くてもかまいません** (あれば `i2v`、なければ `t2v`。`flf2v` と `ref` は頼めません)。`engine` を名指すと `invalid_engine` です。`params` は次のとおりで、エンジンは値の一覧を答えないので、この文書の値を AI-Router が持ち、頼む前に検べます (`GET /v1/engines` の `video-gen` が同じ値を答えます)。

| `params` | 値 | 誤りの code |
| --- | --- | --- |
| `prompt` | 必須。空白だけは不可、2,000 字まで | `invalid_prompt` |
| `steps` | 4 か 6 (既定 4) | `invalid_steps` |
| `frames` | 56・73・90・107・124 (既定 56)。24 fps。行の `max_duration` (秒、既定 6) × 24 以下 | `invalid_frames` |
| `res` | `640x352`・`704x384`・`864x480`・`1056x576`・`1344x768` (既定 `864x480`) | `invalid_res` |
| `seed` | 0〜2147483647 (省略で乱数) | `invalid_seed` |

ほかの欄・型の違いは `invalid_params` です。出力は 1 つ、`video.webm` (`video/webm`、`kind: "video"`) です。進み具合は 1 秒ごとに聞いたエンジンの値で、段は `preparing` (画像あり)・`generating`・`receiving` です。先頭の画像は、画像の子 (`ai_router_image`) が向き・大きさ (長辺は `res` の長辺まで)・形式を整えた JPEG にして base64 で送ります (8 MiB まで)。**子が無い機械**では PNG・JPEG だけがそのまま通り、画素数は子の `check` と同じ上限 (`[upscale] max_megapixels`、既定 24) をヘッダから読んで検べます。ジョブを頼むときに、読めない画像は `unreadable_image`、大きすぎる (画素数・8 MiB) 画像は `image_too_large`、PNG・JPEG 以外は `unsupported_image` の 400 で断ります (待ってから `conversion_failed` で失敗にはしません)。エンジンは、受けた先頭の画像を出力の解像度に**中央を切り出して**合わせます (縦横比が `res` と違うと端が切れます)。AI-Router は切りません。

**道** (エンジンのもの): `POST /api/jobs` → `202 {"id"}`、`GET /api/jobs/<id>` (`state` が `queued`・`running`・`done`・`error`・`cancelled`、`progress`、`error`、完了で `url`)、`GET /api/jobs` (直近 20 件)、`POST /api/jobs/<id>/cancel`、`GET /api/status` (死活)、`POST /api/offload`、`GET /out/<id>.webm`。**応答の欄の名前は、エンジンの README (`sskrc/HyperFlow-H3-Flash-V100` の「AI-Router から呼ぶときの API」) のとおりです** (本物の sd-cli・GPU では見ていません)。
- `GET /api/status`: `running` (真偽値。ジョブが動いている) と `queue` (待っている数)。軽くすること (毎回の巡回が呼ぶ)。
- ジョブ: `state` (`status` でも読む)・`progress` (0〜1 の小数だけを割合と読み、整数は読まない)・`error` (失敗の理由の 1 行)・`code` (失敗の種類: `out_of_memory`・`timeout`・`invalid_input`・`failed`)・`url`。
- **`cancelled` は、処理 (`sd-cli`) のプロセスと VRAM が無くなってから**にします。止まるまでは `running` のままです (待ちのジョブはすぐ `cancelled`)。
- キューが満杯のときは `429` と `Retry-After` です (`400` ではない。`400` だと AI-Router のジョブは待たずに失敗します)。
- 誤りの本体は共通の `{"error": {"code", "message"}}` です (`HTTP <状態> <code>: <message>` として記録します)。
- `DELETE /api/jobs/<id>` (任意): 終わったジョブの記録と出力を消します。AI-Router は動画を取ったあとに呼び、答えは無視します。

**守ること**:

- **出力の道を信じない (SSRF)**。エンジンが返す `url` は、**そのジョブの `/out/<ジョブの id>.webm` と 1 バイトも違わないときだけ**取ります。絶対 URL・`//ホスト`・別のスキーム・`..`・クエリ・別のジョブのファイル (エンジンは他の呼び手と共有されうる) は、どれも `engine_failed` で、何も取りに行きません。取りに行くのは行の URL に結んだ道だけ (鍵もそこだけ)。リダイレクトは辿りません。
- **出力の形を信じない**。`200` で長さを言い、512 MiB 以下で、言った長さちょうどに届き、先頭が EBML の WebM (`DocType` が `webm` か `matroska`) で、**ffprobe (変換の子) が WebM・Matroska として読め、映像の流れがある**ときだけ、仮置きに入れます。長さが無い・超える・足りない・途中で切れる・形が違うときは `engine_failed` で、書きかけは消します。
- **開始の答えが届かないときは、二重に開始しない**。エンジンには「同じ要求」を見分ける鍵が無く、答えが届かなかったジョブは誰も追えないまま動き続けます (数分から 12 分、GPU を使う)。そこで、開始の前にエンジンの直近のジョブ (`GET /api/jobs`) を読み、**要求が届いたかもしれないのに id を受け取れなかったとき** (接続は張れたが応答が途切れた・時間切れ・成功の応答なのに id が無い/形が違う) だけ、もう一度読んで、**前に無く今ある `queued`/`running` のジョブが 1 つだけならそれを取り消し、止まるまで待ち**、ジョブは `engine_failed` で終わります。一覧がジョブの `prompt`・`seed` を言うエンジンなら、頼んだ値と合わないジョブは数えません (言わないエンジンでは突き合わせられません)。2 つ以上 (同じ瞬間の他の呼び手)・読めない・前を読めていない・取り消しの POST が失敗したときは、**何も取り消さず**、ログに「ジョブが残っているかもしれない」と書いて終わります。完全には防げません。**「作っていない」と確かな失敗は調べません**: 接続できない・リクエストを組み立てられない・`3xx`・`4xx` (エンジンの「いいえ」)・`5xx` は、他の呼び手のジョブを自分のものと取り違えないよう、取り消しもしません。`429` と `503` も「作っていない」と見て、`Retry-After` (1 秒以上・60 秒まで。無ければ 10 秒) を待って送り直します。期限は下の「長さ」の 1 つです。
- **取り消し**。呼び手が接続を切る (ジョブの取り消し) と `POST /api/jobs/<id>/cancel` を送り、**エンジンのジョブが止まるまで** (60 秒まで) 行の枠とモデルの使用を手放しません。次のジョブは、エンジンが止まってから始まります。開始の答えが届く前に取り消されたときも、その答えの id のジョブを取り消し、止まるまで待ちます。エンジンが知らないジョブ (`404`) は、止まったと見ます。出力の取得中に取り消されたときは、エンジンは何も走らせていないので、すぐ手放します (書きかけは消します)。
- **長さ**。開始の `429`/`503` の待ちも、エンジンのキュー (最大 8) の待ちも、生成も**合わせて 30 分の 1 つの期限**で、過ぎたら諦めてそのジョブを取り消します。生成そのものは 45 秒から数分です (長いもので 12 分近く)。
- **死活と下ろす**。`GET /api/status` が答えれば上がっています (鍵が違えば `401` で下がり、理由に出ます)。モデルは常駐せず (ジョブごとに `sd-cli` が起きる)、読み込んでいるのはジョブの動いている間だけなので、大きさ (VRAM) は言わず、アービターは**ジョブの間だけ使う 1 つのモデル**として 1 つずつ載せます。下ろすのは `POST /api/offload {"target": "gpu", "force": false}` で、動いていれば `409` (失敗ではない)。RAM のページキャッシュを捨てる `ram` は送りません。VRAM 約 16 GB・RAM 約 35 GB を使い切るので、**この行のグループは HyperFlow だけにする**ことを勧めます (強制はしません)。

**向こうに残るもの**: 動画を取ったあと、AI-Router は `DELETE /api/jobs/<id>` を送ります (最善。道が無い古い版 (`404`・`405`) では `out/<id>.webm` が向こうの機械に増え続け、片づけは向こうの運用者の仕事です)。

**ライセンス**: 重みは **MiniMax H3 Community License** です。EU・英国・韓国・米国での利用には事前の許諾が要る、公開した生成物は AI 生成と明示する、年商 2,000 万ドルを超えると許諾が要る、**この重みで作った製品の UI に "MiniMax H3" を目立つように表示する**、ホストして出す場合は安全策・利用者を縛る規約・出力で他の AI を訓練しない、などの条件があります。**AI-Router はこれを判断せず、出力に AI 生成の印も付けません**。地域の制限・AI 生成の明示・表示の義務・ホストの条件は**運用者と呼び手の責任**です。管理者は行の `license_note` に自分の言葉で書けます (`GET /v1/engines` には出ません)。重みのライセンスの全文は、ここでは読んでいません。

### `haru-server`: 全二重の音声対話

種類は `dialogue`、呼び出しは **`GET /v1/dialogue`** (WebSocket) です。ほかの系統と違い、1 つの要求が会話の間ずっと続き、行の枠とモデルの利用を持ち続けます。仕様の全部 (メッセージ・時計・誤り・実装依頼のプロンプト) は [backends/haru-server.md](backends/haru-server.md) と [api/reference.md](api/reference.md#316-音声対話-get-v1dialogue) にあります。ここには、この文書の他の系統との違いだけを書きます。

- **鍵**: 行の「API キー」を **`X-API-Key`** で行の URL にだけ送ります (`GET /health`・`POST /unload`・WebSocket の upgrade に)。行の URL は私的アドレスの **`http://`** だけです (WebSocket は `ws://` で張る)。リダイレクトは辿らず、環境の proxy は使いません。
- **使う道**: `GET /health` (死活・状態・声。モデルを読まない)・`POST /unload` (会話中は `409`)・`GET /v1/dialogue`。
- **状態**: `/health` の `ready` を `loaded`、`busy` を `busy`、`vram_bytes` (`ready` のときだけ) をモデルの大きさとして読みます。`voices`・`default_voice` は `GET /v1/engines` の `dialogue` に出ます (64 個・1 つ 64 字まで)。
- **行の欄**: `max_parallel` (同時の会話)・`max_session_seconds` (1 会話の最長。既定 1,800 秒)・`license_note`。

## 1 回で返す要求 (tts)

### 声の一覧

`GET /api/ai/voices` → `200`

```json
{ "voices": [{ "id": "jf_alpha", "name": "Alpha", "lang": "ja" }] }
```

- `id` は `[A-Za-z0-9_.-]` の 1〜64 字。`lang` は言語の主な札 (`ja`・`en` など)。
- 画面の声の選択と、吹き替えで使える言語は、この一覧から作ります。

### 読み上げ

`POST /api/ai/speech` (JSON)

```json
{ "text": "こんにちは。", "voice": "jf_alpha", "speed": 1.0, "lang": "ja" }
```

| 項目 | 範囲 |
| --- | --- |
| `text` | 1〜1,000 字 (Unicode の文字の数)。長い文は、バックエンドが文で区切って順に送る |
| `voice` | 声の一覧の `id` |
| `speed` | 0.5〜2.0 |
| `lang` | 声の一覧の `lang` |

- 応答: `200`、`Content-Type: audio/wav`、PCM の WAV (16 bit・モノラル。標本化周波数はエンジンが決める)。
- 知らない声・言語は `422`、長すぎる文は `413` で断ります。

## エンジンを替えるとき

1. この文書の系統の約束で話すサーバーを用意します (ジョブの系統なら、ジョブの 4 つの要求も)。
2. 管理者の設定画面のエンドポイント表で、その系統のサービスの行の URL を、新しいサーバーに向けます。GPU のグループは、そのサーバーの機械の名前 (`remote1` など) にします。
3. バックエンドのコードと設定の他の場所は変えません。

音楽では、YuE2-Turbo の API で話すエンジンなら、サービス `yue2-turbo` の行に向けても使えます。チャットは、`music-gen` の行と `yue2-turbo` の行を別の道具として出します。

このリポジトリの試験は、この約束で話す模擬のエンジン (`ai_service_client::mock`) と、YuE2-Turbo の API で話す模擬 (`ai_service_client::mock_turbo`) で、バックエンドの側を確かめています。どちらも試験の中だけで使います。

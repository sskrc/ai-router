# バックエンドの API 仕様 (AI-Router が背後に求めるもの)

AI-Router は、自分では推論をしません。呼び手 (アプリ・チャットサーバー) の要求を受けて、**背後のバックエンド** (LLM のサーバー・音声や画像のエンジンなど) に要求を送り、返事を呼び手に返します。この文書群は、その**背後のバックエンドの側に AI-Router が求める API** を、エンドポイントの種類ごとに書いたものです。バックエンドを自作する人・改造する人・AI エージェントが、これを読むだけで AI-Router につながる実装を作れることを基準にしています。

- AI-Router が**呼び手に出す** API (`/v1/chat/completions` など) は、ここには書きません: [../ai-router.md](../ai-router.md)。
- 事実の出どころは実装 (`apps/backend-rs/llm-wire/src/`・`apps/backend-rs/core/src/ai_service_client/`・`apps/backend-rs/core/src/ai_backends.rs`) です。重い AI サービスの約束の正本は [../ai-service-protocols.md](../ai-service-protocols.md) で、この文書群はそれを種類ごとに引き直し、実装と食い違うところは実装に合わせています。
- 各ファイルの冒頭の「実装依頼のプロンプト」の節は、そのままコピーして AI エージェントに渡せます (そのファイルだけで完結しています)。管理画面のコピーボタンも、この単位 (Markdown 全文・コードブロック) です。

## 全種類の一覧

「種類」は、管理画面でバックエンドの行を足すときに選ぶ `service` の名前です。21 種類のうち、`search` だけは表の行ではなく設定ファイルの `[search]` で指します (そのほかの 20 種類は [../../deploy/ai-services.json](../../deploy/ai-services.json) の `services`)。

話し方は 3 つに分かれます。

- **公開された標準の API**: OpenAI 互換・Anthropic・Ollama・SearXNG。その API の、AI-Router が実際に使う欄だけを求めます。
- **AI-Router の共通の約束** (`/api/ai/*`): 状態・読み込み・下ろすと、種類ごとの要求の約束。このリポジトリの ai-worker と Rust のサービスが話し、別のエンジンに替える人も同じ約束で話します。
- **エンジンの API そのもの** (独自 API): AI-Router が、そのエンジンの API の形に合わせて話します。バックエンドを作る人は、その API を実装します。

| 種類 (`service`) | 用途 | 話し方 | 何をするか | 詳細 |
| --- | --- | --- | --- | --- |
| `openai` | 文章 | 標準 (OpenAI 互換。llama.cpp の router mode の下ろす道も) | チャット (ストリーム・ツール・画像の入力・思考) | [openai.md](openai.md) |
| `anthropic` | 文章 | 標準 (Anthropic の Messages API) | チャット | [anthropic.md](anthropic.md) |
| `strata` | 文章 | `anthropic` と同じ + Strata 独自の下ろす道 (`POST /v1/unload`) | チャット・下ろす | [strata.md](strata.md) |
| `ollama` | 文章 | 標準 (Ollama のネイティブ API) | チャット・モデルの取得・下ろす | [ollama.md](ollama.md) |
| `embedding` | 文章 | 標準 (`POST /v1/embeddings`) と共通の約束 | 文の埋め込みベクトル | [embedding.md](embedding.md) |
| `yomitoku` | 画像 | 共通の約束 | 画像の OCR | [yomitoku.md](yomitoku.md) |
| `face` | 画像 | 共通の約束 | 顔の検出と特徴 | [face.md](face.md) |
| `clip` | 画像 | 共通の約束 | 画像と文の埋め込み (CLIP) | [clip.md](clip.md) |
| `birefnet` | 画像 | 共通の約束 + 独自の要求 (`POST /api/ai/remove-background`) | 画像の背景を消す (BiRefNet) | [birefnet.md](birefnet.md) |
| `image-gen` | 画像 | 共通の約束 (ジョブ) | プロンプトから画像 | [image-gen.md](image-gen.md) |
| `whisper` | 音 | 共通の約束 | 文字起こし | [whisper.md](whisper.md) |
| `kokoro` | 音 | 共通の約束 | 読み上げ (1 回で返す) | [kokoro.md](kokoro.md) |
| `tts-wrapper` | 音 | 独自 API (VOICEVOX・COEIROINK のラッパー) | 読み上げ | [tts-wrapper.md](tts-wrapper.md) |
| `separator` | 音 | 共通の約束 (ジョブ) | 録音を声と伴奏などに分ける | [separator.md](separator.md) |
| `music-gen` | 音 | 共通の約束 (ジョブ) | タグと歌詞から音楽・楽譜 | [music-gen.md](music-gen.md) |
| `ace-step` | 音 | 共通の約束 (ジョブ。`music-gen` と同じ) | ACE-Step 1.5: タグと秒数から音楽 (楽譜なし) | [ace-step.md](ace-step.md) |
| `yue2-turbo` | 音 | 独自 API (YuE2-Turbo) | 音楽・楽譜・カバー | [yue2-turbo.md](yue2-turbo.md) |
| `haru-server` | 音 | 独自 API (haru-server。HTTP と WebSocket) | 全二重の音声対話 (Haru-4B) | [haru-server.md](haru-server.md) |
| `hyperflow` | 動画と 3D | 独自 API (HyperFlow H3 Flash) | プロンプト (と先頭の画像) から動画 | [hyperflow.md](hyperflow.md) |
| `triposr` | 動画と 3D | 独自 API (TripoSR) | 画像から 3D のメッシュ | [triposr.md](triposr.md) |
| `trellis2` | 動画と 3D | 独自 API (TRELLIS.2。非同期のジョブ) | 画像から PBR テクスチャ付きの 3D メッシュ | [trellis2.md](trellis2.md) |
| `search` (表の行ではない) | 検索 | 標準 (SearXNG の JSON) | Web 検索 | [search.md](search.md) |

表にない 1 つ: 画像の高解像度化 (`upscale`) は、この機械のプログラム (`realesrgan-ncnn-vulkan`) を AI-Router が直接動かすもので、バックエンドの API は求めません ([../ai-router.md](../ai-router.md#高解像度化-upscale))。

用途ごとの数: 文章 5・画像 5・音 7・動画と 3D 3・検索 1 (計 21)。

## AI エージェントへ: 新しいバックエンドを作るとき

1. **種類を選ぶ。** 作りたいものが上の表のどれに当たるか決めます。LLM なら `openai` (OpenAI 互換のサーバー・llama.cpp・vLLM・Gemini の互換口など)・`anthropic`・`ollama` の 3 つで、**新しい API を作らず**、既存の標準 API を話すサーバーを使います。音・画像・3D・動画で、表のどれにも当たらない種類は、AI-Router のコード側の変更が要ります (この文書群の範囲外です)。
2. **該当するファイルを読む。** 種類のファイルの冒頭に「実装依頼のプロンプト」があります。それをコピーして実装を頼めば、そのファイルだけで足ります。このファイルの「つなぎ方」「認証」「AI サービスの共通の約束」が、各ファイルの前提です (各ファイルが参照します)。
3. **curl で確かめる。** 各ファイルの「最小の模擬サーバーと curl での確かめ」の手順で、作ったサーバーが約束どおり答えることを、AI-Router につなぐ前に確かめます。状態の要求 (死活の巡回が呼ぶ) が通らないと、行は `down` になり、仕事が流れません。
4. **AI-Router の管理画面で足す。** 管理画面のエンドポイントの表で行を足します ([管理画面で行を足す](#管理画面で行を足す))。行が `up` になったことを確かめてから使います。

守ること (どの種類にも共通):

- **事実どおりに答える。** 受けない値は黙って変えず、`400` (形・範囲の誤り) や `422` (知らない名前) で断ります。
- **状態の要求ではモデルを載せない。** 15 秒ごとの死活の巡回が呼びます。載せるとアイドルの解放が効きません。
- **下ろす要求ではメモリを空ける。** AI-Router は、同じ GPU のグループを別のモデルに渡すときに呼びます。空けられないエンジンは、グループを 1 つで独占します。
- **呼び出し元のファイルシステムを前提にしない。** パスを受け取って読むのでなく、本文で受け取ったバイト列だけを読みます。
- **応答を作る側も上限を守る。** AI-Router は応答を信じず、上限まで読んで形を確かめます ([上限と形の確かめ](#上限と形の確かめ))。

## つなぎ方

- **行**: バックエンド 1 つは、エンドポイントの表の 1 行です。行は `service` (種類)・`url`・`group` (GPU のグループ)・`api_key` (任意)・`id` と、種類ごとの欄 (`model`・`max_parallel`・`license_note` など。各ファイルの「管理画面で足す」の節) を持ちます。LLM の行は **1 モデル 1 行**で、同じサーバーの別のモデルは別の行です。
- **向き**: AI-Router がバックエンドを呼びます。バックエンドが AI-Router を呼ぶことはありません (バックエンドは AI-Router の存在を知らなくてよい)。
- **プロトコル**: HTTP の要求と応答。本文は特記なければ UTF-8 の JSON (`Content-Type: application/json`)。ファイルは `multipart/form-data` か、生のバイト列。
- **URL**: 行の `url` が根です。`http://host:port` の形 (LLM の `openai` だけは `/v1` を含める: [openai.md](openai.md))。末尾の `/` は付いても付かなくてもかまいません。
- **リダイレクト**: 辿りません。`3xx` は誤りです。
- **届く範囲**: URL のホストが、この機械 (`127.0.0.1`・`localhost`)・私的なアドレス (`10.x`・`192.168.x`・`172.16-31.x` などのアドレス、ドットの無い名前、`.local`・`.lan`・`.internal`・`.home.arpa`・`.localdomain`・`.ts.net` で終わる名前)・公開アドレスのどれかを、AI-Router は URL だけから推測します (名前の引き当てはしない)。公開アドレスの行は「公開 API」として扱い、GPU の順番待ちに入れません。独自 API の 4 種類 (`tts-wrapper`・`triposr`・`hyperflow`・`haru-server`) は、公開アドレスの URL を設定の検査が断ります ([独自 API の種類の共通](#独自-api-の種類の共通))。
- **死活**: 裏の巡回が 15 秒ごとに、まとめて 2 秒の待ちで行ごとに調べます (要求の中では調べません)。答えれば `up`、答えなければ `down` で、行は使われません。何を呼ぶかは種類ごとです (一覧は下の表)。
- **GPU のグループ**: 同じ `group` の行は 1 つの GPU を分け合います。AI-Router は、別のモデルを載せるとき、同じグループの載っているモデルを下ろします (下ろす操作は種類ごと)。**下ろせない種類** (`yue2-turbo`) は、グループを 1 つで独占します。

死活の巡回が呼ぶ道:

| 種類 | 死活の道 |
| --- | --- |
| `ollama` | `GET /api/version` (答えれば `up`。続けて `GET /api/ps` で載っているモデルを読む) |
| `openai`・`anthropic`・`strata` | `GET /models` (Anthropic と Strata は `GET /v1/models`)。`401` などは `down` に理由を添える |
| `embedding` | この機械のサービスなら `GET /api/ai/status`。公開 API の行 (公開アドレスで鍵あり) なら `GET <URL>/v1/models` (URL が `/v1` で終わるなら `<URL>/models`) |
| `whisper`・`yomitoku`・`face`・`clip`・`kokoro`・`separator`・`birefnet`・`image-gen`・`music-gen`・`ace-step` | `GET /api/ai/status` (`music-gen`・`ace-step` は続けて `GET /api/ai/music`、`birefnet` は `GET /api/ai/background-removal`) |
| `yue2-turbo` | `GET /internal/load` (`ready` が `true` なら `up`) |
| `tts-wrapper` | `GET /health` と `GET /engines` |
| `triposr` | `GET /status` |
| `trellis2` | `GET /api/status` (と、`GET /v1/engines` のために `GET /api/info`) |
| `haru-server` | `GET /health` (モデルは読まない。会話は WebSocket の `GET /v1/dialogue`) |
| `hyperflow` | `GET /api/status` |
| `search` | SearXNG の `GET /healthz` (`OK` なら `up`) |

## 認証

行の「API キー」が、その行の URL への要求にだけ付きます (ほかの行・ほかのホストには送りません)。キーが空なら、認証のヘッダを何も付けません。合わない要求は `401` で断ってください (AI-Router は `down` として理由を管理画面に出します)。

| 種類 | ヘッダ |
| --- | --- |
| `openai`・`ollama`・`kokoro`・`separator`・`birefnet`・`image-gen`・`music-gen`・`ace-step`・`yue2-turbo` | `Authorization: Bearer <キー>` |
| `whisper`・`yomitoku`・`face`・`clip` | `Authorization: Bearer <キー>` (行にキーがあれば。このリポジトリのサービスは確かめない) |
| `embedding` | 公開 API の行 (公開アドレスで鍵あり) にだけ `Authorization: Bearer <キー>`。この機械のサービスの行には、行にキーがあっても送らない |
| `anthropic`・`strata` | `x-api-key: <キー>` と `anthropic-version: 2023-06-01` (`strata` の下ろす道と `/health` は `Authorization: Bearer <キー>`) |
| `tts-wrapper`・`triposr`・`trellis2`・`hyperflow` | `X-API-Key: <キー>` |
| `search` | 付けません (SearXNG は鍵を取らない。守りは接続元の制限) |

- `openai` と `anthropic` の行にキーが無いときは、環境変数 `OPENAI_API_KEY`・`ANTHROPIC_API_KEY` を、その系統のキーのない全部の行が使います。
- このリポジトリが動かすサービス (`whisper`・`yomitoku`・`face`・`clip`・`kokoro`・`separator`・`birefnet`・`embedding`) は、自分ではキーを確かめず、ループバックでだけ待ち受けます (別の機械からは AI-Router を通ります)。別のエンジンに替えるときは、鍵を確かめるものでも確かめないものでもかまいません。
- `yue2-turbo` のキーは、Turbo の `YUE2_API_KEY` (16 字以上) と同じ値にします。

## AI サービスの共通の約束

`whisper`・`yomitoku`・`face`・`clip`・`kokoro`・`separator`・`birefnet`・`image-gen`・`music-gen`・`ace-step`・`embedding` は、`/api/ai/` の下の同じ約束で話します (`embedding` は加えて標準の `POST /v1/embeddings`)。種類ごとの要求 (`/api/ai/speech` など) は、各ファイルに書きます。`yue2-turbo`・`tts-wrapper`・`triposr`・`hyperflow` と LLM は、この約束を使いません。

### 状態と読み込みと下ろす

3 つの要求は、全部の種類に共通です。

| 要求 | 応答 | 意味 |
| --- | --- | --- |
| `GET /api/ai/status` | `200 {"status": "ok", "loaded": bool, "busy": bool, "vram_bytes": int \| null, ...}` | モデルを載せているか・仕事中か・載せているモデルが GPU のメモリをどれだけ使っているか。**この要求でモデルを載せてはいけません** (15 秒ごとの死活の巡回が呼びます) |
| `POST /api/ai/load` | `200 {"status": "ok"}` | モデルを載せる (前もって温める)。載っていれば何もしない |
| `POST /api/ai/unload` | `200 {"status": "ok"}` | モデルを下ろして GPU のメモリを空ける。**返ったときには空いている**こと。下りていても成功する。ジョブの最中なら `409 busy` で断ってよい |

- `loaded` (必須): モデルがメモリにあるか。
- `busy`: 要求かジョブを処理している間 `true`。
- `vram_bytes`: 載っていて、機械が答えられるときだけ数 (モデルを動かすプロセスが使う量)。そうでなければ `null`。AI-Router の順番待ちが、予算に入るだけ同じグループに一緒に載せるために読みます (なくても動く: そのときは 1 つずつ)。
- 上の欄のほかに、サービスごとに欄を足してかまいません。
- 3 つの要求の約束の例は 1 つの JSON にあります: [../ai-service-lifecycle.json](../ai-service-lifecycle.json) (状態の巡回ではモデルを載せない・下ろすと `loaded` が `false` になる・下りていても下ろしは成功する・載せてから下ろす)。
- AI-Router が下ろすときの待ちは 120 秒です。`whisper` と `yomitoku` の実装は、処理の最中の `unload` を `409` で断らず、終わるのを待ってから下ろします (断ってもかまいません)。
- `POST /api/ai/load` と `GET /api/ai/status?ensure_loaded=true` (モデルを載せて答える) は、AI-Router の client にメソッドがありますが、今の経路は呼びません。

### about

`GET /api/ai/about` → `200`。エンジンの名前・版・ライセンス・クレジットです。実装があるのは `kokoro`・`separator`・`birefnet`・`embedding` で、AI-Router が呼ぶのは読み上げの行 (`kokoro`) だけです。`whisper`・`yomitoku`・`face`・`clip` の実装は持たず、AI-Router も呼びません (別のエンジンに替えるときも、これらの種類では無くてかまいません)。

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
- `text` は 1 行 500 字まで、`credits` は 32 行まで。`url` は `https://` か `http://` で始まるものだけを、AI-Router がリンクにします。

### ジョブの流れ

分離・画像の生成・音楽の生成 (`separator`・`image-gen`・`music-gen`・`ace-step`) は、**ジョブ**で話します。作る・様子を聞く・結果を取る・消すの 4 つの要求です。読み上げ (`kokoro`) は 1 回の要求で返し、ジョブにしません。

1. **作る**: 種類ごとの要求 (`POST /api/ai/separate`・`POST /api/ai/generate`) → `202 {"job": <ジョブ>}`。
2. **様子を聞く**: `GET /api/ai/jobs/{id}` → `200 <ジョブ>`。AI-Router は 1 秒ごとに聞きます。
3. **結果を取る**: `state` が `done` になったら、`GET /api/ai/jobs/{id}/outputs/{index}` で 1 つずつ取ります。
4. **消す**: `DELETE /api/ai/jobs/{id}` → `204`。結果を取り終えたとき・取り消したときに送ります。**走っているジョブなら、その場で GPU の仕事を止めて捨てる**こと (取り消しはこの `DELETE` です)。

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
| `error` | `failed` のとき、[エラーの形](#エラーの形)の `{code, message}` |
| `outputs` | `done` のときだけ。`[{"name": "vocals", "content_type": "audio/wav", "bytes": 52428800}]` |
| `warnings` | 省いてよい。`done` のジョブの、利用者に伝えること `[{code, message}]` (8 つまで)。例: 音楽の `truncated` (上限で切れた) |

- `outputs` の `name` は `[a-z0-9_-]` の 1〜32 字 (分離なら stem の名前、画像なら `image-1` など)。
- 出力を取る要求の応答は、`Content-Type` と `Content-Length` を付け、本体にそのバイト列を入れます。`bytes` と食い違えば、AI-Router は誤りとして捨てます。
- エンジンは同時に 1 つのジョブを走らせれば足ります。走っている間に来た次のジョブは、順に待たせるか `409 busy` で断ります (AI-Router は、同じ GPU のグループの中で 1 つずつ送ります)。
- 終わったジョブ (`done`・`failed`・`cancelled`) は、少なくとも 15 分は残し、そのあとは消してかまいません。

### エラーの形

`2xx` でない応答の本体は次の形にします。

```json
{ "error": { "code": "unsupported", "message": "unknown voice: jf_beta" } }
```

| HTTP | `code` | いつ |
| --- | --- | --- |
| 400 | `invalid_request` | 項目の形・範囲が違う |
| 401 | `unauthorized` | 鍵が無い・違う (鍵を確かめるエンジンだけ) |
| 404 | `not_found` | ジョブが無い (消した・期限が切れた) |
| 409 | `busy` | 別のジョブの最中で受けられない・ジョブの最中に `unload` が来た |
| 413 | `too_large` | 文・音声が上限より大きい |
| 415 | `unsupported_media` | 送られた音声が約束の形でない |
| 422 | `unsupported` | 知らない声・モデル・stem |
| 500 | `failed` | エンジンの中の失敗 |

- `message` は 1,000 字までの、人が読む説明です。**サービスの場所 (URL・パス) を入れない**でください。
- AI-Router は、本体が読めない誤りも HTTP の状態だけで扱います。種類によっては、`code` を読んで利用者向けの言葉にします (各ファイル)。このリポジトリの実装は、`whisper` が文字列、ai-worker (`yomitoku`・`face`・`clip`) が FastAPI の `{"detail": ...}` で返し、この形ではありません。

### 上限と形の確かめ

AI-Router は、応答を信じません。どの応答も上限まで読み、形を確かめてから使い、上限を超えた応答は誤りとして捨てます。

| 応答 | 上限 |
| --- | --- |
| JSON (状態・about・声・モデル・ジョブ) | 1 MiB |
| 読み上げの WAV 1 つ | 32 MiB |
| 画像 1 枚 | 64 MiB |
| 音楽 1 曲 | 512 MiB |
| 楽譜 1 つ | 256 KiB |
| 分離の stem 1 つ | 送った WAV の 2 倍 + 1 MiB |
| ジョブの出力の数 | 16 |

形の確かめ:

- 音声は、`Content-Type` と先頭のバイト列が合うものだけ。WAV (`audio/wav`、`RIFF....WAVE`)・FLAC (`audio/flac`、`fLaC`)・MP3 (`audio/mpeg`、`ID3` かフレームの同期)・Ogg (`audio/ogg`、`OggS`)。そのあと、保存する前に ffmpeg で読めることを確かめます。
- 画像は PNG (`image/png`、PNG の署名) だけ。保存する前に、デコードできて寸法が要求の内にあることを確かめます。
- 楽譜は `text/vnd.abc` (または `text/plain`) で、NUL を含まない UTF-8 だけ。

## 独自 API の種類の共通

`tts-wrapper`・`triposr`・`trellis2`・`hyperflow`・`haru-server` は、エンジンの API そのもので話します。5 つに共通の決めです。

- キーは **`X-API-Key`** で、行の URL にだけ送ります。
- 行の URL は**ループバックか私的アドレス**だけです。キーがあっても、公開アドレスの URL は設定の検査が断ります (`needs_private_address`)。TLS のプロキシを置くなら、その私的な名前を書きます。
- 別の機械で動かし、このリポジトリは入れも起こしもしません。向こうの機械では、AI-Router の機械のアドレスからの接続だけを通してください。
- エンジンからの応答は信じません (上限まで読み、形を確かめます)。
- `/api/ai/*` の共通の約束は使いません。状態・下ろす・エラーの読み方は、エンジンごとに各ファイルに書いてあります。

`yue2-turbo` も独自 API ですが、キーは `Authorization: Bearer` で、公開アドレスの URL も断りません。

## タイムアウト

AI-Router 側の待ちです。バックエンドは、これより遅いと失敗として扱われると考えてください。

| 場面 | 待ち |
| --- | --- |
| 死活の巡回 (全種類) | 2 秒。15 秒ごと |
| 下ろす (`POST /api/ai/unload` など) | 120 秒 |
| ジョブの様子・結果・消す (共通の約束) | 1 回ごとに 30 秒。様子は 1 秒おき |
| ジョブをエンジンが受けるまで | 120 秒 |
| ジョブが自分の順番 (エンジンとモデル) を待つ | 30 分まで |
| LLM の 1 回の呼び出し (ストリームも通して) | 600 秒 |
| `GET /props` (llama-server)・`GET /v1/models/{model}` (Anthropic) | 5 秒 (結果は 1 分覚える) |
| `POST /api/show` (Ollama) | 20 秒 (結果は 1 分覚える) |

独自 API の種類の読み上げ・生成・取り消しの待ちは、各ファイルに書いてあります。

## 管理画面で行を足す

1. 管理画面 (`/ui/`。管理トークンでサインインする。[../ai-router.md](../ai-router.md#管理画面)) のエンドポイントの表で、行を足します。`service` に種類を選び、URL・GPU のグループ・API キー (要るときだけ)・種類ごとの欄を書きます。URL の例は、種類を選ぶと出ます。
2. 保存すると、次の巡回 (15 秒以内) で行が `up` か `down` になります。`down` の理由 (`HTTP 401 Unauthorized`・接続の誤りなど) は行に出ます。
3. 管理の API で足すこともできます。`PUT /admin/endpoints` (`{rows}` で表を丸ごと取り替える) と、CLI の `endpoints import` ([../ai-router.md](../ai-router.md#管理の-api))。行の `api_key` を `""` にして送ると、同じ id・同じ URL の今の行のキーが残ります。
4. 検査に落ちる主な場合: 知らない `service`・URL が空・独自 API の種類の公開アドレス (`needs_private_address`)・下ろせない種類 (`yue2-turbo`) のグループに別のサービスの行がある (`group` が自分だけのものでない)。
5. LLM は、行に `model` を書きます (そのサーバーが答えるモデルの名前)。呼び手は、行の id か、行を束ねた「束」の名前を `model` に書いて AI-Router を呼びます。

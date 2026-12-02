# AI 機能

AI-Router を呼ぶアプリが、保存されたファイルに自動でかける AI 処理 (インデックス・OCR・文字起こし・写真解析など) があります。使うモデルは画像キャプションの LLM・OCR・顔検出・画像埋め込み・文字起こし・テキスト埋め込みと種類が多く、それぞれを別の GPU に置けるとは限りません。そのうえファイルは処理の途中でも届き続けます。チャットのように利用者が画面の前で待つ呼び出しが同じ GPU を使う構成では、インデックスのバッチが終わるまでその応答を待たせるわけにもいきません。そこで、アプリの AI 処理は、モデルごとのキューとステージ単位のバッチを、AI-Router の窓 (「今この分だけ送ってよい」という許可。[ai-router.md](ai-router.md#窓)) の下で動かし、急ぎの呼び出し (`interactive`・`user_job`) が同じグループの別のモデルを待つと、AI-Router が窓を引き取って GPU を空けます。
チャットは AI-Router のものではありません。RAG-System (`sskrc/RAG-System-2`) のもので、AI-Router を LLM の行き先の 1 つとして互換 API で呼びます (A1 で、AI-Router からターン API・ハーネスの設定 `[turns]`・`[harness]` を外しました。[chat-product-split-a1-2026-11-14.md](AI/prs/chat-product-split-a1-2026-11-14.md))。チャットの道具とハーネスの動きは、RAG-System のリポジトリの `docs/AI_Chat.md`・`docs/chat-harness.md` にあります (A1 で分けた先の `sskrc/ai-chat` は、2026-11-20 に廃止して RAG-System へ戻りました)。

この文書の「インデックスのパイプライン」から「画像の高解像度化・要約・Web 検索」まで・「動画・音声・画像のそのほかの機能」・「AI バックエンドの設定画面」は、AI-Router を呼ぶアプリ (ファイルを保存してインデックスを作るアプリ) の側の実装の説明で、AI-Router のコードではありません。呼ぶ側の文書が正です (つなぐ側の文書は、つなぐ側のリポジトリが持ちます。[connect-apps.md](connect-apps.md))。AI-Router の側 (行の表・用途の割り当ての値・束・ai-worker・重い AI サービスの約束・デバイスの選び方) は、それぞれの節に書きます。

## インデックスのパイプライン (呼び手の側)

アプリでインデックス (AI 処理) が有効なとき、ファイルイベントから SQLite の耐久キューにタスクが積まれ、ファイルは次の順でインデックスに入ります。

```
ファイルイベント → SQLite キュー → (ステージのバッチ: キャプション / OCR / 文字起こし) → 内容抽出 → チャンク化 → BGE-M3 埋め込み → Qdrant 登録
```

キューはタスクの種類ごとに 1 つです。モデルの段 (キャプション・OCR・文字起こし・顔・画像埋め込み) は、それぞれ独立したプロセス (Web API サービス) で動きます。モデルは使うときに載せ、アイドルか別のモデルが部屋を要るときに下ろします。

AI サービスの一覧 (名前・系統・動かすプログラム・ユニット・入れる設定・ポート) は [deploy/ai-services.json](../deploy/ai-services.json) の 1 つです。系統 (`family`) はバックエンドが話す約束 ([ai-service-protocols.md](ai-service-protocols.md))、動かすプログラム (`runtime`: ollama・ai-worker・whisper・llama-server) はこのリポジトリがそのサービスを動かす方法です。埋め込みのサービス (`embedding`、系統も `embedding`、runtime は llama-server。名前は子として動かすエンジンのもので、サービス自身は `embedding_service`) は、OpenAI の `POST /v1/embeddings` に加えて、重い AI サービスの `/api/ai/{status,load,unload,about}` の約束で話します ([ai-service-protocols.md](ai-service-protocols.md))。ユニット `ai-embedding` はバックエンドと一緒に入る (入れる設定は無い) ので、一覧にはユニットとポートだけがあります。AI-Router はこれを、いつも既定の表にある行として出します ([ai-router.md](ai-router.md))。`runtime` の無いサービス (画像生成 `image-gen`・音楽生成 `music-gen`・YuE2-Turbo の `yue2-turbo`) は別の機械のエンジンで、セットアップは何も入れず、エンドポイント表の行の URL で指します。バックエンドは系統だけを見るので、同じ約束で話す別のエンジンには、行を替えるだけで替えられます。セットアップ (ユニット・AI ゲートウェイの振り分け・既定のエンドポイント表・ループバックの番人)、バックエンド (エンドポイントの行に書けるサービス・既定の表・Whisper のサービスのポート。画面の選択肢もここから作る)、AI ワーカー (系統と、それぞれのポート) がこれを読みます。サービスを足すときは、ここに 1 行足し、その仕事をするコードを書きます。

| キュー | サービス | 内容 |
| --- | --- | --- |
| `tasks:caption` | 用途の割り当て (`ai_assignments`) でキャプションに割り当てた AI-Router のモデル (割り当てが無ければ、呼び手が決めた既定の行。公開 API の行は既定にしない) | 画像キャプション / 動画フレームキャプション |
| `tasks:ocr` | ai-yomitoku | OCR |
| `tasks:face` | ai-face | 顔検出 (InsightFace) |
| `tasks:clip` | ai-clip | 画像埋め込み + 知覚ハッシュ (既定のモデルは SigLIP 2。キューとサービスの名前は歴史的に clip のまま) |
| `tasks:transcription` | ai-whisper | 音声・動画の文字起こし (whisper-server を子プロセスとして管理) |
| インデックスの親タスク | — (アプリのインデックスのワーカー) | コーディネータ/仕上げ: 子タスク展開と、完了後のチャンク化・埋め込み・Qdrant 登録 (窓は埋め込み用だけ。埋め込みは AI-Router の埋め込みの行で、ほかのモデルと同じに使うときだけ載る) |
| インデックスの削除・改名のタスク | — (同上) | インデックスからの削除と、改名・移動での名前とパスの書き換え (モデルを使わず、インデックス作成のタスクより先に処理する) |
| 写真解析の親タスク | — (アプリのバックエンド内) | 写真解析のコーディネータ/仕上げ (GPU 不使用) |

各サービスの API は常時待機し、`POST /api/ai/load` / `POST /api/ai/unload` でモデルのロード/アンロード命令を受け付けます。OCR・写真解析・ロード/アンロードは、サービスの中で 1 件ずつ処理されます (画像検索のクエリを埋め込む `encode-text` だけは、画像のバッチの後ろに並ばない)。

アンロードしたあとも RSS が閾値 (`AI_WORKER_MAX_IDLE_RSS_MB`, 既定 2048) を超える場合は、プロセス自体が再起動してメモリを確実に返します。whisper は子プロセスを kill するので、アンロードだけでメモリがすべて解放されます。

### エンドポイントとグループ

AI-Router の行の表 (AI-Router の管理画面で編集します) は `{service, url, group, id}` の表で、行の追加・削除ができます。LLM の行 (`ollama` / `openai` / `anthropic`) は 1 行 = 1 モデルです。同じ URL にモデルごとの行を並べてよく、本数の上限はありません。行が持てる列はサービスごとに決まっていて、表 (`ai_router_core::ai_backends::traits`) が決めます。持てない列は読むときに捨てます。

| 列 | 内容 |
| --- | --- |
| `model` | この行が出すモデル |
| `label` | 表示名 |
| `id` | 行の識別子 (全サービスの行が持つ)。呼び手のモデルの切替が指す (呼び手の用途の割り当ては、呼び手が持つ表の `id` でなく AI-Router のモデルの `id` を指す)。無ければ service・url・model から決定的に補完 |
| `temperature` | 任意。無ければ 0.2、空文字なら送らない (受け付けない推論モデル向け)。`anthropic` 行は持たない (今のモデルが標本化の値を 400 で断るため、送らない) |
| `context_length` | 任意。Ollama にはこの長さで読み込ませる (無ければモデル自身の長さを `AI_OLLAMA_NUM_CTX_MIN`〜`MAX` に収めた長さ)。ホスト型 API では、呼び手が使用率を出すときの分母になる |
| `images` | 任意。`openai` 行と `anthropic` 行だけが持つ。画像を受けるか。llama-server はサーバーの答えを使い、答えないサーバー (ホスト型 API) ではこの値。無ければキャプションに割り当てた行だけが受ける。Ollama はいつもサーバーの答え |
| `api_key` | どの行も任意で持つ。その行の URL を受けるサーバーの鍵で、その行の要求にだけ付ける (`Authorization: Bearer`、`anthropic` 行は `x-api-key`、**`tts-wrapper`・`triposr`・`hyperflow` の行は `X-API-Key`**)。空なら送らない。ただし `openai` 行と `anthropic` 行は、空なら env `OPENAI_API_KEY` / `ANTHROPIC_API_KEY`。秘密で、管理画面は保存したあとの値を見せない (空欄のまま保存すると変えない)。**この機械の `ai-embedding` を指す `embedding` の行は鍵を持たない** (サービスは鍵を照合しない。書いても取り込みが落とす)。鍵を送るのは、公開 API の `embedding` の行 (OpenAI の本物のエンドポイントなど) だけ |
| `thinking` | LLM の行だけ。モデルの思考の扱い: `toggle` (思考でき、切れる。モデルのメニューの「思考」に「無し」を出す)・`always` (思考するが切れない。gpt-oss や Anthropic の今のモデル)・`none` (対応しない。何も送らない)。無ければサーバーの答えから決める (Ollama は `/api/show` の `thinking`、llama-server は `/props` のテンプレートの `enable_thinking`、Anthropic は `always`)。名前からは推さない |
| `thinking_level` | 既定の思考の深さ。利用者が選ばなかったときの深さ。無ければサーバーの既定。値は `minimal`・`low`・`medium`・`high`・`xhigh`・`max` のうち、系統の API が受け付けるもの (Ollama の `think` は low〜high、OpenAI 互換の `reasoning_effort` は minimal〜xhigh、Anthropic の `output_config.effort` は low〜max)。系統に無い値は読むときに捨てる |
| `thinking_levels` | 利用者がモデルのメニューの「思考」で選べる深さ (系統の深さの部分集合、`thinking_level` と同じ値)。空なら利用者は選べない。思考しない行と、深さを送れない送り方 (llama-server・vLLM の `chat_template_kwargs`) の行では出ない。モデルが受け付ける深さは系統の一部のことがあり (例: OpenAI の o 系は low〜high)、それを選ぶのは管理者 |
| `thinking_wire` | 送り方。OpenAI 互換は `reasoning_effort` か `chat_template_kwargs` (llama-server・vLLM はこちら、既定は `/props` に答えるかで決まる)、Anthropic は思考を切るときの `disabled` か `between_tools` |
| `router_mode` | `openai` の行だけ。真なら、その行は llama-server の **router mode** (モデルを指定せずに起動した llama-server) で、`POST <根>/models/unload` で下ろせる行として扱う。同じグループに他のサービスやモデルを置ける。無いか偽なら何も送らない (単体の llama-server・クラウドの API)。**自動では判定しない** (クラウドの API に `/models/unload` を送らないため。管理者が書く)。送り方は、下の送り先ごとの下ろし方の `openai` 行 |
| `max_parallel` | LLM の行だけ。1 つの行に同時に送る数。既定 1 (系統・グループで変えない)。互換 API (`/v1/chat/completions`・`/v1/messages`) の呼び出しが同じ枠を通る (チャットサーバーのターンも、字幕の翻訳も、画像の説明も)。枠の渡し方は「LLM の行の枠」 |
| `allowed_models` | `separation` の行だけ。利用者が選べるモデルの `id` (エンジンの `GET /api/ai/models` にあるもの)。無ければエンジンが最初に挙げるモデルだけ |
| `max_images`・`max_image_side`・`max_duration`・`license_note` | `image-gen` (枚数・長辺) と `music-gen` (長さ) の行。要求はこの上限に切られる。`max_duration` は、秒で作るエンジン (`GET /api/ai/music` の `length` が `duration`) にだけ効く。YuE2 は長さが歌詞で決まり、約 6 分が上限。`hyperflow` の行も `max_duration` (動画の最長の秒。書かなければ 6 秒で、エンジンのどの長さも切らない。`frames` は 24 fps で `max_duration` × 24 以下) を持つ (管理画面の入力欄の空欄の表示 `VIDEO_MAX_DURATION` は、Rust の `DEFAULT_MAX_VIDEO_SECONDS` の写しなので、既定を変えるときは**2 つを一緒に**変える)。`yue2-turbo`・`tts-wrapper`・`triposr` の行は `license_note` だけを持つ。`license_note` は、そのエンジンの版とライセンスを管理者の言葉で書く欄。AI-Router は規約を判断せず、この欄は `GET /v1/engines` にも出ない |

**埋め込み (`embedding`) の行**: 持てる欄は `model`・`max_parallel` で、行はこの機械の `ai-embedding` (URL は `http://127.0.0.1:6900`) か、公開 API (OpenAI など) を指します。**ローカルの別の `/v1/embeddings` サーバー (素の `llama-server`・Ollama・TEI) は、行として使えません**: `/api/ai/{status,load,unload}` を話さないので、状態を聞けず、下ろせず、死活の巡回が `down` にします。`ai-embedding` の行は鍵を持たず (公開風の DNS 名の自前ノードに鍵を書くと、その行は**公開 API として扱われ**、`/api/ai/status` でなく `/v1/models` で探られる)、CPU で動かす (`AI_EMBEDDING_NATIVE_GPU_LAYERS=0`) ときは、GPU のモデルのグループとは別の `group` に置きます ([ai-router.md](ai-router.md#post-v1embeddings))。

**別の機械のエンジン** (`tts-wrapper`・`triposr`・`trellis2`・`hyperflow`) の行: どれも、AI-Router の機械では動かさず (`deploy/ai-services.json` の行に `runtime`・`unit`・`install`・`port` が無い。セットアップは何も入れず、既定の行も足さない)、運用者が別の機械で立てたエンジンを行の URL で指す。エンジンの API をそのまま話し、鍵は行の `api_key` を `X-API-Key` で行の URL にだけ送る。**行の URL は、ループバックか私的なアドレスでなければならない**: 公開アドレスは、鍵の有無にかかわらず設定の検査が `needs_private_address` で断る。TLS のプロキシを置くなら、その私的な名前を URL に書く (公開の名前は書けない)。これは、鍵が平文で公開のホストへ出ることと、エンジンの認証が鍵 1 つだけで信頼できるネットワーク向けであることのため。管理画面の保存は、空の `api_key` を保存済みの鍵に戻すので、鍵のある行の保存も同じ検査を通る。ジョブと API は [ai-router.md の「別の機械のエンジン」](ai-router.md#別の機械のエンジン-tts-wrappertriposrtrellis2hyperflow)、道と守ることは [ai-service-protocols.md](ai-service-protocols.md) にある。

モデルを何に使うかは、行の列でなく、呼び手のアプリが持つ用途の割り当て (設定 `ai_assignments`) が決めます。用途は LLM の 3 つ (`chat`・`caption`・`subtitle_translation`) です。**値は AI-Router の `GET /v1/models` の `id`** (AI-Router の行の `id` か、束の名前) で、アプリが自分の行の表を持っていても、その表の `id` ではありません (設定の画面の選択肢は、AI-Router の答えから作ります)。要求は `model` にその `id` をそのまま入れて AI-Router に送り、行・束の解決 (束なら、どの行で答えるか) は AI-Router がします。`chat` には `id` を 1 つ書きます (チャットが開くときのモデル)。`caption` と `subtitle_translation` には `id` を配列で書き、複数書いたときは、落ちていない最初の 1 つに頼みます (複数の機械へ振り分けたいときは、AI-Router で束にして、その名前を 1 つ書きます)。書かない用途は既定を使います: `chat` は、AI-Router が答えている最初の束、無ければ最初の行。`caption` と `subtitle_translation` は、チャットのモデルが公開 API でない行ならそれ、そうでなければ、公開 API でない最初の行 (束は、中の行を呼び手が知らないので、書いたときだけ使います。キャプションは画像を読めない (`images: false`) モデルを使いません)。`caption` を `[]` にするとキャプションを付けません。AI-Router に無い `id` (前の形の値、AI-Router から外れた行) や、その用途を受けられないモデルの `id` は飛ばし、残りが無ければ既定に戻ります。値を書き換える移行はしません (読めなければ既定)。AI-Router に届かないときは、設定の画面は保存した値をそのまま出し、届かないことを言います。

### LLM の束

同じモデルを複数の機械 (またはアカウント) で動かしているとき、その行の組は **AI-Router の束**にして、名前 1 つで出します。束は AI-Router の管理画面 (`/ui/` の「束」) で編集します (形と選び方は [ai-router.md](ai-router.md))。束を持つのは AI-Router だけで、呼び手は束の中の行を知りません (束の表が二重にならないように)。

- 束の名前は、行の `id` と同じように、要求の `model` に書けます (`GET /v1/models` に、行の後ろに束も並びます。束の中の行は並びません)。呼び手の用途の割り当て (`ai_assignments`) のどの用途にも書けます。呼び手が束の中の行を知る必要はありません。
- **どの行が答えるか**: AI-Router が、要求の初め (窓・ジョブでは頼みごとの初め) に、落ちていない行から選びます。前に同じトークンが同じ束で使った行の枠が空いていればその行、空いていなければ枠が空いている行 ([ai-router.md](ai-router.md#束と行の選び方))。
- **答えた行**: 答えた行は呼び手に返りません。会話は AI-Router が覚えて、同じ行に続けます ([ai-router.md](ai-router.md#束と行の選び方)。[bundle-is-one-model-2026-11-16.md](AI/prs/bundle-is-one-model-2026-11-16.md))。
- **思考の署名**: Anthropic の行の思考は、それを作った行にだけ結び付きます。要求が束の別の行に移ると、AI-Router が前の思考を外して送ります (呼び手は何もしません)。

読み上げ (`kokoro`)・音の分離 (`separator`)・画像生成 (`image-gen`)・音楽生成 (`music-gen`・`yue2-turbo`) は割り当てません。表にある行を全部使い、1 つも無いか、どの行も死活の巡回で落ちているときは、呼び手はその機能を出しません (まだ聞いていない行は届く側に数えます)。それより先に、AI-Router がそのエンジンを使えると答えていることが要ります (トークンの方針がその系統を挙げ、AI-Router の巡回が落ちていないと見ていること)。AI-Router に届かない間は、AI の機能はどれも出ません。ファイルの機能は止まりません ([ai-router.md](ai-router.md#アプリからつなぐ-ai-router-client))。行が複数あるときは、仕事ごとに次の順で 1 行を選びます (`ai_router_core::row_choice`。字幕の翻訳、音声・動画の文字起こし (whisper)、写真検索の検索語のベクトル (clip) も同じ): 接続が落ちていない行、同じグループで動いている仕事が少ない行、表の順。空いていれば表の先の行に行くので、モデルの読み込み直しは起きません。混んだときだけ次の行にあふれます。

サービスは別々のプロセスなので、どれも同時に動かせるように見えます。しかし同じ GPU に載ったサービスは VRAM を分け合っており、重いモデルを同時に 1 つしか載せられない GPU もあります。そのため各行は `group` を持ちます。グループは 1 つの物理リソースを表し、同じグループのエンドポイントは同時に実行されません。グループの名前 (gpu1、remote1 など) は管理者が付け、空のときは `gpu1`、`openai` 行と `anthropic` 行は `cloud` になります。

スケジューラはバッチ開始時にグループを調停役 (`ai_router_core::arbiter`) から借り、同じグループに載っているモデルを降ろしてから自分のモデルをロードします。降ろす範囲は、どちらのワーカーでもグループの全エンドポイントです (両方が同じ runner `workers::stage_batch` を使う)。たとえば remote1 で Yomitoku から Ollama に切り替えるときは、Yomitoku を先に降ろします。逆に、同じサービスを複数のグループに登録すると、グループごとに並行して動くので処理を分散できます。

どのモデルを使うかは、呼び手が持つ用途の割り当てで決まります。チャットサーバーは、トークンの `connections` が許す行 (AI-Router の行か束) の `id` を、そのまま `model` に入れて頼みます。キャプションは、キャプションに割り当てたモデルのうち、AI-Router が落ちていないと答え、画像を読めるものを、バッチごとに 1 つ選び、窓の頼みごとの `model` にその `id` のまま入れます。どのグループのどの行を載せるかは AI-Router が決めます。割り当てが `[]` なら、インデックスはキャプション無しで完了します。

URL にはパス接頭辞を含められます。別ノードの AI サービスは AI-Router (トークンで使う) を通して使うもので、AI サービスの口は外に開きません。AI-Router の API は [ai-router.md](ai-router.md)、ノードの作り方は [setup.md](setup.md) です。表の行の `api_key` は、その行の URL のサーバー (OpenAI など) が求める鍵です。この機械の `ai-embedding` の行は鍵を持ちません。

バックエンド・ワーカーの AI 向け HTTP クライアントは、Ollama 呼び出しを含め、行の鍵をその行の URL への要求にだけ付けます (AI サービスは `ai_router_core::http::RowServer`、Ollama は `llm_wire::ollama::Ollama`)。鍵の無い同じ機械の行も、鍵のある行も、同じコードで動きます。どの行も、ほかの行の鍵を運びません。LLM の行はどの系統でも `llm_wire::llm::LlmClient` を通して呼びます (クレート `llm-wire`。[ai-router.md の「Release の crate」](ai-router.md#release-の-crate))。また全サービスがバイト列 (base64 / multipart) で入力を受け取るため、ノード間で共有ファイルシステムは必要ありません。

### キューの同時実行制御

インデックスのタスクは、親タスクと子タスクに分かれます。インデックスの親タスクは、ファイルの種類に応じてキャプション・OCR・文字起こしのキューに子タスクを展開し、展開後は `waiting` になります。最後の子タスクが結果を報告すると、親タスクは自動で再アクティブ化されます。子タスクが恒久的に失敗したときはエラー結果として記録され、親タスクは警告付きで仕上げに進みます。

インデックスワーカーは子タスクを、モデルのステージごとのバッチで処理します (キャプション → OCR → 文字起こしの順に見る)。やることの一覧 (キュー) はワーカーが持ち、AI-Router には「このモデルの仕事が何件あって、一番古いのが何秒待っているか」の数だけを伝えます。1 バッチの流れは次のとおりです。

1. ステージのキューに仕事があるかを見る
2. ステージのモデルの窓を AI-Router に頼む (件数と古さを添える。順番が来なければ何も claim せず、3 秒ごとにもう一度頼む。AI-Router は需要を 1 分覚えるので、頼み直すことが順番を保つ)
3. 窓をもらったら、まとめて claim する (`AI_INDEX_BATCH_SIZE` 件まで)
4. 窓の下 (`X-AI-Window`、クラス `batch`) で 1 項目ずつ処理する。窓は 20 秒ごとに更新し、残りの件数と古さを伝える
5. AI-Router が窓を引き取る (`yield`: 急ぎの仕事が同じグループの別のモデルを待っている) と、手元の 1 項目を終え、始めていない項目は試行回数を使わずにすぐキューへ返し、窓を返す。もう一度窓を頼み直す
6. キューが空になれば窓を返す

どのモデルをいつ載せるか、同じグループのモデルをいつ下ろすかは AI-Router が決めます。ワーカーはモデルを下ろさず、グループも借りません。

#### エンジンが無いとき・届かないとき

- **行が無い (未設定)**: その段はキューに入れません。スイッチが求めているのに行が無い段は、ファイルのインデックスの記録 (未対応の段) に残し、その段に行が足されると、reconcile がそのファイルを拾い直します (設定の保存で行が増えたら、30 分を待たずに)。動画の文字起こしだけは、whisper の行が無くても字幕のトラックを読みます (モデルは要りません)。写真の顔・画像埋め込みも、行が足されると足りない分を拾い直します。
- **行はあるが届かない**: タスクはキューで待ち、試行回数を使いません (60 秒ごとに見直す)。送った 1 件の最中にサービスが落ちたときは、その 1 件だけをキューで数えて試し直します (サービスを落とすファイルが回り続けないように)。AI-Router の埋め込みか Qdrant が届かない間は、親タスク (インデックス・削除・名前の変更) を取らずに待ちます。

ステージごとに窓は同時に 1 つで、同じグループに載せられるモデルの数や順番は AI-Router が決めます。顔・画像埋め込みのバッチは、バックエンドの写真インデックスワーカーが同じ仕組みで動かします。1 項目は 1 回に 1 つの要求だけを送るので、窓が許す同時件数 (`max_in_flight`) を超えることはありません。高解像度化 (realesrgan) は、まだこの機械の GPU のグループを借りて動きます (段 C4)。

| 設定 (env / 管理画面) | 既定値 | 内容 |
| --- | --- | --- |
| `AI_INDEX_BATCH_SIZE` | 128 | ステージ主導バッチで一度に処理するファイル数 |

タスクは SQLite (`task_queue` テーブル) に永続化され、クラッシュ時はリース期限切れで自動再配布されます。

GPU のモデルは、調停役がグループごとに持つ表で出し入れします。バッチは、段のモデルの「使用」を取ってから走り、終わると使用を返します。モデルは返した後も載ったままで、同じグループで別のモデルが要るときに、使用が無いモデルだけが下ろされます (使用のあるモデルは下ろされず、別のモデルはクラスの順で待ちます)。同じモデルなら載せ換えません。下ろす操作は、モデルの送り先ごとに次のとおりで、アンロードの完了を確かめてから次のモデルが始まります。

LLM のサーバーが「まだ持っている」と答えたとき (処理中の `408`・`409`・`429`、`5xx`、確かめ直しても載ったまま) は、次のモデルを読み込ませません。そのモデルは表に残り、待っている呼び出しは 2 秒置いて下ろす要求を出し直します。呼び出しの待ち (`model_wait`) が切れたら `503 model_busy` を返します。待っても変わらないもの (下ろす道が無い・鍵の誤りなどのほかの `4xx`・サーバーが答えない) は、ログに残して先へ進みます (model-switch-unload-refused-2026-12-02.md)。

- Ollama: そのモデルだけに `keep_alive: 0` を送った上で、`/api/ps` から消えるまで確かめ直す (1 秒おきに最大 30 回)。同じサーバーの別のモデルは下ろさない
- AI サービス (OCR・顔・画像埋め込み・文字起こし): `POST /api/ai/unload` が、解放完了後に応答が返る同期処理になっている
- `openai` 行 (`router_mode` が真): llama-server をモデルを指定せずに起動した router mode の行だけ、サーバーの根 (URL の末尾の `/v1` を除いたところ) へ送る。`GET /models` でそのモデルの `status.value` が `loaded` か `loading` であることを確かめてから、`POST /models/unload` を 1 回送り、`GET /models` が `unloaded` や `sleeping` などになるまで見る (1 秒おきに最大 30 回)。載っていないモデルと、`status` を返さない単体のサーバーには、一覧を読むだけで何も送らない。鍵はその行の `api_key` (`Authorization: Bearer`) で、その行の URL にだけ付く。処理中の `408`・`409`・`429` は 1 秒おきの見直しのうちに送り直す。下ろせなかったときの扱いは上のとおり。ロードは送らず、次の呼び出しがルーターの自動ロードで載せる (`--no-models-autoload` のサーバーは対象外)。真の行は下ろせる行なので、同じグループに他のサービスやモデルを置ける
- `strata` 行: `POST /v1/unload?wait=60` を、`GET /health` の `loaded` を見ずに送る。起動中の Strata は `loaded: false` と言いながら VRAM を取るため。Strata は、走っている要求 (止めた `batch` の呼び出しや、起動) が終わってから下ろして答える。詳しくは [backends/strata.md](backends/strata.md)
- `tts-wrapper` 行: `POST /unload` (`force` は付けない)。他の呼び手が使っていて `409` が返れば、5 秒おきに最大 3 回やり直し、だめなら諦める。ラッパーは VRAM を言わないので、順番待ちは大きさ不明として 1 つずつ載せる
- `triposr` 行: `POST /unload` (`full` は付けない。モデルは RAM へ退く)。推論が終わるまで答えず、答えにモデルが GPU に残っていれば失敗とする (時間切れ 120 秒)。`/status` の `vram_reserved_mb` を、載っているときのモデルの大きさとして順番待ちに渡す
- `hyperflow` 行: `POST /api/offload {"target": "gpu", "force": false}`。ジョブが動いていれば `409` で、失敗ではない。モデルはジョブの間だけ載るので、大きさは言わず、1 つずつ載せる
- `openai` 行 (`router_mode` が無いか偽): アンロード命令が無いので何も送らない (単体の llama-server はプロセスの寿命だけモデルを持ち続け、クラウド API はそもそもローカル VRAM を使わない。この行のグループは、これまでどおりほかのサービスと分け合えない)。`router_mode` は自動では判定しない。クラウド API に `/models/unload` を送らないよう、管理者が行に書く

ベクトル埋め込み (BGE-M3) は AI-Router の埋め込みの行で、ほかのモデルと同じ規則 (使うときだけ載り、アイドル 600 秒か別のモデルが部屋を要るときに下りる) で動きます。インデックスは `batch` (専用の窓の下、16 件ずつ)、検索の問い合わせは `interactive` で頼みます。下りたあとの最初の 1 件は、モデルを載せ直す分 (数秒) 遅れます ([ai-router.md](ai-router.md#埋め込みを常駐から外したこと-呼び手への影響))。

#### 埋め込みのモデルが変わったとき

文書のコレクションに入っているベクトルは 1 つのモデルのものです。最初のベクトルを作ったとき、モデルの名前と次元を記録します。AI-Router の埋め込みの行 (`capabilities`) や答え (`/v1/embeddings` の `model` とベクトルの長さ) が記録と違うと、別のモデルのベクトルは比べられないので、インデックスは新しいベクトルを作らず (ファイルは試行回数を使わずキューで待つ)、検索は問い合わせの埋め込みを頼まずに字句で答えます。設定画面の AI-Router の欄に警告が出て、管理者が「再インデックスを始める」を押すと、文書のコレクションを新しい次元で作り直し、全部のファイルを「未インデックス」にして (再取り込みの対象にして) 記録を新しいモデルにします。モデルが読み取った結果 (キャプション・OCR・文字起こし) は残っているので、モデルを呼び直さず、文を埋め込み直すだけです。

### 急ぎの呼び出しの優先実行

インデックスのバッチと、利用者が待つ呼び出し (チャットのターン・読み上げ・利用者のジョブ) を同じ順番で並べると、急ぎの応答は、前のバッチ (最大 `AI_INDEX_BATCH_SIZE` 件) が全件を処理し終えるまで始まりません。そこで AI-Router は、順番待ちのクラス (`interactive`・`user_job`・`batch`) で優先します ([ai-router.md の「順番待ち (GPU)」](ai-router.md#順番待ち-gpu)と「窓」)。

- 同じグループの別のモデルを `interactive` か `user_job` の呼び出しが待っていると、AI-Router は、バッチの窓の更新に `yield` (`reason: urgent`) を返します。インデックスワーカーは実行中の 1 アイテムを終えた時点で止まり、始めていない項目を試行回数を使わずキューへ返して、窓を返します。
- 急ぎの呼び出しは、載っているモデルの使用が空き次第、バッチのモデルを下ろして自分のモデルを載せます。使用のあるモデルは下ろされません。
- 止まったワーカーは、急ぎの仕事が済んだあと、もう一度窓を頼んで続きを処理します (窓の順番は AI-Router が決めます)。
- LLM の行は、枠 (`max_parallel`) が埋まっていると、呼び出しが順番を待ちます。枠は利用者ごとの順番で渡します (下の「LLM の行の枠」)。

Ollama の行でモデルがサーバーに無いときは、AI-Router の中の `llm-wire` が自動で pull を走らせます (同じモデルの pull は 1 本ずつ。進捗は 5 分止まると失敗にし、全体の時間上限はありません)。

### 複数のエンドポイント

エンドポイントを増やすには、上のエンドポイント表に行を足します (カンマ区切りで複数の URL を並べる設定はありません)。表が空か壊れているときは、全部のサービスが同じホストの既定のポート ([deploy/ai-services.json](../deploy/ai-services.json) の port) にある表 (グループ `gpu1`) を使います。エンドポイントを決めるのはこの表だけで、サービスごとの URL の設定はありません。形の壊れた行・知らないサービスの行・URL が空の行は、その行だけを捨てます。

- チャット — チャットサーバーが、トークンの `connections` が許す行 (AI-Router の行か束) の `id` を、そのまま `model` に入れて AI-Router に頼みます。
- インデックスのステージ (キャプション・OCR・文字起こし) — 行は AI-Router の表 (トークンが使えるもの) から選びます: OCR・文字起こしは、その系統で落ちていない最初の行。キャプションは、割り当て (`ai_assignments.caption`、AI-Router のモデルの `id`。行でも束でもよい) の最初の、AI-Router が落ちていないと答え、画像を読めるもの。窓を頼む相手の行が決まれば、どのグループのどのモデルをいつ載せるかは AI-Router が決めます。AI-Router に行が無いステージのタスクは失敗にし、行が全部落ちているときはタスクをキューで待たせます (試行回数は使いません)。
- 顔・画像埋め込み (写真インデックス) — 同じ仕組みで、AI-Router の `faces`・`clip` の行の窓の下で動かします。
チャットとインデックスを別の GPU に分けたいときは、チャットの行を別のグループにします。キャプションはほかの仕事の少ないグループを自動で選びます。

### 1. 内容抽出 (ファイル種別ごと)

| 種別 | 抽出方法 |
| --- | --- |
| テキスト | そのまま読み取り |
| PDF | `pdftotext` |
| Office 文書 | `soffice` (LibreOffice) で変換して抽出 |
| 音声 | whisper.cpp (ai-whisper がバッチの間 `whisper-server` を子プロセスとして常駐させる。モデル `ggml-large-v3-turbo`、16 kHz にリサンプル) で文字起こし。サーバーが失敗したり同じ句を繰り返したりしたときだけ `whisper-cli` で起こし直す |
| 動画 | 文字起こし (テキストの字幕トラックがあればそれ、無ければ whisper.cpp) + フレームのキャプション (キャプションに割り当てたビジョン対応の行。Ollama でも OpenAI 互換でもよい。下の段落) |
| 画像 | キャプションに割り当てたビジョンモデル (割り当てが無ければ上の表のとおり) によるキャプション + ai-worker の OCR |

動画の内容検索には、フレームごとの画像ベクトルを使います。キーフレームを動画 1 秒あたり 2 枚 (`PHOTO_VIDEO_KEYFRAME_MAX_FPS`) まで埋め込み、直前に残したフレームとの cosine が 0.90 を超えるものは間引いて、`photo_clip_v1` へ 1 フレーム 1 点で登録します。検索は `group_by=ino` で 1 動画 1 件に畳み、当たったフレームの時刻を返します。

フレームキャプションは、ビジョンモデルに動画の場面を文章で説明させるものです。動画の最後まで一定の間隔でキャプションすると、3 時間の動画は 60 秒間隔で 180 回になり、1 回ごとに数秒ずつ GPU を使います。内容検索は上のとおりフレームのベクトルで行うので、そこまでの枚数は要りません。そこで、写真インデックスが出したシーンの代表フレームだけを `AI_INDEX_VIDEO_MAX_CAPTION_FRAMES` (既定 12) 枚まで説明させます (シーンが上限より多いときは、長く続くシーンを残す)。

写真インデックスの処理がまだ済んでいない動画では、`AI_INDEX_VIDEO_FRAME_INTERVAL_SECONDS` (既定 60 秒) 間隔で位置を取り、上限を超えたらその中から等間隔に上限の枚数だけ選びます。最初のフレーム位置は 5 秒以上の動画は 5 秒、5 秒未満は 0 秒です。抽出間隔は管理画面の「動画フレーム取得間隔（秒）」からも変更できます。

字幕トラックがある動画は文字起こしをしません。`ffprobe` でテキスト系の字幕を見つけたら `ffmpeg -f webvtt` で取り出し、そのまま文字起こしとして扱います (whisper の設定が off でも使います)。

抽出結果 (文字起こし・OCR・リッチメタデータ) は内部 API に書き戻され、プレビューの文字起こしパネルや OCR 領域選択でも使われます。

### 2. チャンク化

行ベースで約 1,800 文字 (OCR は 1,600 文字) ごとに分割します。前のチャンクの末尾を最大 3 行 (チャンクの 1/3 まで) 重ね、チャンクより長い 1 行はその長さで切り、ソースコード (`py` `rs` `ts` `js` `c` `cpp` `java` `go` `php` など) は関数・クラスの行で区切ります。各チャンクは `IndexUnit` になります。

ファイル名 (`filename: <名前>`) を持つのはファイルごとの `metadata` のユニットだけで、本文のチャンクには入れません。そのため改名は、名前の変更のタスクでそのユニットを書き換えるだけで済みます。

### 3. 埋め込みとベクトル登録

- 埋め込みは、AI-Router の埋め込みの行 (`ai-embedding.service` が、最初の要求で `llama-server --embedding --pooling cls` を子として起こす。ポート 6900) の `/v1/embeddings` で生成します。モデルは使うときだけ載り、使われない時間が 600 秒続くか別のモデルが部屋を要ると下りるので、下りたあとの最初の 1 件は数秒遅れます。既定モデルは BGE-M3 (Q8_0 GGUF) で、ベクトル次元は 1024 です。
- ベクトルは Qdrant (既定 `http://127.0.0.1:6333`) の文書のコレクションに登録されます。

### 検索

文書の検索 (呼び手のアプリのツール `search_rag` など) は、同じ埋め込みモデルでクエリをベクトル化し、Qdrant を検索します。複数クエリの any/all マッチや、写真の人物名によるクエリ展開に対応します。

## LLM の行の枠

- **枠は利用者ごとの順番で渡します** (`ai_router_core::llm_slots`、[ai-router-2026-11-01.md](AI/plan/done/ai-router-2026-11-01.md) A3。利用者は見出し `X-AI-End-User` か、OpenAI の `user`・Anthropic の `metadata.user_id` で名乗る)。行の枠が全部使われているとき、空いた枠は、その行の枠を最後にもらったのが一番前の利用者に渡します (まだもらっていない利用者が先)。同じ利用者の中は届いた順です。1 人が 4 件、別の人が 1 件待っていれば、順に「1 人目・2 人目・1 人目・1 人目・1 人目」の枠になり、2 人目は 1 人目の 4 件が終わるのを待ちません。以前は届いた順で、1 人の 4 件の後ろに並んでいました。
- 枠を待つ上限は 600 秒です (`rows_busy`。[ai-router.md](ai-router.md#束と行の選び方))。過ぎた呼び出しは「モデルがほかの依頼で埋まっていました」と失敗し、枠の待ち行から外れます。要求に見出し `X-AI-Wait-Events: 1` があれば、待ちを 2 秒より長く続けた答えは、待ちの知らせ (`ai_router_wait` の `ahead`) で「前に N 件」を知らせます ([ai-router.md の「拡張の見出し」](ai-router.md#拡張の見出し))。

## ai-worker (Python)

[apps/ai-worker/](../apps/ai-worker/) は FastAPI のサービスで、`AI_WORKER_MODE` ごとに別のプロセス (ai-yomitoku / ai-face / ai-clip / ai-kokoro / ai-separator / ai-birefnet) として動きます。birefnet (画像の背景を消す) は独自の約束 ([backends/birefnet.md](backends/birefnet.md)) で話し、kokoro (読み上げ) と separator (音源の分離) は、重い AI サービスの約束 ([ai-service-protocols.md](ai-service-protocols.md)) で話すエンジンで、後ろのほうで述べます。モードとポートは [deploy/ai-services.json](../deploy/ai-services.json) の `runtime` が `ai-worker` の行で、プロセスは自分の系統のポートで待ち受けます。1 つのプロセスは 1 つのモデル群のアプリ (`main.create_app(family)`) で、そのモデル群のエンドポイントだけを持ちます。モデルは `ocr_worker.py`・`face_worker.py`・`clip_worker.py` に 1 つずつです。プロセスは鍵を確かめず、127.0.0.1 でだけ待ち受けます。ループバックで繋げる利用者は nftables が絞ります ([setup.md](setup.md))。別の機械から使うときは、AI-Router がトークンを確かめます ([ai-router.md](ai-router.md))。要求の本文だけを読み、パスを受け取ってファイルを読むことはしません。画像は multipart/form-data だけで受けます (base64 の JSON は受けません)。AI-Router の側のクライアントは `ai_router_core::ai_service_client` の 1 つです。

OCR・顔検出・類似判定・意味検索の有効/無効はバックエンドだけが持ち、off の機能は呼びません (管理画面で変えると再起動なしで効きます)。OCR のデバイスは呼ぶたびに送ります。モデルなどそのほかの設定は `ai-worker.env` から読むので、変えたらサービスの再起動が要ります。

| エンドポイント | サービス | 機能 |
| --- | --- | --- |
| `POST /api/ai/ocr` | yomitoku | Yomitoku による日本語対応のドキュメント OCR (`image` パート 1 つ、`?device=`)。段落・表・図のレイアウト座標 (0〜1 正規化) 付き |
| `POST /api/ai/faces` | face | 顔検出と顔の埋め込み。`images` パートを入力順に並べ、`options` パートの JSON に `frame_ms` (1 枚に 1 つ)。応答は `{"results": [{"faces": [...]}]}` で入力順、失敗した要素だけ `error` を持つ |
| `POST /api/ai/embed` | clip | 画像埋め込みと 64bit 知覚ハッシュ (`options.include_perceptual_hash`、既定は true)。入力と応答の形は `faces` と同じで、画像は 1 回の forward にまとめる |
| `POST /api/ai/encode-text` | clip | 検索の言葉を画像と同じベクトル空間に埋め込む (`{"texts": [...]}`) |
| `POST /api/ai/remove-background` | birefnet | BiRefNet (ONNX) で画像の背景を消し、PNG を返す (`image` パート 1 つと `options` の JSON: `output` は `rgba`・`mask`、`model` は `general`・`matting`・`lite`)。onnxruntime のセッションは子のプロセスが持ち、下ろすときは子ごと止める。`GET /api/ai/background-removal` がモデルと画素数の上限 |
| `GET /api/ai/status` | 全部 | そのモデル群の状態。`?ensure_loaded=true` でモデルの強制ロード |
| `POST /api/ai/load` / `POST /api/ai/unload` | 全部 | そのモデル群のロード / アンロード |

- 顔検出/埋め込み: InsightFace (`buffalo_l`) を ONNX Runtime で実行します。実行プロバイダは CUDA → CPU の順にフォールバックし (インストーラが入れる ONNX Runtime は CUDA 版か CPU 版で、AMD と Intel の GPU では CPU で動く)、InsightFace が使えない場合は OpenCV Haar カスケードにフォールバックします。
- 画像埋め込み: transformers の `AutoModel` で、既定は `google/siglip2-base-patch16-256` (768 次元) です。画像埋め込みには CLIP がよく使われますが、英語専用の CLIP では、同じ画像に対する日英プロンプトの上位ラベル一致率が 26% (実写真 80 枚、2026-09-20 実測) しかなく、日本語の意味検索が成立しません。SigLIP 2 は 57.5% で、日本語のクエリをそのまま埋め込めます。CUDA では fp16 で動かし、エラー時は fp32 にフォールバックします。バッチ入力は 1 回の `get_image_features` にまとめます (上限 `AI_WORKER_MAX_INFERENCE_BATCH`、既定 16。超えた分は分割)。
- テキスト埋め込み (画像検索用): `POST /api/ai/encode-text` が同じモデルの `get_text_features` で、クエリを画像と同じベクトル空間に埋め込みます。SigLIP 系はテキスト側に `padding="max_length"` が要るので、モデルによって切り替えます。
- モデルリーパー: 30 秒ごとに見て、120 秒使われていないモデルをアンロードし、VRAM をネイティブスタックに返します。次のリクエストで自動再ロードされます。何もしない時間が `AI_WORKER_IDLE_RESTART_SECONDS` (既定 600 秒) 続くと、プロセスごと再起動してメモリを OS に返します。

## 写真 AI (Photo Explorer)

写真ワーカー群がインデックス・プレビュー・類似判定を行い、結果はフロントエンドの Photos タブ (タイムライン / アルバム / 人物 / 検索 / 類似 / 場所) に反映されます。

- 顔クラスタリング — ai-worker の顔埋め込みをもとに人物クラスタを作ります。UI からクラスタの統合・分割・顔の割当/除外/確認、人物への名前付けができます。
- 類似グループ — 画像埋め込み (既定は SigLIP 2) と知覚ハッシュで類似・重複写真をグループ化し、重複削除に使えます。
- 写真プレビュー — 閲覧用の軽量プレビュー (画像は WebP、動画は WebM) を生成します。
- 統合写真検索 — Photos タブの検索欄とチャットの `photo_search` (呼び手のアプリのツール) は、同じ融合検索を使います。検索語があると、3 つの retriever で同時に探します。
  - 画像そのもののベクトル: クエリを画像と同じモデル (既定は SigLIP 2) で同じベクトル空間に埋め込み、Qdrant の `photo_clip_v1` を検索します。動画はキーフレームごとに点を持ち、当たったフレームの時刻も返します (検索結果の動画にその時刻が出て、そこから再生できます)。
  - キャプション・OCR・ファイル名のテキストのベクトル (文書と同じ Qdrant のインデックス)
  - 字句インデックス (SQLite の FTS5。日本語は 2 文字ずつに分けてインデックスに入れるので、「東京」のような 2 文字の語でも当たります)

  ベクトルの 2 つは、上位 300 件から関係の薄いものを足切りで落とします。足切りの値は埋め込みモデルごとの表 (`common/embedding_profile.rs`) にあり、表に無いモデルを測るときは設定 (`PHOTO_SEARCH_CLIP_MIN_SCORE`・`PHOTO_SEARCH_CLIP_MIN_MEDIAN_RATIO`・`PHOTO_SEARCH_TEXT_MIN_SCORE`) で上書きします。字句インデックスは当たったものだけを返します。3 つを順位で融合 (RRF) してから、人物・カメラ・場所・撮影日時の条件を SQL の AND で絞り込みます。チャットでは各カテゴリ内の any/all も選べます。Photos タブで検索語が空なら、撮影日時の順の一覧です。検索語のベクトル (CLIP と、キャプション・OCR 用の BGE-M3) は AI-Router に `interactive` で頼みます。画像のベクトルが使えないとき (AI-Router に届かない・CLIP の行が落ちているなど) は残りの 2 つで、AI-Router に全く届かず、埋め込みのモデルが変わって止めているときは字句インデックスだけで返し、検索欄の下にそう出します。文書の検索 (`search_rag`) も、ベクトルが得られないときは、単位ごとの字句の索引だけで答えます ([ai-router.md](ai-router.md#インデックスと検索-段-c2) の「字句の索引」)。

## 画像の高解像度化・要約・Web 検索

- 画像の高解像度化 (アップスケール) — Real-ESRGAN のネイティブ実装 (`realesrgan-ncnn-vulkan`) を **AI-Router** が動かします (`POST /v1/jobs` の `upscale`)。呼び手は画像を PNG に直して送り、できた PNG をフォルダに保存します。AI-Router がこのトークンに高解像度化を使わせ、落ちていないときだけ出ます。呼び手が指すモデルの id は `GET /v1/engines` の `upscale.models` (`caidas/swin2SR-…` の 5 つと `xinntao/RealESRGAN_x4plus_anime_6B`。[ai-router.md](ai-router.md#高解像度化-upscale))。AI-Router が動かすプログラムの側のモデルの名前 (`realesrgan-x4plus`・`realesrgan-x4plus-anime`・`realesr-animevideov3`) は、呼び手には見えません
- AI 要約 — ファイルごとの要約を生成し、サイドバーに表示
- Web 検索 — AI-Router の `POST /v1/search` が、この機械の SearXNG に語を渡します ([ai-router.md の「Web 検索」](ai-router.md#web-検索-post-v1search))。チャットの `web_search` は、チャットサーバーがそれを呼びます

## AI チャット

チャットは AI-Router のものではなく、RAG-System (`sskrc/RAG-System-2`) のものです。ここにあったチャットの記述 (モデルの選び方・思考の深さ・確認のカード・ファイルのツール・生成の道具・声とカメラ・MCP・`http_request`・`create_simulation` ほか) は、RAG-System の文書へ移しました (記録 [docs-cleanup-v2-2026-11-15.md](AI/prs/docs-cleanup-v2-2026-11-15.md))。AI-Router の側から見えるのは次だけです。

- 互換 API: チャットサーバーは `POST /v1/messages` (Anthropic の形) で LLM の行を呼びます。拡張の見出し (要求の `X-AI-End-User`・`X-AI-Wait-Events`) と、クラスの見出し `X-AI-Priority` が使えます ([ai-router.md の「POST /v1/chat/completions・POST /v1/messages」](ai-router.md#post-v1chatcompletionspost-v1messages))。
- 道具が頼む API: 文字起こし・読み上げ・画像と音楽と動画とメッシュの生成・高解像度化・音の分離・Web 検索は、AI-Router のジョブと API です (`POST /v1/jobs`・`/v1/audio/*`・`/v1/images/generations`・`/v1/search`)。AI-Router は呼び手のファイルを預からないので、入力は要求の本文で送り、出力は応答の流れで受けます。
- 使えるもの: `GET /v1/capabilities` が答えます (モデル・サービスの死活・上限)。チャットのツールの一覧はチャットサーバーの `/v1/capabilities` が出します。
- 行の欄: 思考の深さ (`thinking`・`thinking_level`・`thinking_levels`・`thinking_wire`)・画像 (`images`)・窓 (`context_length`) は、LLM の行の欄です (上の「エンドポイントとグループ」)。

チャットの道具の一覧は RAG-System の `docs/AI_Chat.md` の「ツール一覧」、ハーネスの動きは `docs/chat-harness.md` です。

## 読み上げ・音源の分離・画像と音楽の生成 (重い AI サービス)

読み上げ (`tts`)・音源の分離 (`separation`)・画像の生成 (`image-gen`)・音楽の生成 (`music-gen`) は、`docs/ai-service-protocols.md` の約束で話す系統です。音楽には、YuE2-Turbo の API そのもので話す系統 `yue2-turbo` もあります (同じ文書の「`yue2-turbo`」)。バックエンドは系統の約束だけを知り、エンジンの名前を見ません。エンジンを替えるのは、同じ約束で話す別のエンジンの行に替えることで、バックエンドのコードは変わりません。

| 系統 | このリポジトリが動かすエンジン | 動かし方 |
| --- | --- | --- |
| `tts` | Kokoro (Kokoro-82M。日本語の声 5 つ) | ai-worker の `kokoro` のモード。`INSTALL_AI_KOKORO` |
| `separation` | UVR-MDX-NET (python-audio-separator) | ai-worker の `separator` のモード。`INSTALL_AI_SEPARATOR`。重みは上流から取り sha256 で固定する (リリースの束には入れない) |
| `image-gen`・`music-gen` | 無し (FLUX.2・YuE2 などは別の機械に、約束で話す層を載せて立て、行の URL に入れる) | 行を足すだけ。セットアップは何も入れない |
| `yue2-turbo` | 無し (別の機械で YuE2-Turbo をそのまま立て、行の URL と鍵 `YUE2_API_KEY` を入れる) | 行を足すだけ。重みを下ろせないので、GPU のグループは他のサービスと分ける (分けないと設定の検査で断る) |

- **エンジンを動かすのは AI-Router です** (段 C4)。呼び手のアプリは、読み上げ・分離・画像と音楽の生成・高解像度化・字幕の翻訳を、AI-Router のジョブと API (`/v1/jobs`・`/v1/audio/speech`・`/v1/images/generations`・`/v1/chat/completions`) に頼みます。GPU の順番は AI-Router が決めます。利用者が画面の前で待つもの (吹き替え・読み上げ・チャットが待つジョブ) は `interactive`、それ以外の利用者のジョブ (分離・生成・高解像度化・字幕の翻訳) は `user_job` で頼みます ([ai-router.md](ai-router.md#ファイルのジョブ-段-c4))。エンジンが何を作れるか (モデル・声・長さ・上限) は、AI-Router の `GET /v1/engines` の答えで読みます (段 R8。AI-Router が巡回のたびに実エンジンに尋ねて持ちます)。ジョブは行を名指しせず、分離はモデル・読み上げは声・曲は系統 (`music-gen`・`yue2-turbo`)・画像は大きさと枚数を言って、行は AI-Router が選びます ([ai-router.md](ai-router.md#get-v1engines))。この節の「行」は、AI-Router の表の行のことです。
- 外から来るバイト列は上限を決めて読み、形を確かめてから使います。音は ffmpeg で、画像は寸法とデコードで確かめてから保存します。AI-Router には、利用者のファイルの容れ物 (mp4 など) を渡さず、呼び手が ffmpeg で作った FLAC (分離・カバー) か PNG (高解像度化) だけを渡します。
- **読み上げ**: `POST /api/fs/ai/speech` が文を 4,096 字まで受け、AI-Router の `POST /v1/audio/speech` に `interactive` で渡し (AI-Router が文の切れ目で切って読み、1 つの WAV に繋ぎます)、WAV の形を確かめて返します (保存しません。利用者ごとに同時 1 本)。声とクレジットは `GET /api/fs/ai/speech/engine`。音声のプロジェクトファイル (A.I.VOICE の `.aieproj`・A.I.VOICE 2 の `.aieprojx`・VOICEVOX の `.vvproj`・AivisSpeech の `.aisp`・CeVIO のトークの `.ccs`/`.ccst`) は、中の文だけを読んで表に出し、声はどれも Kokoro で読み上げます (調声は再現せず、ファイルが指す外のファイルはたどりません)。
- **音源の分離**: ファイルの詳細パネルの「音を分ける」(ダイアログでモデルと出力形式 flac・wav・mp3)、チャットの `separate_audio` (確認待ち)。ffmpeg で最初の音声トラックを FLAC (44.1 kHz・ステレオ・16 bit) にして AI-Router に渡し (AI-Router がエンジンの WAV にします)、できた stem を選んだ形式で元のファイルと同じフォルダに `<元の名> (ボーカル).flac` のように保存します (同じ名前があれば上書きせず `_1` が付きます)。使えるモデルは AI-Router が答えたものだけ (行の `allowed_models` が許すもの)、録音の長さは `SEPARATION_MAX_MINUTES` (既定 30 分) までです。
- **画像と音楽の生成**: チャットの `generate_image`・`generate_music`・`generate_music_turbo`・`cover_music` (チャットの道具の側。上の「AI チャット」)。要求は行の上限 (`max_images`・`max_image_side`・`max_duration`) とエンジンの能力に切られ、承認のあとに利用者のジョブが走り、できたファイル (曲と楽譜) を 1 つずつ保存先に入れます。曲が上限で切れたとき (`truncated`)・一部の曲だけ失敗したとき (`partial_failed`) は、ジョブの `warnings` で知らせます。楽譜が方言として読めるかは AI-Router も確かめない (長さだけを見る) ので、楽譜を作る・読む呼び手が確かめます ([ai-service-protocols.md](ai-service-protocols.md))。
- **楽譜を見る**: 音楽生成の楽譜 (`.abc`、YuE2 の ABC の方言) を MusicXML・要約・誤り (行・声部・小節つき) に読むのは、呼び手のアプリです。AI-Router は楽譜を読まず、長さだけを見ます ([ai-service-protocols.md](ai-service-protocols.md))。呼び手のアプリは、読んだ結果を楽譜・DAW・文字の 3 つのタブで開く画面を持てます。解析は文字を 64,000 字まで受け、誤りは文字のタブに並べます (保存はしません)。

## 動画・音声・画像のそのほかの機能

- **字幕の翻訳**: 動画の文字起こしの cue を、LLM で別の言語 (11 言語) に訳して、動画に重ねて出します。文字起こしのパネルの見出しから言語を選びます。`POST /api/fs/files/:uuid/subtitle-translate` が、サーバーが読んだ cue を 20 件ずつ JSON の行で流し、数が合わなければ 1 回訊き直し、それでも違えば原文を出します。保存せず、訳はメモリに 30 分だけ写します。使うモデルは用途の割り当ての「字幕の翻訳」(AI-Router のモデルの `id`。無ければチャットのモデルと同じ行。複数なら落ちていない最初のもの) で、`model` にその `id` を入れて AI-Router の `/v1/chat/completions` に、人が完了を待つジョブの優先度 (`user_job`) で頼みます。共有リンクの訪問者は使えません。翻訳の行が無いか、どれも届かないときは、言語のメニューを出しません。
- **吹き替え**: 動画のプレイヤーのボタンから言語を選ぶと、音の分離で作った伴奏に、訳した台詞を読み上げの声で重ねます。分離・読み上げ・翻訳の LLM のどれか 1 つでも、行が無いか届かないときは、ボタンを出しません (進んでいる吹き替えは、止められるようにボタンを残します)。画面はこの判断を `/api/fs/jobs/capabilities` の `dubbing`・`subtitle_translation` で受け取り、30 秒ごとに聞き直します。
- **シークバーの場面**: 動画ごとに、アップロードや変更のあとにワーカーが 1 回の ffmpeg でストーリーボード (縮小したキーフレームを 1 枚に並べた JPEG) を作り、シークバーのホバー (スマホは押して動かす間) に場面と時刻を出します。作られるまでは時刻だけで、要求では作りません。
- **変換の詳細モード**: 変換のダイアログの「詳細」で、コンテナ (この ffmpeg が 1 つのファイルに書けるもの)・映像/音声/字幕を「既定・エンコード・コピー・書き出さない」から選び、エンコーダを名前で選び、解像度・フレームレート・CRF かビットレート・切り出し・メタデータを決められます。組み合わせは、ジョブを作る前に ffmpeg に 0.2 秒分を書かせて確かめ、できなければ理由を返します。入力の許可の一覧は広げず、利用者の文字列を ffmpeg の引数に直接は入れません。チャットの `ffmpeg_convert` も同じ型です。
- **マウスカーソル `.ani`**: ブラウザでフレームを再生するプレビューと、最初のフレームのサムネイルを出します (パーサは長さと数に上限を持ちます)。

## AI バックエンドの設定画面

呼び手のアプリの管理者の設定の「AI バックエンド」の節は、AI-Router の場所 (URL とトークン) と、「何に使うか」(用途ごとのモデルの選択。選択肢は AI-Router の `/v1/models` の行と束。AI-Router に届かないときは、保存した値を出して、届かないことを言います) だけを編集します。AI-Router の状態 (つながるか・使える機能) も出します。エンドポイントの表 (どこで何が動いているか・行のカード・つながるか・載っているか) と束の編集は AI-Router の管理画面 (`apps/ai-router-admin`) にあります。行に出す項目は、系統の表 (`ai_router_core::ai_backends` の系統の特性。`apps/ai-types/src/aiSettings.generated.ts` に生成される表) だけで決まり、画面にサービスの名前の分岐はありません。env が上書きしている値は読み取りで示します。

## デバイスポリシーとフォールバック

| コンポーネント | デバイス選択 |
| --- | --- |
| whisper.cpp | CUDA → ROCm → Vulkan → CPU (プレビルドバイナリを GPU に合わせて選び、使う前に試しに動かす) |
| llama.cpp | CUDA → OpenVINO → Vulkan → CPU (ROCm 版は無く、AMD GPU は Vulkan。同上) |
| ai-worker (ONNX Runtime) | CUDA → CPU (`PHOTO_AI_DEVICE_POLICY` で制御) |
| Yomitoku OCR | auto (既定。空きメモリの多い GPU) / cuda:N / cpu (`AI_OCR_DEVICE`。要求ごとの `device` (`POST /v1/ocr`) でも変えられ、次の OCR から変わる。CUDA が無いときとロード失敗時は CPU に自動フォールバック) |
| Real-ESRGAN | Vulkan |

どの GPU があるかは、セットアップがコンテナの中で 1 回調べて `/etc/ai-router/gpu.json` に書いたもので決まります ([setup.md](setup.md) の「GPU 対応」)。

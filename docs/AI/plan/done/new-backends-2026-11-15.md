# 新しいバックエンド 4 つを AI-Router に足し、ai-chat の道具にする方針

> 2026-11-15: 進捗表の全段 (P0a・P0b・R1・L1・T1・M1・V1・D・C1〜C4) が ✅ になったので、`done/` に移した。「実エンジンを見て直す」作業は、利用者の指示で計画から削除した (下の最初の注)。

> **2026-11-15 利用者の指示: 「実エンジンを見て直す」作業は、この計画から削除した。** 別の PC の実エンジン (VOICEVOX・COEIROINK・TripoSR・HyperFlow・llama.cpp router mode) での確認と、そこで見つかる不具合の修正は、この計画の範囲に入れない (実エンジンでの確認は未実施のまま。各段の記録の「見られなかったこと」に書いてある)。

調査は [new-backends-2026-11-15.md](../../research/done/new-backends-2026-11-15.md) (事実。**この方針の根拠はそこの節番号で指す**)。2026-11-15。
利用者の言い付け: AI-Router のバックエンドと ai-chat の道具の**両方を並列で**実装させる。細かい UI は後で指示するので、管理画面と chat-ui は最小にする。

## 0. 決めたことの要約

| 対象 | 系統 (`Family`) | 仕事の種類 (`ServiceKind`) | 呼び方 | 取り決め |
| --- | --- | --- | --- | --- |
| llama.cpp のアンロード | (`openai` の行に**行の欄 `router_mode`**) | (`llm`) | arbiter が下ろす (呼び手には見えない) | 行が `router_mode` のとき、`openai` の `release_model` が `POST <サーバーの根>/models/unload` を送り、`GET /models` が `unloaded` か `sleeping` になるまで見る |
| VOICEVOX・COEIROINK | **`tts-wrapper`** (新) | `tts` (既存) | **既存の `POST /v1/audio/speech`** | ラッパーの API をそのまま話す。声の `id` は `voicevox.3`・`coeiroink.140` |
| TripoSR | **`triposr`** (新) | **`mesh-gen`** (新) | `POST /v1/jobs` の `kind: "mesh"` | TripoSR の API をそのまま話す。AI-Router が同期の `/generate` を**ジョブにして包む** |
| HyperFlow | **`hyperflow`** (新) | **`video-gen`** (新) | `POST /v1/jobs` の `kind: "video"` | HyperFlow の API をそのまま話す |

- **新しい系統は、エンジンの API をそのまま話す** (`yue2-turbo` の先例、調査 §2)。「`/api/ai/*` の取り決めの窓口を、3 つのエンジンの前に足してもらう」案は取らない。理由は質: 窓口は**エンジンの手元に翻訳の層を 1 つ増やす** (ラッパーの `kana`・`pitch`・ストリーム、HyperFlow の `/api/offload`、TripoSR の `/status` の VRAM は、窓口を通ると落ちる)。AI-Router 側の読み書きは `ai_service_client/` の 1 面で閉じる。
- 系統の名前は**取り決め**の名前 (`tts-wrapper`・`triposr`・`hyperflow`)。サービス (行が名指す名前) も同じ名前にする (`yue2-turbo` と同じ)。同じ API を話す別の実装は別の行。
- 仕事の種類は `video-gen`・`mesh-gen` を足す (`image-gen` と並べる)。`ServiceKind::ALL` は 12 → 14。トークンの方針の型 `app` に両方を足す。`index` には足さない。
- **TTS は新しい口を作らない**。`POST /v1/audio/speech` が既にある (調査 §3)。呼び手 (ai-chat・RAG-System) は何も変えず、`/v1/engines` の `tts.voices` が増えるだけ。OpenAI の SDK で使える。
- **3D と動画の長い仕事はジョブ**にする (`/v1/jobs`)。同期の独自 `/v1/…` は足さない。ジョブは進み具合・取り消し・再起動の扱い・ファイルの仮置きが全部ある (調査 §3)。`POST /v1/images/generations` のような OpenAI の形は、動画にも 3D にも無い。
- **AI-Router は利用規約を判断しない**。VOICEVOX・COEIROINK のキャラの規約・MiniMax H3 の地域の制限と表示の義務は、呼び手と運用者の責任。AI-Router が持つのは、行の `license_note` (管理者の言葉) と、README・文書の注意だけ (§4 の D)。

## 1. 4 つそれぞれの形

### (a) llama.cpp のアンロード

**`other.md` の読み方**: 利用者の 11-14 の言葉 (ルーターモードの `POST /models/unload` を答えた) と、`docs/ai-features.md` 112 行の「アンロード命令が無いので何も送らない」から、**(i) AI-Router が llama-server の行へ下ろす命令を送る**と読む。これが無いせいで、ローカルの llama-server は同じグループに他のモデルを置けない (`needs_group_alone`)。(ii) 呼び手が AI-Router に「このモデルを下ろせ」と頼む口は、トークンごとの操作が他のトークンの仕事を止める (arbiter の「使用中は下ろさない」を迂回する) ので**足さない**。要るなら管理トークンだけの口 (§6 の質問 1)。

- **事実**: 単体の llama-server にアンロードの API は**無い**。ルーターモード (`--models-dir` など、モデルを指定せずに起動) だけ `POST /models/unload {"model": id}`・`GET /models` の `status.value` がある (調査 §4)。`--sleep-idle-seconds` は呼び手が命令できず、自動。
- **決める**:
  - 行に任意の欄 **`router_mode: bool`** (`openai` の行だけ。既定は偽 = 今までどおり何も送らない)。**自動判定にしない**: クラウドの API (`openai` 行は OpenAI 本体も指す) に `/models/unload` を送らないため。判定は管理者の言葉。
  - `router_mode` の行の `release_model(model)`: `POST <根>/models/unload {"model": <行の model>}` (行の鍵を Bearer で、**その行の URL だけ**へ) → `GET <根>/models` を 1 秒おきに最大 30 回見て、その `status.value` が `unloaded`/`sleeping` になるのを確かめる (Ollama の `unload_and_wait` と同じ作法)。失敗は今までどおり捨てる。**ロードは送らない**: 次の呼び出しがルーターの自動ロードで載せる (`--no-models-autoload` のサーバーは対象外と文書に書く)。
  - `traits.can_unload` と `needs_group_alone` は**系統ごとから行ごとへ**: `openai` の行は、`router_mode` が真なら下ろせる = 同じグループに他のモデルを置ける。偽なら今までどおり (グループは 1 つだけ)。`check_ai_endpoints` の検査はこの行ごとの判定を使う。
  - 単体のサーバー (`router_mode` が偽) には何も送らない。単体のサーバーの下ろし方は**調べない** (API が無いため。再起動は AI-Router の仕事ではない)。
- **未確認 (段 L1 の最初の仕事)**: 同梱の b10087 の `llama-server --help` にルーターモードの旗があるか・`/models/unload` が `--api-key` で守られるか・存在しないモデルや単体のサーバーに送ったときの状態コード。確かめられなければ、README の事実だけで作り、模擬のサーバーの試験で確かめて、実機の確認を「未確認」として prs に残す。

### (b) TTS (VOICEVOX・COEIROINK のラッパー)

- **系統 `tts-wrapper`**、サービス `tts-wrapper`、仕事の種類 `tts`、`runtime` なし (別の機械か、運用者が立てる)。行の URL は `http://<機械>:50031`。
- **話し方**: 声の一覧 = `GET /speakers`、読み上げ = `POST /tts` (`text`・`voice`・`speed`・`sampling_rate` の既定のまま)、状態 = `GET /health` と `GET /engines`、下ろす = `POST /unload` (`force` は付けない)。**`/tts/stream` は使わない** (AI-Router は 1 つの WAV に繋いで返す。文ごとに切って送る既存の道 `speech_text::pieces`/`join` が同じ働きをする。ストリームの返しは OpenAI の `stream_format` の話で、後の段)。`/raw/*` は使わない。
- **声の `id` の写し**: ラッパーの `voicevox:3` → `voicevox.3`、`coeiroink:<uuid>:<style>` と `coeiroink:<style>` → `coeiroink.<style>` (COEIROINK のスタイル ID はキャラの間で一意)。`:` が `Voice.id` の字種に無いため。`name` は `<話者名> (<スタイル名>)` を 64 字まで。`lang` は `ja`。
- **`GET /speakers` が VOICEVOX を起動する問題** (調査 §4 (3)): 巡回では
  - COEIROINK の分は `GET /speakers?engine=coeiroink` (ディスクから読む。起動しない) を毎回。
  - VOICEVOX の分は、`GET /engines` で `running` のときだけ `GET /speakers?engine=voicevox` を聞き、**最後の答えをメモリに覚える** (VOICEVOX の話者は版が変わらない限り同じ)。動いていない間は覚えた分を出す。再起動直後 (まだ一度も聞けていない) は COEIROINK の声だけが出る。読み上げの要求の `voice` が `voicevox.<数>` の形なら、一覧に無くても**形の検査だけで通し**、エンジンの 404/422 を `unknown_voice` にする。
  - こうする理由: 巡回が 15 秒ごとに VOICEVOX を起動すると、arbiter の外で GPU を使い続ける。ラッパーを直してもらう案 (起動しない `/speakers`) は**頼まない** (利用者の持ち物。要望があれば後で)。
- **`about`**: ラッパーは答えない。AI-Router が作る: `engine: "tts-wrapper"`、`credits` は 2 行 ("VOICEVOX" と公式 URL・"COEIROINK" と公式 URL) と、「キャラクターごとの利用規約に従う」旨の 1 行。**クレジットの表記を要求の側で判断しない**。
- **死活**: `GET /health` (認証不要・エンジンを起動しない)。`/raw/{engine}/...` は使わない。
- **GPU**: ラッパーは VRAM を言わない (`/engines` は RSS)。モデルは 1 つずつ載る。GPU 版 (`*_DEVICE=gpu`) は GPU のグループに、CPU 版は**専用のグループ** (例 `voice-cpu`) に入れると、順番待ちの相手にならない (行の `group` は名前なので、管理者が決める。`takes_gpu` は URL の届き先だけを見るので、グループの名前で GPU を使うかは決まらない)。下ろすのは `POST /unload` で、**409 (処理中) は 5 秒おきに最大 3 回やり直し、だめなら諦める** (ほかの呼び手がラッパーを使っている。`force` は他人の処理を壊すので使わない)。
- **互換 API の欄**: `voice`・`speed` (0.5〜2.0)・`input`・`response_format: wav`。ラッパー独自の `pitch`・`intonation`・`volume`・`kana` は**この段では受けない** (`X-AI-Ignored` に出る。要るなら `negative_prompt` のように「エンジンの独自の欄」として後で足す)。
- **規約**: AI-Router は規約を判断しない。README と `ai-service-protocols.md` に「VOICEVOX・COEIROINK のキャラクターの利用規約 (クレジット・商用の可否) は、キャラごとに違い、AI-Router は一律には扱えない。声を選ぶ・生成物を使う側の責任」と書く (§4 の D)。

### (c) 3D (TripoSR)

- **系統 `triposr`**、サービス `triposr`、仕事の種類 **`mesh-gen`**、`runtime` なし。行の URL は `http://<機械>:8000`。ライセンスは MIT (調査 §4 (2))。
- **ジョブ `kind: "mesh"`**: `input.file_id` = 画像 (必須)、`params` = `format` (`glb`・`obj`、既定 `glb`)・`mc_resolution` (32〜320、既定 256)・`remove_background` (既定 真)・`foreground_ratio` (0.5〜1.0、既定 0.85)。出力は 1 つ: `mesh.glb` (`model/gltf-binary`) か `mesh.obj` (`model/obj`。TripoSR の言う `text/plain` ではなく AI-Router が決める)。エンジンが取れない値は**頼むときに** `400` (`invalid_params`)。
- **同期のエンジンをジョブで包む**: ジョブの実行が `POST /generate` を **1 本の接続で待つ** (時間切れ 330 秒)。進み具合は `null` で、`stage` は `uploading`→`generating`→`receiving`。
- **入力の画像は AI-Router が読まず**、`ai_router_image` の子が 8 ビット RGB の PNG に直し、長辺を 2,048 に収めて送る (`Upscaler::copy` の流用か、同じ子を呼ぶ小さな関数。段 M1 の最初に、`[upscale]` が無い機械でも使えるか読む)。エンジン側の PIL・rembg に、他人の画像の形をそのまま渡さないため。
- **取り消し**: 接続を切っても TripoSR の推論は止まらず (取り消しの道が無い)、ロックを持ち続ける。そこで**取り消されたジョブでも、エンジンの要求が返るまで行の枠とモデルの使用 (`Engaged`) を手放さない**: 要求を別のタスクに移し、そのタスクが `Engaged` を持ったまま終わる。ジョブの記録と出力は即座に消す。これで、取り消した直後に別のモデルが同じ GPU に載って OOM になることを避ける。
- **507 (CUDA メモリ不足)**: ジョブは `failed`、`error.code` = `out_of_memory` (新しいコード)。**自動で `mc_resolution` を下げて再試行しない** (出来上がりが変わるため。呼び手が下げて頼み直す)。
- **GPU**: `GET /status` を死活 (`model_on_gpu` を `loaded` に)。大きさは `vram_reserved_mb` × 1 MiB を `model_on_gpu` のときだけ `vram_bytes` として arbiter に渡す (名前からの推測。**実機で確かめる**。違えば 1 つずつ載せる)。下ろす = `POST /unload` (`full` なし = RAM へ退避。再ロードが速い)。応答は推論の完了後で、時間切れは 120 秒 (捨てる)。`--idle-timeout` は運用者の自由 (エンジンが勝手に下ろしても arbiter は困らない: 次の `/generate` が自動で載せる)。
- **3D のファイルの種類**: `sniff::Kind` に **`Model`** を足す (ジョブの出力だけ。`Text` と同じで、アップロードの先頭のバイトからは決めない)。出力は、受け取るとき**形を検める**: glb は先頭が `glTF`・版 2・ヘッダの全長 = 受け取った大きさ。obj は NUL なし・UTF-8・行の数の上限。大きさの上限は 256 MiB (定数。`[files] max_file_mb` も効く)。
- **能力**: `/v1/engines` の `mesh-gen` = `{formats: ["glb","obj"], max_mc_resolution: 320}` (定数。エンジンが答える道が無いので文書の値)。

### (d) 動画 (HyperFlow H3 Flash)

- **系統 `hyperflow`**、サービス `hyperflow`、仕事の種類 **`video-gen`**、`runtime` なし。行の URL は `http://<機械>:7861`。
- **ジョブ `kind: "video"`**: `input.file_id` = 画像 (任意。あれば `i2v`、なければ `t2v`)。`params` = `prompt` (必須・2,000 字まで)・`steps` (4|6、既定 4)・`frames` (56・73・90・107・124、既定 56)・`res` (`640x352`・`704x384`・`864x480`・`1056x576`・`1344x768`、既定 `864x480`)・`seed`。出力は 1 つ: `video.webm` (`video/webm`、`Kind::Video`、映像と音声)。
  - **この計画に入れないもの**: `flf2v` (画像 2 枚)・`ref` (参照動画)。ジョブの `input` が 1 つのファイルの形で、2 つ目の画像・動画の base64 (大きい) を運ぶには**ジョブの契約を 1 度だけ広げる**必要があり、利用者が要るときに別の段で行う (§5 の「後の段」)。
  - 値の一覧は**文書の値を定数**にして、頼むときに検査する (エンジンが答える道が無いため)。上限の長さは**既存の行の欄 `max_duration`** (秒。`frames` ÷ 24 を超える値を断る) で管理者が絞れる (欄の説明を音楽と動画の両方に広げる)。
- **話し方**: `POST /api/jobs` (JSON。画像は AI-Router が仮置きから読み、base64 にして渡す。上限は画像 1 枚の既定の大きさ) → `GET /api/jobs/<id>` を 1 秒ごと (進捗は返った値) → `done` で `url` → 取り消しは `POST /api/jobs/<id>/cancel`。死活 = `GET /api/status`。
- **出力 URL**: エンジンが返す `url` は**道の形を検める**: `/out/<英数・`-`・`_` の 1〜64 字>.webm` だけを受け、**行の URL と結んで取る** (絶対 URL・`..`・別のホストは `engine_failed`)。クライアントは元からリダイレクトを辿らない。取りに行くのは大きさの上限 (512 MiB) まで。**受け取った中身は先頭が EBML (`1A 45 DF A3`) で、ffmpeg が読めること**を確かめてから仮置きに入れる (音声の出力と同じ作法)。
- **冪等のキーが無い**: 開始の答えが失われたジョブは、向こうに残って 10 分動く (誰も追えない)。対処は、開始が失敗したら `GET /api/jobs` (直近 20 件) を見て、**開始の前には無く後に増えた `queued`/`running` のジョブが 1 つだけ**ならそれを取り消す。確かでないときは取り消さず、`warnings` に残す。完全には防げない (文書に書く)。
- **向こうに残る出力**: HyperFlow に消す道が無く、`out/<id>.webm` が増える。AI-Router は何もできない。運用者の仕事として文書に書く。
- **キュー**: 向こうのキューは最大 8。AI-Router の行の枠 (`max_parallel` = 1) が自分の分を 1 つにするので、満杯になるのは他の呼び手が使っているときだけ。`429`/`503` は `Retry-After` か 10 秒で、ジョブの待ちの範囲 (最長 30 分) まで開始をやり直す。**満杯のときの状態コードは未確認**で、4xx/5xx 全部を「満杯らしい」として同じにやり直さず、`429`・`503` だけをやり直し、ほかの 5xx は `engine_failed`。
- **GPU**: モデルは常駐しない (調査 §4 (1))。arbiter には、**ジョブの間だけ使用が取られる 1 つのモデル**として現れる (大きさは分からず、1 つずつ)。下ろす = `POST /api/offload {"target": "gpu", "force": false}` (動いていれば 409、動いていなければ何も起きない。arbiter は使用中を下ろさないので実際にはほぼ空振り)。**RAM のページキャッシュを捨てる `target: ram` は使わない**。VRAM 約 16 GB・RAM 約 35 GB を使い切るので、その機械は**グループ 1 つを HyperFlow だけに**するのを勧める (強制はしない)。
- **ライセンス** (調査 §4 (1)): MiniMax H3 Community License。AI-Router は判断しない。`license_note` に管理者が書く欄を使い、README・`ai-service-protocols.md` に「地域の制限・AI 生成の明示・年商の閾値・**この重みで作った製品は UI に "MiniMax H3" を表示する**・ホストする場合の条件は、運用者と呼び手の責任」と書く。

### 共通: 3 つのエンジンの鍵と置き場所

3 つのエンジンは**どれも APIキー認証を持つ** (調査 §4。11-15 に利用者が文書を更新)。鍵は運用者が決め、**未設定なら認証なし**にもできる (TripoSR `--no-auth`・HyperFlow `H3UI_NO_AUTH=1`・ラッパー `TTS_API_KEY` 空)。**3 つとも `X-API-Key` を受ける**ので、AI-Router の 3 系統の行は、行の `api_key` があれば**`X-API-Key` で、その行の URL にだけ**送る (`RowServer::x_api_key`。系統ごとの分岐は作らない。既存の系統の Bearer は変えない)。`api_key` の秘密の扱い (`redacted`・ログに出さない・管理画面の編集) は既存の行の鍵と同じ。

- **AI-Router の側で断る** (段 P0a): 3 系統の行の URL が `HostedApi` (公開アドレス) なら、**鍵の有無にかかわらず**`check_ai_endpoints` が断る (`Invalid::NeedsPrivateAddress`)。「鍵が無い行だけ断る」案は取らなかった: ① 公開アドレスの URL は arbiter を通らず (`takes_gpu` が偽)、`external_providers` のあるトークンにしか見えない。② 鍵が `http://` で公開のホストへ平文で出る。③ エンジンの鍵は 1 つで、信頼できるネットワーク向け (文書の注意)。④ 管理画面の保存は、空の鍵を既存の鍵に戻す前に行を検査するので、鍵を条件にすると鍵のある行の保存が毎回断られる。TLS を終端するプロキシの後ろに置くなら、プロキシの私的な名前を行の URL にする。ループバックと私的アドレスだけを受ける。
- **この機械では動かさない**: 3 つは他の機械で動く。AI-Router は**インストールも起動もしない**: `deploy/ai-services.json` の 3 サービスに `runtime`・`unit`・`install`・`port` を付けず、`setup/` に何も足さず、既定の行の表にも載せない (利用者が管理画面か設定で行を足す)。
- **向こうの機械の仕事** (文書に書く。AI-Router は何も入れない): エンジンを AI-Router の機械から届く LAN のアドレスで待たせ (TripoSR は既定が `127.0.0.1` なので `--host` を変える)、**鍵を設定し** (認証なしにしない)、向こうのファイアウォールで AI-Router の機械のアドレスからの接続だけを通す。
- **エンジンの言葉を信じない** (既存の作法): 応答の本文は上限まで読み、形を検める。JSON は 1 MiB、読み上げの WAV は 32 MiB、メッシュは 256 MiB、動画は 512 MiB。声の一覧は 512 件まで。エンジンの言葉は答えに出さずログに行の id だけ。

## 2. 契約の表 (段 P0a が書く。**ほかの段はこれを変えない**)

`contract/`・`router/client/` の公開面は、P0a で全部決める。ai-chat は AI-Router の Release のこの 2 つの crate を読むので、あとの段が公開面を変えると、Release と ai-chat の取り込みをやり直すことになる。**P0a の外で公開面を変えたくなった段は、止まって親に言う。**

| 所 | 足すもの |
| --- | --- |
| `contract/ai_services.rs` | `Family::{TtsWrapper, Triposr, Hyperflow}`・`ServiceKind::{VideoGen, MeshGen}` (`ALL` は 14、`as_str` は `video-gen`・`mesh-gen`、`of_service` の写し: `TtsWrapper`→`Tts`・`Triposr`→`MeshGen`・`Hyperflow`→`VideoGen`) |
| `deploy/ai-services.json` | `{name: "tts-wrapper", family: "tts-wrapper"}`・`{name: "triposr", family: "triposr"}`・`{name: "hyperflow", family: "hyperflow"}` (`runtime` なし) |
| `core/ai_backends.rs` | 3 系統の `traits` (`fields`: `tts-wrapper` = `Benchmark` 偽の既定・`LicenseNote`、`triposr` = `LicenseNote`・`MaxParallel` なし、`hyperflow` = `LicenseNote`・`MaxDuration`。`can_unload` 真、`benchmark_by_default` 偽)。`needs_group_alone` を**行ごと**に (段 L1 が `router_mode` で使う口を先に作る) |
| `core/config.rs` | `check_ai_endpoints` に `Invalid::NeedsPrivateAddress` (3 系統の行が `HostedApi`)。`AiEndpoint::router_mode: Option<bool>` と `RowField::RouterMode` (`openai` の行だけ) |
| `router/jobs.rs`・`client/jobs.rs` | `Kind`/`JobKind` に `Video`・`Mesh` (`"video"`・`"mesh"`)。`job_api.rs` の検査の枝と `job_runner::Work::{Video, Mesh}` は**空の骨** (`Failure::Code("engine_failed")` を返す。本体は M1・V1) |
| `sniff.rs` | `Kind::Model` (`"model"`) |
| `client/engines.rs`・`router/engine_info.rs` | `Engines { video_gen: Option<VideoEngines>, mesh_gen: Option<MeshEngines> }` (`"video-gen"`・`"mesh-gen"`)。`VideoEngines {modes: ["t2v","i2v"], steps: [4,6], frames, resolutions, max_seconds}`・`MeshEngines {formats, max_mc_resolution}` は**定数から作る** (本体は P0a。エンジンへ尋ねない) |
| `core/ai_service_client/` | 空の骨の 3 つ (`tts_wrapper.rs`・`triposr.rs`・`hyperflow.rs`。型と関数の名前と `todo` でなく**「まだ使えない」を返す**本体、試験用の模擬の骨 `mock_*.rs`) |
| 分岐の骨 | `liveness.rs::probe`・`vram.rs::measure`・`engine_info.rs::ask`・`gpu_group.rs::unload_service`・`audio_api.rs::speech` の**系統ごとの分岐**を、P0a が 1 回で置き、各段は自分の `ai_service_client/` の 1 ファイルと自分のジョブの関数だけを埋める |
| 文書の骨 | `docs/ai-service-protocols.md` に、系統ごとの節の見出し (`tts-wrapper`・`triposr`・`hyperflow`) と空の見出し。`docs/ai-router.md` は P0a では触らない (D が書く) |
| 試験 | 既存の「全部のサービスが種類を持つ」類 (`ai_services` の試験)・`ServiceKind::ALL` の件数・`traits` が全サービスにある試験を通す |

**エンジンの名前を見ない原則**は守る: 上の分岐は系統で分ける (`family_of`)。

## 3. ai-chat の道具

読んだ場所は調査 §5。道具を足す所は `server/src/turns/media.rs` の `table()`。

| 道具 | 呼ぶもの | 出す条件 (`Switch` + `Needs::Router`) | 確認 | 出力 |
| --- | --- | --- | --- | --- |
| `generate_3d` (`target` = `chat:<id>` の画像・`format`・`mc_resolution`・`remove_background`) | `JobKind::Mesh` | `ServiceKind::MeshGen` (AI-Router が使えて `up`) + 仮置きの場所 | なし | 会話のファイル 1 つ (`model/gltf-binary` か `model/obj`) |
| `generate_video` (`prompt`・任意で `target` = 画像・`steps`・`frames`・`res`・`seed`) | `JobKind::Video` | `ServiceKind::VideoGen` + 仮置きの場所 | **あり** (`HostApproval::Always`。GPU を数分〜10 分以上占有する) | 会話のファイル 1 つ (`video/webm`) |
| `speak` (`text`・`voice`・`speed`) | `RouterClient::speech` (`POST /v1/audio/speech`) | `ServiceKind::Tts` | なし | 会話のファイル 1 つ (`audio/wav`) |

- **`unload_model` の道具は作らない**: モデルが GPU のモデルを下ろす力を持つと、arbiter の公平を迂回する。下ろしは arbiter の仕事 (§1 (a))。
- **出し分け**: 道具が出るのは、AI-Router の `/v1/capabilities` が「そのトークンがその種類を使え、行が `up`」と答えたとき (`router_offers`。`unknown` は出さない)。行が無い・落ちているときは出さず、**呼ぶときにもう一度同じ検査**をする (今の仕組みのとおり)。`capabilities` の道具の名前の一覧は `offered_tools` から自動で作られる。
- **長いジョブ (動画)**: **ターンが待つ**。`generate_music` と同じ流れ (`JOB_POLL` 700 ms・`JOB_TIMEOUT` 1 時間、止めたターンはジョブを消す)。動画は最長 12 分ほどで 1 時間に収まる。ジョブ ID を返して後で取る別の道具は**作らない** (会話の中で結果が要るため)。ターン全体の長さの上限は**未確認** (段 C3 で読み、動画の 12 分が収まらなければ止まって親に言う)。
- **確認のカード** (動画): `ytdlp::card` は yt-dlp 専用の作り。**カードの本体を道具ごとの 1 つの関数に一般化**し (段 C1)、動画のカードは「この動画を作ります (長さ・大きさ・手順の数。GPU を使う)」を出す。承認の方針 (「常に許可」など) は既存のものに乗る。
- **会話のファイル**: `kind_of(mime)` は `model/*` を `Document` にする (調査 §5)。**直さない**: 3D は `Document` + `mime` で出す。`MessageAttachments` の既存のファイルのカード (名前・種類・大きさ・保存のボタン) で足りる (最小の UI)。音声 (`speak`) は `<audio>`、動画は `<video controls>` が既にある。
- **3D のビューア**は**この計画に入れない** (§5 の「後の段」)。利用者が細かい UI を指示するとき、`<model-viewer>` などの部品か別の方法かを決める。
- **読み上げ (UI)** は何も変えない。声の選択肢 (`Voice` の一覧) が 100 を超える (VOICEVOX と COEIROINK の全スタイル) と、画面の選択がたいへんになるが、**直すのは後** (細かい UI)。
- **`capabilities.tools`・RAG-System**: RAG-System は触らない。

## 4. 段

1 つの段は、1 つの子が 1〜2 時間で終えられる大きさ。★ = レビュー役を付ける。ライセンス・注意の文書は各段が自分の節に書き、D が束ねる。検証は軽く (変異試験は★の段の安全に関わる検査だけ。[CLAUDE.md](../../../../CLAUDE.md) の `cargo test --workspace`・clippy・`pnpm … typecheck/test`)。重いコマンドは `flock` と `systemd-run --user --scope -p MemoryMax=9G` の既存の作法で、**ビルドは直列**にする。

### AI-Router

| 段 | 内容 | 触るファイルの見込み | 依存 | ★ | 文書・注意 |
| --- | --- | --- | --- | --- | --- |
| **P0a** | **契約と骨** (§2 の表): 系統 3・種類 2・`Kind::Model`・ジョブの種類 2・`router_mode` の欄・`NeedsPrivateAddress`・`Engines` の項目・分岐の骨・模擬の骨・文書の見出し | `contract/src/ai_services.rs`・`deploy/ai-services.json`・`core/src/{ai_backends,config}.rs`・`core/src/ai_service_client/{mod,tts_wrapper,triposr,hyperflow,mock_*}.rs`・`router/src/{jobs,job_api,job_runner,sniff,engine_info,liveness,vram,audio_api}.rs`・`router/client/src/{jobs,engines}.rs`・`core/src/gpu_group.rs` | なし | ★ (未認証のエンジンの URL の検査) | 見出しだけ |
| **P0b** | **管理画面・型・セットアップ** (最小): `ai-types` の再生成 (`AI_SERVICE_TRAITS`・`Family`・`AI_ENDPOINT_SERVICES`)・管理画面の `SERVICE_KINDS`・アイコン・訳 (ja/en) の 2 つの種類と 3 つのサービス・行の編集に `router_mode` と `license_note` の欄・セットアップの方針の一覧 (`setup/lib/ai-services.sh` の `ai_router_app_policy`・`router/src/setup_files.rs`・`testing.rs`) | `apps/ai-types/`・`apps/ai-router-admin/src/{api/types.ts,screens/endpoints/editor/,locales/}`・`setup/lib/ai-services.sh`・`router/src/{setup_files,testing}.rs` | P0a | — | — |
| **R1** | **Release v0.5.0** (P0a・P0b だけの版): `scripts/pack-packages.sh`・タグ・`gh release create`。**利用者の許可が要る** (§6 の質問 6)。ai-chat の C1 はこれを待つ | `package.json` の版・README の「v0.5.0 の変更」 | P0a・P0b | — | README に破壊的変更の注意 (`ServiceKind`・`Family` が増え、古い `ai-router-client` は新しい `capabilities` を読めない: 取り込む側を先に替える) |
| **L1** | **llama.cpp のアンロード** (§1 (a)): `release_model` の `router_mode` の枝・`/models` の確認・`unloads()`/`can_unload`/`needs_group_alone` を行ごとに・模擬のサーバーの試験・b10087 の `--help` の確認 | `llm-wire/src/{llm,openai_compat}.rs`・`core/src/{ai_backends,config,gpu_group}.rs`・`docs/ai-features.md` の 110〜112 行 | P0a | — (送り先は行の URL だけ。鍵は同じ行のもの) | 文書の「下ろす」の節に `router_mode` |
| **T1** | **tts-wrapper** (§1 (b)): `ai_service_client/tts_wrapper.rs` (声・読み上げ・状態・下ろす・`about`)・声の写しと形の検査・`liveness`/`engine_info`/`audio_api`/`gpu_group` の分岐の中身・模擬のラッパー (VOICEVOX の起動を数える)・規約の注意 | `core/src/ai_service_client/{tts_wrapper,mock_tts_wrapper}.rs`・`router/src/{liveness,engine_info,audio_api,vram}.rs` の自分の枝・`docs/ai-service-protocols.md` の節 | P0a | ★ (エンジンの JSON・WAV を信じない、未認証、声の写し、`/speakers` が VOICEVOX を起動しない) | `ai-service-protocols.md` の節・規約の注意 |
| **M1** | **mesh (TripoSR)** (§1 (c)): `triposr.rs`・ジョブ `mesh` の本体 (入力の画像を子で整える・同期の要求を包む・取り消しても `Engaged` を手放さない・507 → `out_of_memory`)・glb/obj の形の検査・`Kind::Model` の出力の取り込み・模擬のエンジン (遅い推論・切断・507) | `core/src/ai_service_client/{triposr,mock_triposr}.rs`・`router/src/{mesh_job.rs,job_api,job_runner}.rs` の自分の枝・`router/src/engine_info.rs` の自分の枝 | P0a | ★ (他人の画像を子で読む・出力の形・取り消し後も GPU を手放さない・未認証) | `ai-service-protocols.md` の節 |
| **V1** | **video (HyperFlow)** (§1 (d)): `hyperflow.rs`・ジョブ `video` の本体 (開始・追跡・取り消し・出力の道の検査と取得・開始の答えが失われたときの回収・`429`/`503` のやり直し)・webm の形の検査・模擬のエンジン | `core/src/ai_service_client/{hyperflow,mock_hyperflow}.rs`・`router/src/{video_job.rs,job_api,job_runner}.rs` の自分の枝 | P0a | ★ (出力の相対 URL の検査 = SSRF・巨大・不正な本体・開始の答えが失われる) | `ai-service-protocols.md` の節・ライセンスの注意 |
| **D** | **文書の束ね**: `docs/ai-router.md` (API の表・ジョブの表・`/v1/engines`・死活・下ろす・エラーの表: `out_of_memory` ほか)・`docs/ai-features.md` の 112 行・README (3 つのバックエンドの注意: ライセンス・規約・露出・出力が向こうに残る)・`docs/connect-apps.md` の `app` の方針・`ai-services.json` の `$comment` | `docs/*.md`・`README.md`・`deploy/ai-services.json` の `$comment` | L1・T1・M1・V1 | — | 規約・ライセンスの注意の本体 |

### ai-chat (`~/Desktop/ai-chat`。AI-Router の R1 の後)

| 段 | 内容 | 触るファイルの見込み | 依存 | ★ | 注意 |
| --- | --- | --- | --- | --- | --- |
| **C1** | **取り込みと骨**: `ai-router-assets.manifest.json` を v0.5.0 に・`vendor/` の取り直し・`chat-types` の生成・道具 3 つの `table()` の行・定数・`Switch`・`Needs`・`def_*` の定義・`run()` の枝 (本体は空の骨: 「まだ使えない」を返す)・**確認のカードを道具ごとの関数に一般化**・試験の期待値 (道具の一覧) | `ai-router-assets.manifest.json`・`vendor/`・`apps/chat-types/`・`apps/backend-rs/server/src/turns/{media,ytdlp}.rs`・新しい `turns/{make3d,video,speak}.rs` の骨 | R1 | — | `chat-ui-standalone-2026-11-14.md` の子が chat-ui を触っている (C2 の chat-ui の変更と衝突しうる。読んでから) |
| **C2** | **`generate_3d`** の本体 (画像を貸す・ジョブ・出力を会話のファイルに) + 試験 (AI-Router の模擬) | `server/src/turns/make3d.rs`・`turns/tests/media.rs` | C1 | — | `Document` + `mime` のまま (UI は既存のカード) |
| **C3** | **`generate_video`** の本体 + 確認のカード (一般化したものに乗る)・ターン全体の長さの上限を読む | `server/src/turns/video.rs`・カード・試験 | C1 | ★ (承認なしに GPU を動かせない・カードの記録) | 動画が 12 分でも収まるか |
| **C4** | **`speak`** の本体 (`RouterClient::speech`) + 試験。声が多いときの `Voice` の既定の選び方は**触らない** | `server/src/turns/speak.rs` | C1 | — | 読み上げの UI は変えない |

## 5. 依存と並列

```
P0a ──┬── P0b ──┬── R1 ──── C1 ──┬── C2
      │         │               ├── C3
      │         │               └── C4
      ├── L1 ───┤
      ├── T1 ───┼── D
      ├── M1 ───┤
      └── V1 ───┘
```

- **P0a が先。ほかのものは全部、P0a のあと。** P0a がなければ、4 つが `ai_services.rs`・`ai_backends.rs`・`job_api.rs`・`liveness.rs` を同時に書き換え、同じ場所で衝突する。
- **並列にできる列** (P0a のあと): **{P0b → R1 → C1 → (C2・C3・C4)}**・**{L1}**・**{T1}**・**{M1}**・**{V1}** は互いに独立。T1・M1・V1・L1 は、P0a が分岐の骨を置いてあるので、**自分のファイルと自分の分岐の中身**だけを書く。
  - ただし**作業ツリーは 1 つ** (別の子の未コミットの変更が同じツリーにある)。同じツリーで並列に走らせると、一方のビルドが他方の書きかけで壊れる。**並列にするなら、段ごとに git の worktree (`isolation: worktree`。target は 7〜13 GB。`CARGO_TARGET_DIR` は共有しない) か、ビルドを `flock` で直列にして編集の区間を分ける**。推奨は、AI-Router 側の T1・M1・V1・L1 を worktree で並列、ai-chat 側 (C2〜C4) も worktree、`D` と R1 だけ直列。
- **ai-chat は AI-Router の R1 の後**。ただし、T1・M1・V1・L1 を待たない: ai-chat が読むのは `contract`・`router/client` の公開面だけで、それは P0a・P0b で決まる (§2)。C2〜C4 の試験は AI-Router の模擬で足りる。**実際のエンジンとのつなぎ (ai-chat → AI-Router → 本物のエンジン) の確認は、T1・M1・V1 のあと**に 1 回 (段として立てない。利用者のエンジンの機械が要る)。
- **後の段** (利用者が細かい UI を指示するとき、またはエンジンが要るとき。この計画には入れない): Z1 3D のビューア (chat-ui・RAG-System)・Z2 動画の `flf2v`/`ref` (ジョブの `input` を広げる)・Z3 ラッパーの独自の欄 (`pitch`・`intonation`・`kana`) と `stream_format`・Z4 管理トークンだけの「モデルを下ろす」口 (質問 1 (ii))・Z5 声の選択の UI (100 件超)。

## 6. 利用者に聞くこと

**推奨で進める**。答えがなければ、推奨のとおりにする。

| # | 聞くこと | 推奨 | 別の案 |
| --- | --- | --- | --- |
| 1 | `other.md` の意味: (i) AI-Router が llama-server (ルーターモード) へ下ろす命令を送る / (ii) AI-Router の互換 API に呼び手が使う「下ろす」口を足す | **(i) だけ** (§1 (a))。(ii) は arbiter の公平を迂回するので足さない | (ii) が要るなら管理トークンだけの `POST /admin/models/unload` (Z4)。単体の llama-server の下ろし方は API が無いので扱わない |
| 2 | 動画の長いジョブをチャットのターンでどうするか | **ターンが待つ** (`generate_music` と同じ。確認のカード付き) | ジョブ ID を返して後で結果を取る道具を足す |
| 3 | 3D のビューア | **この計画では、ファイルのカードとダウンロードだけ**。ビューアは後の段 (Z1) | `<model-viewer>` を chat-ui に入れる |
| 4 | TTS を OpenAI 互換の `/v1/audio/speech` に寄せるか、独自の口か | **既存の `/v1/audio/speech` に寄せる** (新しい口は作らない。声の `id` は `voicevox.3` の形) | 独自の `/v1/tts` (`kana`・`pitch` などを出す)。要るなら Z3 |
| 5 | 3 つのエンジンを動かす機械と、そこから AI-Router への届き方 | **LAN の私的アドレスで待たせ、向こうのファイアウォールで AI-Router の機械だけを通す**。AI-Router は公開アドレスの URL を行に書けないようにする (§1 共通)。TripoSR は `--host` を変える | 前に鍵を確かめるプロキシを置き、行の `api_key` に書く |
| 6 | Release `v0.5.0` を切ってよいか (P0a・P0b のあと。ai-chat の C1 が待つ) | **切ってよい** (タグと Release は通常の作業のあと。秘密・課金には触れない) | 切らず、ai-chat は AI-Router の作業ツリーを path で読む (検証用。Release の作法に合わない) |

聞かずに決めたこと: 規約は判断しない (README に注意)・`unload_model` の道具は作らない・`flf2v`/`ref` は入れない・VOICEVOX 側の声は「動いているときに聞いて覚える」(ラッパーを直してもらうことは頼まない)・取り消しても GPU を手放さない (TripoSR)・`mc_resolution` を自動で下げない。

## 7. 範囲 (最小の UI)

- **管理画面**: 種類 2 つと系統 3 つの名前・アイコン・訳、行の編集に `router_mode`・`license_note`・既存の欄だけ。画面を作り直さない。順番待ちの画面は何も足さない。
- **chat-ui**: 何も足さない (3D は `Document` のカード、動画は `<video>`、音声は `<audio>`。確認のカードは既存のカードの枠)。
- 検証は軽く: Rust の試験 (模擬のエンジン 3 つ・模擬の llama-server)・型・lint。変異試験は★の段の、**出力の形の検査・出力の道の検査・取り消しの後の GPU の手放し・公開アドレスの断り**だけ。本物のエンジンとの確認は、利用者の機械が要るので、prs の「未確認」に残す。

## 8. 進捗表

先書きしない。1 段が済み検証が通るごとに ✅ を付ける。

| 段 | 内容 | 依存 | ★ | 状態 |
| --- | --- | --- | --- | --- |
| P0a | 契約と骨 | — | ★ | ✅ 2026-11-15 (`50120cc`) |
| P0b | 管理画面・型・セットアップ (最小) | P0a | — | ✅ 2026-11-15 (`3f3c6d6`) |
| R1 | Release v0.5.0 (利用者の許可) | P0a・P0b | — | ✅ 2026-11-15 (`213ee11`・タグ `v0.5.0`・資産 3 つ・再ダウンロードで同じバイト。取る側: ai-chat は壊れる呼び出し 0・RAG-System は `test_engines()` の 1 件。記録 `new-backends-release-v0-5-0-2026-11-15.md`) |
| L1 | llama.cpp のアンロード (`router_mode`) | P0a | — | ✅ 2026-11-15 (`8451a77`。llama.cpp 実機の `--help` は見ていない) |
| T1 | tts-wrapper | P0a | ★ | ✅ 2026-11-15 (`957ca32`・`1e1064a`。レビュー済み。本物のラッパーは未確認) |
| M1 | mesh (TripoSR) | P0a | ★ | ✅ 2026-11-15 (`532a743`・`8592952`・`e8a73d7`。レビュー 2 回。本物の TripoSR は未確認: alpha の読み・`/status` が推論中に答えるか) |
| V1 | video (HyperFlow) | P0a | ★ | ✅ 2026-11-15 (`d0d55d3`・`9728982`。レビュー済み。本物の HyperFlow は未確認) |
| D | 文書の束ね (README・規約・ライセンスの注意) | L1・T1・M1・V1 | — | ✅ 2026-11-15 (`8ebbde1`) |
| C1 | ai-chat: 取り込みと骨・確認のカードの一般化 | R1 | — |  ✅ 2026-11-15 (ai-chat `bd4a47c`) |
| C2 | ai-chat: `generate_3d` | C1 | — |  ✅ 2026-11-15 (ai-chat `b2eba5b`) |
| C3 | ai-chat: `generate_video` + 確認のカード | C1 | ★ |  ✅ 2026-11-15 (ai-chat `ca8d50a`・レビューでの直し `33bc56d`。承認の前に AI-Router に何も頼まない・変異 4 件落ちる。既知の制約: 動画の待ちの間、同じトークンの他の会話も待たされる) |
| C4 | ai-chat: `speak` | C1 | — |  ✅ 2026-11-15 (ai-chat `7a7ce9a`) |

## 9. 読んでいないところ

調査の「6. 読んでいないこと」のとおり。特に、この方針の次の判断は**未確認の前提**の上にある。

- §1 (a): b10087 にルーターモードがあるか・`/models/unload` の守られ方・単体のサーバーの状態コード → L1 の最初に確かめる。
- §1 (c): `vram_reserved_mb` の意味・切断後の推論・`Upscaler::copy` の流用 → M1 の最初に確かめる。
- §1 (d): キュー満杯の状態コード・`/api/status` の形・`/out` のコーデック → V1 は文書の値で作り、模擬で確かめ、本物は「未確認」。
- §3: ai-chat のターン全体の長さの上限 → C3 で読む。
- VOICEVOX・COEIROINK のキャラクターの規約・MiniMax H3 の全文 (AI-Router は判断しないので、読む必要は文書の注意の言い回しだけ)。

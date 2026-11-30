# tts-wrapper: VOICEVOX・COEIROINK のラッパー (文から音声)

- 種類 (kind): `tts` (読み上げ)。分類: 音。**独自 API** (VOICEVOX と COEIROINK を 1 つの HTTP API で扱うラッパーの API。AI-Router の `/api/ai/*` の共通の約束は使わない)。
- サービス名・系統 (family): `tts-wrapper`。行の URL の例: `http://<機械>:50031`。GPU: ラッパーは VRAM を言わない (GPU 版は GPU のグループ、CPU 版は専用のグループに入れる)。
- 動かす場所: **AI-Router とは別の機械**。このリポジトリは入れも起こしもしない。行の URL はループバックか私的アドレスだけ。

共通のつなぎ方・認証・タイムアウトは [README.md](README.md) にあります。この文書は、この種類に固有の部分と、ラッパーを自作・改造する人のための仕様です。

## 実装依頼のプロンプト

次の文面を、そのまま AI エージェントに渡せます。この文面だけで実装を始められます。

```text
あなたは、AI-Router (GPU とモデルの基盤になるゲートウェイ) の背後に置く「読み上げのラッパー」を実装する。
VOICEVOX Engine と COEIROINK を 1 つの HTTP API で包み、AI-Router がそれを呼んで文から WAV を作る。
言語・フレームワークは自由 (FastAPI 推奨)。AI-Router が呼ぶのは次の API だけで、これ以外 (/engines/{name}/load など) は呼ばない。POST /tts/stream は、呼び手が AI-Router の POST /v1/audio/speech に stream:true を付けたときだけ呼ぶ (実装は任意。無いと、その要求だけが 502 になる。/tts には切り替えない)。
アクセントの編集と話者の画像のための POST /kana と /raw/* の 7 つの道 (下の「アクセントと話者の画像」) も任意。無いと、それを使う要求だけが 502 になる。

## 認証
- 環境変数 TTS_API_KEY に鍵を設定できる。設定したときは、GET /health 以外の全ての道で、リクエストヘッダ X-API-Key: <鍵> を定数時間で比較する。無い・違うは 401。
- 鍵が未設定なら認証なし。AI-Router は鍵があるときだけ X-API-Key を付ける。Authorization: Bearer は送ってこない (受けても害はない)。
- AI-Router はリダイレクト (3xx) を辿らない。道を別の URL へ飛ばさない。

## 道
GET  /health                    認証不要。エンジンを起動しない。200 {"ok": true}。AI-Router が 15 秒ごとに 2 秒の待ちで呼ぶ。
GET  /engines                   200。どのエンジンが動いているか。AI-Router が 15 秒ごとに呼ぶ。形:
    {"voicevox": {"running": true, "inflight": 0, "memory_mb": 244.2}, "coeiroink": {"running": false, "inflight": 0, "memory_mb": 0}}
    - running は、そのエンジンが「要求に答えられる」ときだけ true (プロセスを作っただけ・起動の待ち中は false)。
    - starting (任意の真偽値): 起動の待ち中は true。AI-Router は、どちらかが true なら「仕事中で、まだ載っていない」(busy=true, loaded=false) と見る。起動の待ち中も inflight には数える。
    - inflight は処理中の要求の数 (整数)。AI-Router は voicevox と coeiroink の合計が 1 以上なら「仕事中」と見る。
    - AI-Router が読む欄は voicevox.running, coeiroink.running, voicevox.starting, coeiroink.starting, voicevox.inflight, coeiroink.inflight だけ。無い欄は false / 0 と読む。
    - エンジンを起動してはいけない。
GET  /speakers?engine=coeiroink 200 話者の配列。COEIROINK の話者はディスクの metas から読み、何も起動しない。
GET  /speakers?engine=voicevox  200 話者の配列。VOICEVOX を起動してよい (AI-Router は /engines が voicevox.running=true のときだけ呼ぶ)。
    話者の形 (どちらも同じ):
    [{"engine": "voicevox", "name": "ずんだもん", "speaker_uuid": "388f246b-...",
      "styles": [{"name": "ノーマル", "id": 3, "type": "streaming_talk"}]}]
    - AI-Router が読むのは name (文字列), speaker_uuid (英数字と - の 64 字まで。画像と規約を聞くのに使う), styles[].id (0 以上 4294967295 以下の JSON の整数), styles[].name, styles[].type だけ。
    - VOICEVOX の style の type は、エンジンの言うまま返す。AI-Router は "talk" と "streaming_talk" (VOICEVOX 0.25 以降の読み上げのスタイルはどれもこれ) だけを読み上げに使い、ほか (sing・singing_teacher・frame_decode・まだ無い種類) は読み上げに出さない。type が無ければ読み上げ可。COEIROINK は type を付けなくてよい。
    - id は同じエンジンの中で一意 (COEIROINK のスタイル番号はキャラの間で一意)。
    - engine= が無い・知らないときは 400 を返す (AI-Router は付けて呼ぶ)。
POST /tts                       読み上げ。リクエストは JSON、成功は 200 で WAV を 1 つ返す。
    {"text": "こんにちは。", "voice": "voicevox:3", "speed": 1.0}
    - AI-Router が送る欄は text, voice, speed と、呼び手が `POST /v1/audio/speech` で頼んだときだけ pitch (−1〜1)・intonation (0〜4)・volume (0〜4)・pre_phoneme_length と post_phoneme_length (0〜5 秒)・kana (true のときだけ)。他の欄 (engine, speaker など) は送ってこない。受けない欄は既定値で動くこと。
    - text は 1〜1000 文字 (Unicode の文字数)。超えたら 413。AI-Router は長い文を文の終わりで 1000 字以内に切って 1 片ずつ送り、返ってきた WAV を自分で 1 つに繋ぐ。
    - speed は 0.5〜2.0。範囲外は 422。
    - kana: true の文が AquesTalk 風記法として読めないときは、422 で本体 {"detail": {"problems": [...]}, "error": {"code": "invalid_kana", "message": "..."}} にする。AI-Router はこの 422 を呼び手へ 422 invalid_kana で返し、problems の各要素の position (0 以上の整数)・character (文字列か null)・reason (英数字と _ - の 32 字まで) を error.problems に写す (形の違う要素は捨てる。100 件まで)。
    - voice は次の綴りだけ: "voicevox:<数>", "coeiroink:<数>" (<数> は ASCII の数字だけ、符号なし・先頭の 0 なし・u32 に収まる)。他の綴りは 422。
      (COEIROINK の "coeiroink:<uuid>:<数>" も受けてよいが、AI-Router は送らない。)
    - 無いスタイル (COEIROINK に入れていない番号、VOICEVOX の歌のスタイル) は、HTTP 404 で、本体 {"detail": "style 99 is not installed", "error": {"code": "unknown_voice", "message": "..."}} にする。
      AI-Router は「404 かつ error.code が unknown_voice」のものを「声が無い」と読む。error が無い古いラッパーのために、「404 で detail に style (大文字小文字を問わない) を含む」ものも読む。404 や 422 の他の理由 (エンジン名・道) は、error.code を unknown_voice にせず、detail に style を含めない。
    - 最初の 1 片は、エンジンの起動を待ってから答えてよい (最大 120 秒。AI-Router は最初の 1 片だけ 240 秒、以降は 120 秒待つ)。
    - 応答の Content-Type は audio/wav (audio/x-wav, audio/wave も可)。本体は次を満たす WAV だけ:
      先頭 12 バイトが "RIFF" <長さ> "WAVE"、その直後 (12 バイト目) に "fmt " チャンク、PCM (形式 1)、16 bit、1 か 2 チャンネル、標本化周波数 8000〜192000 Hz、
      RIFF の長さ + 8 が実際の長さ以下 (ストリーム用の 0xFFFFFFFF は不可)、全体で 32 MiB 以下、Content-Length を付ける。
    - 1 つの読み上げの全ての片は、同じ標本化周波数・チャンネル数・ビット数にする (違うと AI-Router が繋げず失敗にする)。
POST /tts/stream                (任意。呼び手が stream:true で頼んだときだけ) /tts と同じリクエスト。成功は 200 で、WAV を作りながら返す。
    - Content-Type は audio/wav。先頭の 44 バイト以上は /tts と同じ形の WAV の頭 (RIFF・WAVE・"fmt " が 12 バイト目、PCM 16 bit、1 か 2 チャンネル) で、RIFF の長さは実際の長さか、長さが決まらないときの 0xFFFFFFFF。続きは PCM をそのまま、作った順に流す (Content-Length は付けなくてよい)。
    - AI-Router は、最初の 44 バイトが揃うまで読んでから頭を返す。つまり最初の音が出るまで呼び手の応答は始まらない。入力が 1000 字を超えるときは、片ごとにこの道を呼び、2 片目からは頭 (44 バイト) を捨てて音だけを繋ぐ。
    - 上限は /tts と同じ全体で 32 MiB。流れの途中で失敗したら接続を切る (AI-Router は呼び手の流れを途中で切る)。
POST /kana                      (任意) 文の既定の読みとアクセント。本体 {"text": "田中太郎", "voice": "voicevox:3"}。答え:
    {"kana": "タナカ'タロー", "accent_phrases": [{"moras": [{"text": "タ", "consonant": "t", "vowel": "a"}, ...], "accent": 3, "pause": false, "is_interrogative": false}], "warnings": []}
    - 読みは声によらず VOICEVOX の音素化で作る (COEIROINK は起動しない)。無い声は /tts と同じ 404 unknown_voice。
    - 読めない文字 (絵文字・記号) があれば kana: ""・accent_phrases: [] と warnings: [{"code": "unreadable_characters", "characters": [...], "positions": [...]}] (positions は 0 始まりの文字の位置)。
    - モーラの text はカタカナ (4 字まで)、consonant・vowel は ASCII の英字 4 字まで (vowel の大文字は無声化)、accent は 1 からモーラの数まで。AI-Router はこの形でないものを断る。
/raw/{engine}/{path}            (任意) エンジンの API をそのまま中継する。エンジンを起動し、処理中の数に数える。応答はエンジンのまま。AI-Router が呼ぶのは次の 7 つだけ:
    POST /raw/voicevox/accent_phrases?text=<kana>&speaker=<n>&is_kana=true   VOICEVOX の声のアクセント句 (高さ・長さつき)
    POST /raw/voicevox/mora_data?speaker=<n>                                 本体のアクセント句に高さ・長さを付ける
    POST /raw/voicevox/synthesis?speaker=<n>                                 本体の AudioQuery から WAV (/tts と同じ WAV の条件)
    GET  /raw/voicevox/speaker_info?speaker_uuid=<uuid>&resource_format=base64  話者の規約・立ち絵・アイコン
    GET  /raw/coeiroink/v1/speakers                                          COEIROINK の全員の立ち絵・アイコン (base64)
    GET  /raw/coeiroink/v1/speaker_policy?speakerUuid=<uuid>                COEIROINK の話者の規約
    - 形は VOICEVOX Engine 0.26.1・COEIROINK v2.13.0 の API のまま。<uuid> は /speakers の speaker_uuid。
POST /unload                    動いているエンジンを止めてメモリを空ける。本体なし。AI-Router は force を付けない。
    - 成功は 200 (本体は何でもよい、例 {"stopped": ["voicevox", "coeiroink"]})。止めたあと、次の /tts か /speakers?engine=voicevox で自動に起動し直す。
    - 他の呼び手が /tts を処理している最中なら 409 (止めない)。確認と停止の間に隙を作らない (処理の全体で inflight を数える)。
      AI-Router は 409 のとき 5 秒おきに最大 3 回やり直し、それでもだめなら諦める。

## エラーの形
- 本体は {"detail": ..., "error": {"code": "...", "message": "..."}} の両方を入れる。detail は FastAPI の形 (文字列、または [{"msg": "..."}] の配列)、error は共通の誤りの形 (「共通」の「誤り」の節)。
  AI-Router は error.message を優先して読み (無ければ detail)、error.code があれば「HTTP <状態> <code>: <message>」の 1 行にする。{"detail": ...} だけの古いラッパーも読める。
- 401 と 403 は「API キーを断られた」として扱われる。
- 400 と 422 で error.code があるもの (invalid_request など) は、呼び手に 422 engine_rejected と理由 (error.detail) で届く (範囲外の text・speed など)。それ以外の 4xx・413・5xx は「ラッパーの失敗」(利用者には 502 upstream_error)。例外は上の「404 の声が無い」だけ。
- 本体にサービスの場所 (URL・ファイルのパス) を入れない。

## 守ること
- AI-Router は応答を信じず、上限まで読んで形を確かめる (JSON は 1 MiB、話者の一覧は 4 MiB、WAV は 32 MiB)。
- 話者は 1000 人、1 人のスタイルは 64 個、声は全部で 2000 個までしか読まない。名前は前後の空白と見えない文字を除いて 64 字に切られ、何も残らない名前の声は出ない。
- 応答をリダイレクトしない。HTTPS でなくてよい (AI-Router は私的なアドレスだけに送る)。信頼できるネットワークの中で動かし、ファイアウォールで AI-Router の機械だけを通す。
- GPU 版のエンジンを使うなら、メモリを使い切らないよう、アイドルの自動停止 (IDLE_UNLOAD_SEC など) を用意する。

## 確かめ方 (AI-Router を向ける前に curl で)
  KEY=あなたの鍵; B=http://127.0.0.1:50031
  curl -s $B/health                                              # {"ok": true}
  curl -s -H "X-API-Key: $KEY" $B/engines                        # voicevox / coeiroink の running, inflight
  curl -s -H "X-API-Key: $KEY" "$B/speakers?engine=coeiroink"    # 話者の配列
  curl -s -H "X-API-Key: $KEY" -H 'Content-Type: application/json' -d '{"text":"こんにちは","voice":"voicevox:3","speed":1.0}' $B/tts -o out.wav
  file out.wav                                                   # RIFF (little-endian) data, WAVE audio, Microsoft PCM, 16 bit, mono
  curl -s -o /dev/null -w '%{http_code}\n' $B/engines            # 鍵が要るなら 401
  curl -s -H "X-API-Key: $KEY" -H 'Content-Type: application/json' -d '{"text":"x","voice":"voicevox:99999"}' $B/tts   # 404 で detail に style
  curl -s -H "X-API-Key: $KEY" -X POST $B/unload                 # 200
全部通ったら、AI-Router の管理画面で service を tts-wrapper、URL を上の B、API キーを KEY にした行を足す。
```

## 概要

AI-Router の `tts-wrapper` の行は、次の 3 つの場面でラッパーを呼びます。

1. **死活の巡回** (15 秒ごと、全体で 2 秒の待ち): `GET /health` と `GET /engines` を同時に呼びます。
2. **声の一覧** (巡回のあと、15 秒ごと。5 秒の待ち。読み上げの要求のとき 30 秒の待ち): COEIROINK の声は毎回聞き、VOICEVOX の声は `GET /engines` が VOICEVOX を `running` と言っているときだけ聞いて、最後の答えをメモリに覚えます。
3. **読み上げ**: AI-Router の `POST /v1/audio/speech` の要求ごとに、入力を文の終わりで 1,000 字以内に切り、1 片ずつ `POST /tts` を送り、返った WAV を 1 つに繋ぎます。呼び手が `stream: true` を付けたときは、片ごとに `POST /tts/stream` を送り、返ってくる音をそのまま呼び手へ流します (最初の片の最初の音が届いたところで応答の頭を返す。2 片目からは WAV の頭を捨てて続ける。実機での確認はまだ: 開発環境に tts-wrapper の行が無い)。

ラッパーが VOICEVOX を起動するのは `GET /speakers?engine=voicevox`・`POST /tts`・(`engine` なしの `GET /speakers`) のときです。巡回が VOICEVOX を起こし続けないよう、AI-Router は上のとおり `running` のときだけ聞きます。

利用規約: VOICEVOX・COEIROINK のキャラクターごとの規約 (クレジット・商用・用途) は AI-Router が判断しません。声を選び、音を使う側の責任です (行の `license_note` に管理者の言葉を書けます)。

## エンドポイント

| メソッド・パス | 使い方 | いつ呼ばれるか | 鍵 |
| --- | --- | --- | --- |
| `GET /health` | 死活。`{"ok": true}` なら上がっている。エンジンを起動しない | 15 秒ごとの巡回 | ラッパーは確かめない (AI-Router は鍵があれば付けて送る) |
| `GET /engines` | 動いているエンジンと処理中の数 | 15 秒ごとの巡回・声の一覧 | 要る |
| `GET /speakers?engine=coeiroink` | COEIROINK の話者 (ディスクから読む。起動しない) | 声の一覧のたび | 要る |
| `GET /speakers?engine=voicevox` | VOICEVOX の話者 (起動してよい) | 声の一覧のうち、`/engines` で VOICEVOX が `running` のときだけ | 要る |
| `POST /tts` | 読み上げ。WAV を 1 つ返す | 読み上げの 1 片ごと | 要る |
| `POST /tts/stream` | 読み上げ。WAV を作りながら流す (任意) | 呼び手が `stream: true` で頼んだ読み上げの 1 片ごと | 要る |
| `POST /unload` | 動いているエンジンを止める | GPU のグループを他のモデルに渡すとき (順番待ちが下ろすとき) | 要る |
| `POST /kana` | 文の既定の読みとアクセント (任意) | 呼び手の `POST /v1/audio/accent-phrases` | 要る |
| `POST /raw/voicevox/accent_phrases`・`mora_data`・`synthesis` | VOICEVOX の声の高さ・長さと、アクセント句からの合成 (任意) | 呼び手の `POST /v1/audio/accent-phrases` (VOICEVOX の声)・`accent_phrases` の読み上げ | 要る |
| `GET /raw/voicevox/speaker_info`・`/raw/coeiroink/v1/speakers`・`/raw/coeiroink/v1/speaker_policy` | 話者の立ち絵・アイコン・規約 (任意) | 呼び手の `GET /v1/audio/voices/{id}/*` で、まだ覚えていない話者のとき | 要る |

AI-Router は、上の 7 つ以外の `/raw/*` と `POST /engines/{name}/load`・`/engines/{name}/unload` を呼びません。`/tts/stream` は呼び手が `stream: true` を付けたときだけ、`/kana` と `/raw/*` は呼び手がアクセントや話者の画像を頼んだときだけ呼びます (どれも無ければ、その要求だけが失敗する)。

### アクセントと話者の画像 (sskrc/ai-router#23)

- **アクセント句を得る** (`POST /v1/audio/accent-phrases`): `POST /kana` で読む。VOICEVOX の声なら、答えの `kana` を `POST /raw/voicevox/accent_phrases` (`is_kana=true`、`speaker` はその声) に渡し、その声の高さと長さのついた句にする。COEIROINK の声は `/kana` の答えだけ (COEIROINK は高さと長さを使わない)。
- **直した句で読み上げる** (`POST /v1/audio/speech` の `accent_phrases`): VOICEVOX の声は、`GET /speakers?engine=voicevox` でスタイルを確かめ (無い・読み上げでない (`type` が `talk`・`streaming_talk` でない) スタイルは呼び手に `400 unknown_voice`)、高さ・長さの欠けたモーラがあれば `POST /raw/voicevox/mora_data` で補い (VOICEVOX の `Mora` は `pitch`・`vowel_length` が必須なので、欠けたものは 0 で送り、答えから欠けていたものだけを取る。呼び手の値は残す)、`AudioQuery` (`speedScale`・`pitchScale`・`intonationScale`・`volumeScale`・`prePhonemeLength`・`postPhonemeLength`・`pauseLength: null`・`pauseLengthScale: 1`・`outputSamplingRate: 24000`・`outputStereo: false`) を `POST /raw/voicevox/synthesis` に送る (答えの WAV は `/tts` の `canonical_wav` を通らないので、`fmt ` の前に別のチャンクがある・長さが `0xFFFFFFFF` のものは AI-Router が標準の形に書き直す。16 bit PCM の 1〜2ch でなければ失敗)。COEIROINK の声は、句を記法 (`create_kana` と同じ書き方) にして `POST /tts` (`kana: true`) に送る。
- **話者の画像と規約** (`GET /v1/audio/voices/{id}/*`): VOICEVOX は `GET /raw/voicevox/speaker_info` (`resource_format=base64`。`policy`・`portrait`・`style_infos[].icon` を読み、`voice_samples` は読まない)。COEIROINK は `GET /raw/coeiroink/v1/speakers` (全員の `base64Portrait`・`styles[].base64Icon`) を 1 度と、規約が頼まれたら `GET /raw/coeiroink/v1/speaker_policy`。PNG の印のある画像 (アイコン 1 MiB・立ち絵 8 MiB まで) だけを使い、読んだものは覚えて、同じ話者は聞き直さない。
- **信じない**: `/kana`・`/raw/*` の答えも上限まで読み (句と記法の JSON は 4 MiB・`speaker_info` は 32 MiB・COEIROINK の全員は 64 MiB)、句は確かめた欄だけで組み直し (句 1,000・1 句 64 モーラ・全体 2,000 モーラまで)、画像は PNG の印と大きさを、規約は制御文字を見る。

## 認証

[README.md](README.md#認証) のとおり、行の API キーがあれば **`X-API-Key`** で、行の URL にだけ送ります (この種類は `Authorization: Bearer` ではありません)。鍵が空の行は認証のヘッダを何も付けません。リダイレクトは辿りません。行の URL は、ループバック・私的アドレス・私的な名前だけです (公開アドレスは設定の保存が `needs_private_address` で断ります)。

- ラッパーの `TTS_API_KEY` と行の「API キー」を同じ値にします。ラッパーは `X-API-Key` と `Authorization: Bearer` の両方を受けますが、AI-Router が送るのは `X-API-Key` だけです。
- `GET /health` は、鍵を確かめずに答えること (AI-Router は鍵があれば `/health` にも付けて送るので、付いていても無視してかまいません)。
- `401` と `403` は、AI-Router が「ラッパーが API キーを断った (HTTP 401)」と読み、巡回では行が down になり、理由に出ます。

## 状態と下ろす

**状態** (`GET /health` と `GET /engines` を同時に呼びます):

| 結果 | AI-Router の読み |
| --- | --- |
| `/health` が 2xx でない・接続できない・時間切れ | down (理由に「HTTP 状態」「did not answer」) |
| `/health` の本体の `ok` が `true` でない (JSON でない・`ok` が無い・`false`) | down (「the voice wrapper says it is not well」) |
| `/health` が `{"ok": true}` で、`/engines` が 401 か 403 | down (「refused the API key」) |
| `/health` が `{"ok": true}` で、`/engines` がそのほかの失敗 (5xx・JSON でない・時間切れ) | up。仕事中か・載っているかは分からない扱い |
| 両方 2xx | up。`loaded` = `voicevox.running` か `coeiroink.running` のどちらかが `true`、`busy` = 2 つの `inflight` の合計が 1 以上。どちらかの `starting` が `true` なら `busy` = `true`・`loaded` = `false`。VRAM は言わない (`vram_bytes` なし) |

`running` は「要求に答えられる」ときだけ `true` にします。起動の待ち中に `true` と言うと、AI-Router が VOICEVOX の声を聞きに行き、まだ答えない相手に繋いで `502` になります。

**GPU の順番待ち**: ラッパーは VRAM の量を言わないので、AI-Router の順番待ちは大きさを知らず、このモデルを 1 つずつ載せます。GPU 版 (`*_DEVICE=gpu`) の行は GPU のグループに、CPU 版の行は専用のグループ (例 `voice-cpu`) に入れると、順番待ちの相手になりません。

**下ろす**: `POST /unload` を、本体なし・`force` なしで送ります (時間切れ 120 秒)。成功は 2xx。`409` (他の呼び手が処理中) は 5 秒おきに最大 3 回やり直し、それでも `409` なら「ラッパーが忙しいまま」の失敗として諦めます。`force=true` は送りません (他の呼び手の読み上げが壊れるため)。止めたエンジンは、次の要求で自動に起動し直します。

## 要求と応答

### 状態

```json
{"ok": true}
```

```json
{
  "voicevox":  {"running": true,  "starting": false, "inflight": 0, "memory_mb": 244.2, "pid": 3363, "uptime_sec": 45},
  "coeiroink": {"running": false, "starting": false, "inflight": 0, "memory_mb": 0,     "pid": null, "uptime_sec": null}
}
```

AI-Router が読むのは `voicevox.running`・`coeiroink.running`・`voicevox.starting`・`coeiroink.starting` (どれも `true` の真偽値だけを真と読む)・2 つの `inflight` (0 以上の整数) だけです。ほかの欄 (`memory_mb`・`pid` など) は読まず、無い欄は偽・0 です。

### 声の一覧 (`GET /speakers?engine=<voicevox|coeiroink>`)

```json
[
  {"engine": "voicevox", "name": "ずんだもん", "speaker_uuid": "388f246b-0000", "styles": [
    {"name": "ノーマル", "id": 3, "type": "streaming_talk", "voice": "voicevox:3"},
    {"name": "ハミング", "id": 3000, "type": "sing", "voice": "voicevox:3000"}
  ]}
]
```

AI-Router が読むのは `name`・`speaker_uuid`・`styles[].id`・`styles[].name`・`styles[].type` だけです (`engine`・`voice` は読みません)。`speaker_uuid` は、英数字と `-` の 64 字までのときだけ声の `speaker_uuid` に写し、話者の画像と規約を聞くのに使います (形の違うものは無いのと同じ)。

- `id` は 0〜4294967295 の JSON の整数。文字列・小数・負・大きすぎる数・無い `id` のスタイルは読み捨てます。同じ `id` は最初の 1 つだけ。
- VOICEVOX の一覧では、`type` が `"talk"` か `"streaming_talk"` のスタイルだけを読み上げに使います。VOICEVOX 0.25 以降 (実機は 0.26.1) は、読み上げのスタイルをどれも `"streaming_talk"` (読み上げに加えてストリーミング合成もできる) と言います。ほかの `type` (`sing`・`singing_teacher`・`frame_decode`、これから増える種類) は読み捨てます (増えた種類が読み上げられるとは限らないため)。`type` が無ければ読み上げに使えます。COEIROINK の一覧は `type` を見ません (sskrc/ai-router#24)。
- AI-Router が出す声の `id` は、**`voicevox.<id>`** と **`coeiroink.<id>`** です。`name` は `<話者名> (<スタイル名>)` を 64 字まで (片方が空なら残る方だけ。両方空なら声を出さない)、`lang` は `ja`、`speaker` と `style` は話者名とスタイル名をそれぞれ 64 字まで (空なら出さない)。見えない文字 (制御文字・行と段落の区切り・向きを変える文字や幅のない文字) は除かれます。
- 上限は、話者 1,000 人・1 人のスタイル 64 個・声は全部で 2,000 個・一覧の本体 4 MiB。声の並びは COEIROINK が先です。
- 一覧が配列でなければ失敗。両方のエンジンの一覧のうち一方が失敗しても、もう一方が声を出せればそれが答えです (どちらも出せなくて一方が失敗したときだけ、その失敗が答えです)。

### 読み上げ (`POST /tts`)

リクエスト:

```json
{"text": "こんにちは。", "voice": "voicevox:3", "speed": 1.0}
```

| 欄 | 範囲・意味 |
| --- | --- |
| `text` | 1〜1,000 字 (Unicode の文字の数)。長い入力は AI-Router が文の終わり (なければ読点、なければ字数) で切って 1 片ずつ送る (`kana: true` のときは切らない) |
| `voice` | **`voicevox:<数>`** か **`coeiroink:<数>`**。AI-Router の声の `id` (`voicevox.3`) の `.` を `:` にしたもの。`<数>` は ASCII の数字 10 桁まで・`u32` に収まる・符号なし・先頭の 0 なし |
| `speed` | 0.5〜2.0 |

| `pitch`・`intonation`・`volume`・`pre_phoneme_length`・`post_phoneme_length` | 呼び手が頼んだときだけ。−1〜1・0〜4・0〜4・0〜5 秒・0〜5 秒。長い入力を切ったときは、全部の片に同じ値 |
| `kana` | 呼び手が `true` を頼んだときだけ `true`。このとき `text` は切らずに 1 片で送る (1,000 字を超えると呼び手に `input_too_long`) |

ほかのラッパー独自の欄 (`engine`・`speaker`・`sampling_rate` など) は **送りません** (ラッパー側の既定値で動くこと)。

応答: `200`・`Content-Type: audio/wav`・WAV の本体 (`Content-Length` つき)。WAV の条件は次のとおりで、満たさないと AI-Router は失敗にします。

- `Content-Type` が `audio/wav`・`audio/x-wav`・`audio/wave` のどれか (`;` 以降は無視)。
- 先頭 12 バイトが `RIFF`・長さ・`WAVE`、12 バイト目から `fmt `。
- PCM (形式 1)・16 bit・1 か 2 チャンネル・標本化周波数 8,000〜192,000 Hz。`fmt ` の大きさは 16 以上。
- RIFF の長さが 36 以上で、RIFF の長さ + 8 が受けたバイト数以下 (ストリーム用の `0xFFFFFFFF` は断る)。全体が 44 バイト以上。
- 32 MiB まで。`Content-Length` が 32 MiB を超える・超えて流れてくるものは失敗。
- 1 回の読み上げの全ての片は、同じ標本化周波数・チャンネル数・ビット数 (違うと繋げずに失敗)。

### 下ろす (`POST /unload`)

```json
{"stopped": ["voicevox", "coeiroink"]}
```

本体は読まれません (2xx なら成功)。

## ジョブの流れ

無い。読み上げは 1 回の要求で返ります。進み具合・取り消しもありません (AI-Router が呼び手の取り消しで接続を切っても、ラッパーが受けた片はそのまま処理されます)。

## エラー

AI-Router の読み方 (本体は `{"detail": ..., "error": {"code", "message"}}` の両方を入れてください。`error.message` を先に読み、無ければ `detail` (文字列、配列なら最初の要素の `msg`)。`error.code` があれば行に入れます。`detail` だけの古いラッパーも読めます):

| 状況 | ラッパーが返すもの | AI-Router の読み |
| --- | --- | --- |
| 鍵が無い・違う | `401` (`{"detail": "invalid or missing API key"}`) | 「API キーを断られた」。呼び手には `502 upstream_error` |
| 無いスタイル | `404` と `error.code: unknown_voice` (古いラッパーは `detail` に `style` を含む `404`) | **声の誤り**。呼び手には `400 unknown_voice` |
| 長すぎる文 | `413` | ラッパーの失敗。呼び手には `502 upstream_error` |
| 項目の形・範囲 (`voice` の綴り・`speed`・`text` が空) | `422` (または `400`) と `error.code` (`invalid_request`) | エンジンの断り。呼び手には `422 engine_rejected` と理由。`error.code` が無ければ `502 upstream_error` |
| エンジンの失敗・起動できない・接続できない | `502`・`503`・`500` | ラッパーの失敗。`502 upstream_error` |
| 他の呼び手が使っているときの `POST /unload` | `409` | 5 秒おきに最大 3 回やり直す |

- `404` で `error.code` が `unknown_voice` のもの (古いラッパーは `detail` に `style` を含むもの。大文字小文字を問いません) だけが「声が無い」です。`error.code` が別の `404` (エンジン名・道) は、`style` と言っていても声の誤りではなく `502` になります。
- 本体にサービスの場所 (URL・パス) を入れないでください。
- 長さの限りは 1,000 字です。1,000 字未満に絞ると、AI-Router の送る 1 片が `413` になります。

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| 接続の待ち | 5 秒 |
| `GET /health`・`GET /engines` (巡回) | 2 秒 |
| 声の一覧 (巡回のあと) | 5 秒 |
| 声の一覧 (読み上げの要求の中) | 30 秒 |
| `POST /tts` の最初の 1 片 | 240 秒 (エンジンの起動 120 秒 + 読み上げ 120 秒) |
| `POST /tts` の 2 片目から | 120 秒 |
| `POST /unload` | 120 秒 (`409` は 5 秒おきに最大 3 回やり直し) |
| `text` | 1〜1,000 字 |
| `speed` | 0.5〜2.0 |
| WAV 1 つ | 32 MiB |
| JSON (状態・エラーの本体) | 1 MiB |
| 話者の一覧 | 4 MiB・話者 1,000 人・1 人 64 スタイル・声 2,000 個 |
| 呼び手の入力 (`/v1/audio/speech`) | 4,096 字 (AI-Router が 1,000 字の片に切る) |
| `POST /kana`・`/raw/*` (エンジンの起動を含む) | 1 回ごとに 240 秒 |
| 句と記法の JSON (`/kana`・`accent_phrases`・`mora_data`) | 4 MiB |
| `speaker_info`・COEIROINK の `v1/speakers` | 32 MiB・64 MiB |

リトライ: 読み上げ・声の一覧は送り直しません (`POST /unload` の `409` だけ)。

## 最小の模擬サーバーと curl での確かめ

Python の標準ライブラリだけの骨です (VOICEVOX・COEIROINK の代わりに無音の WAV を返します)。`tts.py` として保存して動かします。

```python
import io, json, os, wave
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse, parse_qs

KEY = os.environ.get("TTS_API_KEY")          # 未設定なら認証なし
running = {"voicevox": False, "coeiroink": False}
SPEAKERS = {
    "voicevox": [{"engine": "voicevox", "name": "ずんだもん", "speaker_uuid": "388f246b",
                  "styles": [{"name": "ノーマル", "id": 3, "type": "streaming_talk", "voice": "voicevox:3"}]}],
    "coeiroink": [{"engine": "coeiroink", "name": "アメノちゃん", "speaker_uuid": "cc31327e",
                   "styles": [{"name": "のーまる", "id": 140, "voice": "coeiroink:cc31327e:140"}]}],
}

def wav_bytes():
    out = io.BytesIO()
    with wave.open(out, "wb") as w:
        w.setnchannels(1); w.setsampwidth(2); w.setframerate(24000)
        w.writeframes(b"\x00\x00" * 2400)           # 0.1 秒の無音
    return out.getvalue()

class H(BaseHTTPRequestHandler):
    def send(self, status, body, ctype="application/json"):
        data = body if isinstance(body, bytes) else json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def authorized(self):
        if urlparse(self.path).path == "/health" or not KEY:
            return True
        if (self.headers.get("X-API-Key") or "") != KEY:
            self.send(401, {"detail": "invalid or missing API key"})
            return False
        return True

    def do_GET(self):
        if not self.authorized():
            return
        url = urlparse(self.path)
        if url.path == "/health":
            return self.send(200, {"ok": True})
        if url.path == "/engines":
            return self.send(200, {e: {"running": running[e], "inflight": 0, "memory_mb": 0} for e in running})
        if url.path == "/speakers":
            engine = parse_qs(url.query).get("engine", [None])[0]
            if engine not in ("voicevox", "coeiroink"):
                return self.send(400, {"detail": "unknown engine"})
            if engine == "voicevox":
                running["voicevox"] = True          # 本物は VOICEVOX を起動する
            return self.send(200, SPEAKERS[engine])
        self.send(404, {"detail": "not found"})

    def do_POST(self):
        if not self.authorized():
            return
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if self.path == "/unload":
            for e in running:
                running[e] = False
            return self.send(200, {"stopped": ["voicevox", "coeiroink"]})
        if self.path == "/tts":
            try:
                req = json.loads(body)
                text, voice, speed = req["text"], req["voice"], float(req.get("speed", 1.0))
            except Exception:
                return self.send(422, {"detail": "invalid request"})
            if not (1 <= len(text) <= 1000):
                return self.send(413, {"detail": "text too long"})
            if not (0.5 <= speed <= 2.0):
                return self.send(422, {"detail": "speed out of range"})
            engine, _, style = voice.rpartition(":")
            engine = engine.split(":")[0]
            if engine not in running or not style.isdigit():
                return self.send(422, {"detail": "invalid voice"})
            known = {s["id"] for sp in SPEAKERS[engine] for s in sp["styles"]}
            if int(style) not in known:
                return self.send(404, {"detail": f"style {style} is not installed"})
            running[engine] = True
            return self.send(200, wav_bytes(), "audio/wav")
        self.send(404, {"detail": "not found"})

ThreadingHTTPServer(("0.0.0.0", int(os.environ.get("PORT", "50031"))), H).serve_forever()
```

```sh
TTS_API_KEY=k1 python3 tts.py &
B=http://127.0.0.1:50031; H='X-API-Key: k1'

curl -s $B/health                              # {"ok": true}   (鍵なしで 200)
curl -s -o /dev/null -w '%{http_code}\n' $B/engines              # 401
curl -s -H "$H" $B/engines                     # {"voicevox": {"running": false, ...}, "coeiroink": {...}}
curl -s -H "$H" "$B/speakers?engine=coeiroink" # [{"engine": "coeiroink", "name": ..., "styles": [{"id": 140, ...}]}]
curl -s -H "$H" -H 'Content-Type: application/json' \
  -d '{"text":"こんにちは","voice":"voicevox:3","speed":1.0}' $B/tts -o out.wav -w '%{http_code} %{content_type}\n'   # 200 audio/wav
head -c 12 out.wav | xxd                       # RIFF .... WAVE
curl -s -H "$H" -H 'Content-Type: application/json' -d '{"text":"x","voice":"voicevox:99"}' $B/tts   # 404 {"detail": "style 99 is not installed"}
curl -s -H "$H" -X POST $B/unload              # 200 {"stopped": [...]}
```

これは上の骨で実際に確かめた手順です。本物のラッパーを作るときは、`POST /tts` の中で VOICEVOX・COEIROINK を呼び、`/unload` で engine の処理を止め、処理中は `409` にします。

## 管理画面で足す

[README.md](README.md#管理画面で行を足す) のとおり、管理画面で行を足します。この種類の欄:

| 欄 | 値 |
| --- | --- |
| service | `tts-wrapper` |
| URL | `http://<機械>:50031` (私的アドレス・ループバックだけ) |
| API キー | ラッパーの `TTS_API_KEY` と同じ値 (無ければ空) |
| GPU グループ | GPU 版は GPU のグループ、CPU 版は専用のグループ (例 `voice-cpu`)。既定は `gpu1` |
| `license_note` | 任意。使ってよい声の範囲や表記の約束 (200 字まで)。`GET /v1/engines` には出ない |

モデルの欄・同時に取る数の欄はありません (1 回に 1 つずつ)。呼び手が使う道は `POST /v1/audio/speech` と `GET /v1/engines` の `tts.voices` ([../ai-router.md](../ai-router.md#別の機械のエンジン-tts-wrappertriposrtrellis2hyperflow))。声の `id` は `voicevox.<数>`・`coeiroink.<数>` です。`voicevox.<数>` の形の声は、一覧に無くても形の検査だけで通してラッパーに送ります (一覧を聞くことが VOICEVOX を起動するため)。ラッパーがそのスタイルを知らなければ `400 unknown_voice` です。`coeiroink.<数>` の声は一覧にあるものだけが通ります。

## 出どころ

実装は、`apps/backend-rs/core/src/ai_service_client/tts_wrapper.rs` (道・読み方・検査)・`tts_wrapper/accent.rs` (アクセント句の形と記法)・`tts_wrapper/faces.rs` (話者の画像と規約・覚え方)・`speech.rs` (種類の選び方)・`own_api.rs` (状態・下ろす)・`mock_tts_wrapper.rs` (約束どおりの見本)・`apps/backend-rs/router/src/audio_api.rs` (片に切る・時間切れ・誤りの対応)・`speech_text.rs` (WAV を繋ぐ)・`liveness.rs` (巡回)・`engine_info.rs` (声の一覧)・`apps/backend-rs/core/src/config.rs` と `ai_backends.rs` (行の欄・私的アドレスの検査)。仕様の文書は [../ai-service-protocols.md](../ai-service-protocols.md) の「`tts-wrapper`」、ラッパーの README の写しは `docs/NewBackends/VOICEVOX and COEIROINK.md`。

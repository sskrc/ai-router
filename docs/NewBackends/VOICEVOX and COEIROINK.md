# TTS Wrapper API リファレンス

VOICEVOX と COEIROINK を単一のHTTP APIで扱うラッパーです。

- ベースURL: `http://<host>:50031`（`./tts.sh` の `PORT` で変更可）
- 自動生成のSwagger UI: `/docs`、OpenAPI: `/openapi.json`、簡易WebUI: `/ui`
- 認証: 環境変数 `TTS_API_KEY` を設定するとAPIキー認証が有効（§2「認証」）。未設定なら認証なし。リクエスト/レスポンスのJSONはUTF-8。
- 対象エンジン: VOICEVOX Engine 0.26.1 / COEIROINK v2.13.0（いずれもCPU版）

## 1. 全体像

```
client ──> wrapper :50031 ──┬─> VOICEVOX  engine 127.0.0.1:50021
                            └─> COEIROINK engine 127.0.0.1:50032
```

| 項目 | 挙動 |
|---|---|
| エンジンの起動 | 遅延起動。最初にそのエンジンが必要なリクエストが来た時に起動（起動待ちで数秒〜十数秒かかる） |
| COEIROINKの読み・アクセント | 常にVOICEVOXの `/accent_phrases` で生成し、COEIROINKの `prosodyDetail` に変換して使用。COEIROINK利用時はVOICEVOXも自動起動 |
| アンロード | 両エンジンにモデル単位のアンロードAPIがないため、エンジンプロセスを停止してメモリを解放。次のリクエストで自動再起動 |
| 自動アンロード | 環境変数 `IDLE_UNLOAD_SEC` を秒数で指定すると、その時間アイドルのエンジンを自動停止（0=無効） |

## 2. 共通仕様

### 認証（APIキー）

`TTS_API_KEY` を設定して起動すると、全エンドポイントでAPIキーが必須になります。複数キーはカンマ区切り（`TTS_API_KEY=key1,key2`）で、どれか1つに一致すればOKです。**未設定または空の場合は認証が無効**で、起動ログに警告が出ます。

キーは次のいずれかで送ります。

| 方式 | 例 |
|---|---|
| `X-API-Key` ヘッダ | `-H 'X-API-Key: <key>'` |
| `Authorization: Bearer` | `-H 'Authorization: Bearer <key>'` |

```bash
export TTS_API_KEY=$(openssl rand -hex 32)   # キー生成の例
./tts.sh restart
curl -H "X-API-Key: $TTS_API_KEY" localhost:50031/engines
```

- 認証不要のパス: `GET /health`（死活監視用）、`/ui`（静的HTMLのみ。APIを呼ぶ際は「APIキー設定」ボタンで入力したキーをブラウザの localStorage に保存して送信）、`/docs`・`/redoc`・`/openapi.json`（ドキュメント）。
- `/docs`（Swagger UI）は右上の **Authorize** にキーを入力すると「Try it out」で使えます。
- `/raw/{engine}/...` も同じキーで保護されます。
- キー不一致・未指定は `401 {"detail": "invalid or missing API key"}`（`WWW-Authenticate: Bearer` 付き）。
- キーの比較は定数時間（`hmac.compare_digest`）。通信は平文HTTPなので、LAN外へ公開する場合はリバースプロキシでTLSを併用してください。

### ステータスコード

| コード | 意味 |
|---|---|
| 200 | 成功 |
| 401 | APIキーが無効または未指定（`TTS_API_KEY` 設定時） |
| 404 | 不明なエンジン名、未インストールのCOEIROINKスタイルID |
| 409 | アンロード対象のエンジンが処理中（`force=true` で回避） |
| 422 | 入力不正（必須項目欠落、`voice` 形式不正、エンジンが4xxを返した場合＝AquesTalk記法エラー等） |
| 502 | エンジンが5xxを返した／接続できない |
| 503 | エンジンの起動に失敗・タイムアウト（120秒）。`logs/<engine>.log` を参照 |

エラーボディは `{"detail": "..."}` 形式です。

### voice ID

話者のスタイルを一意に指す文字列です。`GET /speakers` の各スタイルの `voice` で取得できます。

| エンジン | 形式 | 例 |
|---|---|---|
| VOICEVOX | `voicevox:<styleId>` | `voicevox:3` |
| COEIROINK | `coeiroink:<speakerUuid>:<styleId>` | `coeiroink:3c37646f-3881-5374-2a83-149267990abc:6` |
| COEIROINK（省略形） | `coeiroink:<styleId>` | `coeiroink:140` |

COEIROINKのスタイルIDはインストール済みキャラ間で一意なので、UUIDは省略できます。

## 3. 話者

### `GET /speakers`

両エンジンの話者一覧を返します。

| クエリ | 説明 |
|---|---|
| `engine` | `voicevox` または `coeiroink`。省略で両方 |

- VOICEVOX分は取得のためにエンジンを起動します。COEIROINK分はディスク上の `speaker_info/*/metas.json` から読むため、エンジンは起動しません（モデルが存在するスタイルのみ）。

```json
[
  {"engine": "voicevox", "name": "ずんだもん", "speaker_uuid": "388f246b-...",
   "styles": [{"name": "ノーマル", "id": 3, "type": "streaming_talk", "voice": "voicevox:3"}]},
  {"engine": "coeiroink", "name": "アメノちゃん", "speaker_uuid": "cc31327e-...",
   "styles": [{"name": "のーまる", "id": 140, "voice": "coeiroink:cc31327e-...:140"}]}
]
```

インストール済みのCOEIROINK公式キャラ: 25キャラ・75スタイル。

## 4. 音声合成

### リクエストボディ（`/tts` と `/tts/stream` 共通）

| フィールド | 型 | 既定 | 説明 |
|---|---|---|---|
| `text` | string | **必須** | 読み上げテキスト |
| `voice` | string | – | voice ID（§2）。指定時は `engine` / `speaker` / `speaker_uuid` より優先 |
| `engine` | string | – | `voicevox` / `coeiroink`（`voice` 未指定時に必須） |
| `speaker` | int | – | スタイルID（`voice` 未指定時に必須） |
| `speaker_uuid` | string | – | COEIROINKのみ。省略時はスタイルIDから解決 |
| `speed` | float | 1.0 | 話速 |
| `pitch` | float | 0.0 | 音高（目安 -0.15〜0.15） |
| `intonation` | float | 1.0 | 抑揚（目安 0〜2） |
| `volume` | float | 1.0 | 音量 |
| `pre_phoneme_length` | float | 0.1 | 音声前の無音（秒） |
| `post_phoneme_length` | float | 0.1 | 音声後の無音（秒） |
| `sampling_rate` | int | 24000 | 出力サンプリングレート |
| `kana` | bool | false | `text` をAquesTalk風記法として解釈（例 `コンニチワ'、セカイ'`）。各アクセント句にアクセント記号が必要 |
| `segment_length` | float | 0.3 | VOICEVOXストリーミングの1セグメント長（秒）。COEIROINKでは無視 |

出力は16bit・モノラルPCMのWAVです。

### `POST /tts`

合成完了後に `audio/wav` を一括で返します。

```bash
curl -X POST localhost:50031/tts -H 'Content-Type: application/json' \
  -d '{"voice":"voicevox:3","text":"こんにちは","speed":1.1}' -o out.wav
```

### `POST /tts/stream`

チャンク転送の `audio/wav` を返し、完成した部分から順に受信できます。応答ヘッダ `X-Stream-Mode` で方式が分かります。

| エンジン | `X-Stream-Mode` | 方式 |
|---|---|---|
| VOICEVOX | `native` | VOICEVOXの `/streaming_synthesis` を中継。先頭のWAVヘッダは即座に返る |
| COEIROINK | `sentence` | 非対応のため擬似ストリーミング。`。！？!?` と改行で文に分割（短い文は8文字程度にまとめる）し、1文ごとに合成して送信。送信中に次の文を先行合成。`kana=true` の場合は分割せず1チャンク |

- COEIROINKの場合、WAVヘッダのデータ長・RIFF長は未確定を表す `0xFFFFFFFF`、サンプルレートは `sampling_rate`。ストリーム対応プレーヤー（`ffplay`、WebAudio等）向けです。
- 最初の1文（COEIROINKは最初の文）の合成に失敗した場合は、通常のエラーステータスで返ります。ストリーム開始後のエラーは接続断になります。

```bash
curl -N -X POST localhost:50031/tts/stream -H 'Content-Type: application/json' \
  -d '{"voice":"voicevox:3","text":"長い文章です。続きます。"}' | ffplay -nodisp -autoexit -i -
```

ブラウザでのPCM逐次再生の実装例は `wrapper/static/index.html` を参照してください。

## 5. エンジン管理

### `GET /engines`

```json
{"voicevox": {"running": true, "pid": 3363, "memory_mb": 244.2, "inflight": 0,
              "url": "http://127.0.0.1:50021", "uptime_sec": 45},
 "coeiroink": {"running": false, "pid": null, "memory_mb": 0, "inflight": 0,
               "url": "http://127.0.0.1:50032", "uptime_sec": null}}
```

`memory_mb` はエンジンのプロセスグループ全体のRSS、`inflight` は処理中リクエスト数（ストリーム中も加算）です。

### `POST /engines/{name}/load`

`name` は `voicevox` または `coeiroink`。エンジンを起動して状態を返します（起動済みなら何もしません）。

| クエリ | 説明 |
|---|---|
| `speaker` | VOICEVOXのみ。スタイルIDを指定すると `/initialize_speaker` でモデルを事前ロード |

### `POST /engines/{name}/unload`

`name` は `voicevox` / `coeiroink` / `all`。エンジンプロセスを停止しモデルを解放します。

| クエリ | 説明 |
|---|---|
| `force` | `true` で処理中でも停止。既定 `false`（処理中は409） |

- 停止したエンジンは次のリクエストで自動起動します。
- COEIROINKにキャラを追加した後は、これでアンロードすると再起動時に `speaker_info/` が再読込されます。
- COEIROINK利用中にVOICEVOXだけアンロードしても、次のリクエストで再起動します。

### `POST /unload`

`/engines/all/unload` と同じ（`force` も同様）。

### `GET /health`

`{"ok": true}`。エンジンは起動しません。認証不要。

## 6. 生エンジンAPIへの中継

### `GET|POST|PUT|DELETE /raw/{engine}/{path}`

各エンジンのネイティブAPIにリクエストをそのまま転送します（必要ならエンジンを自動起動）。クエリ・ボディ・ヘッダを引き継ぎます。

```bash
curl -X POST 'localhost:50031/raw/voicevox/audio_query?speaker=3&text=こんにちは'
curl localhost:50031/raw/coeiroink/v1/speakers
```

COEIROINKへのPOSTのみ、次の補正が入ります（VOICEVOX音素化の適用）。

- `/raw/coeiroink/v1/estimate_prosody`、`.../v1/estimate_prosody_from_kana`: VOICEVOXで解析し `{"detail": [...]}`（`prosodyDetail` 形式）を返す。COEIROINK本来の応答にある `plain` は含まれません。
- `v1/*` へのJSONボディに `text` と `speakerUuid` があり `prosodyDetail` が無い場合、VOICEVOXで生成した `prosodyDetail` を自動補完。

## 7. 設定・運用

### 環境変数

| 変数 | 既定 | 説明 |
|---|---|---|
| `TTS_API_KEY` | 空 | APIキー（カンマ区切りで複数可）。空なら認証無効 |
| `PORT` | 50031 | ラッパーの待受ポート（`tts.sh` が参照） |
| `PRELOAD` | 空 | 起動時に先に立ち上げるエンジン。`voicevox,coeiroink` |
| `IDLE_UNLOAD_SEC` | 0 | アイドル自動アンロードまでの秒数（0=無効） |
| `VOICEVOX_PHONEMIZER_SPEAKER` | 3 | COEIROINKの音素化に使うVOICEVOXスタイルID |
| `VOICEVOX_DEVICE` / `COEIROINK_DEVICE` | `gpu` / `gpu` | 使用するビルド（`cpu` または `gpu`）。GPU版が未導入ならCPU版にフォールバック |
| `VOICEVOX_GPU` / `COEIROINK_GPU` | 1 / 1 | 使用するGPU番号（`nvidia-smi` と同じPCI順。`0,1` のような複数指定も可）。GPU使用時のみ有効 |
| `VOICEVOX_PORT` / `COEIROINK_PORT` | 50021 / 50032 | エンジンの内部ポート |

### 起動・停止

```bash
./tts.sh start | stop | restart | status    # 例: IDLE_UNLOAD_SEC=600 ./tts.sh start
```

ログは `logs/wrapper.log`、`logs/voicevox.log`、`logs/coeiroink.log`。ラッパー停止時は両エンジンも停止します。

### COEIROINKキャラの追加・再取得

`python3 -I scripts/download_coeiroink.py`（`downloads/download_info.json` を元に公式キャラを順次取得。再開可能）。完了後 `POST /engines/coeiroink/unload` で再読込。

## 8. GPU

`GET /engines` の `device`（`gpu:1` / `cpu`）と `build` で、実際に使っているビルドが分かります。

- VOICEVOX: NVIDIA版（`voicevox/linux-nvidia`、CUDA 12・cuDNN 9同梱）を `--use_gpu` で起動。既定はGPU 1（GTX 1070）。GPU 0（Tesla P40）が他のプロセスでVRAMを使い切っていると推論がメモリ不足で失敗するため、空き状況に応じて `VOICEVOX_GPU` を変えてください。
- COEIROINK: GPU版（`coeiroink/COEIROINK_LINUX_GPU_v.2.13.0`）を使用。既定はGPU 1。
  - 配布版のPyTorch 2.10+cu128は `sm_70` 以上のみ対応でPascal（P40・GTX 1070＝sm_61）では動かないため、同じ2.10.0の **cu126ビルド**（sm_50以降対応）の `.so` 13個で差し替えています（元ファイルは `coeiroink/torch_cu128_backup/` に保存。元に戻すにはそのパスを `engine/_internal/torch/` に上書きコピー）。
  - CUDAライブラリは `cuda12_libs/`（NVIDIA公式wheel）を `LD_LIBRARY_PATH` で供給しています。
  - 話者データ（`speaker_info`）はCPU版ディレクトリへのシンボリックリンクで共有しています。
- VRAMに注意: GPU 1（8GB）は他プロセスも使うため空きが少なく、VOICEVOX（約0.6GB）とCOEIROINK（約1.7GB＋キャラごとのモデル）を同居させると不足し得ます。不足する場合は `unload` するか、`COEIROINK_DEVICE=cpu` / `VOICEVOX_DEVICE=cpu` を使ってください。
- 例: `VOICEVOX_GPU=1 ./tts.sh restart` / `VOICEVOX_DEVICE=cpu ./tts.sh restart`

## 9. 既知の制限

- モデル単位のアンロードは不可（エンジン単位のみ）。
- COEIROINKは実ストリーミング非対応のため、最初の音が出るまでの時間は1文の合成時間に依存。初回は不要なモデルロードで十数秒かかることがある。
- 認証はAPIキー1種類のみ（ユーザー別権限・レート制限なし）。`TTS_API_KEY` 未設定時は認証なしなので、信頼できるネットワーク内でのみ利用してください。
- 歌唱合成、ユーザー辞書、プリセットなどVOICEVOXの追加機能は `/raw/voicevox/...` 経由で利用してください。
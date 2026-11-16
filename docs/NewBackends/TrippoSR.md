# TripoSR API 仕様

`api_server.py`(FastAPI)が提供するREST APIです。画像から3Dメッシュを生成し、GPUへのモデルのロード/アンロードを制御できます。

## 起動

```bash
cd TripoSR-main
TRIPOSR_API_KEY=your-secret ../.venv/bin/python api_server.py --port 8000 --idle-timeout 300
```

| オプション | デフォルト | 説明 |
|---|---|---|
| `--host` | `127.0.0.1` | バインドアドレス。外部公開は `0.0.0.0` |
| `--port` | `8000` | ポート |
| `--idle-timeout` | `0` | N秒アイドルでGPUから自動アンロード(0で無効) |
| `--api-key` | env `TRIPOSR_API_KEY` | APIキー。未設定だと起動を拒否 |
| `--no-auth` | off | 認証を無効化(非推奨) |

モデルは常にアンロード状態で起動します(`/load` または最初の `/generate` でロード)。

起動後、Swagger UIが `http://<host>:<port>/docs` で利用できます。

## 認証

全エンドポイントで `X-API-Key: <キー>` ヘッダが必須です。キーが無い/不一致の場合は `401` を返します(Swagger UIの `/docs` は認証なしで表示できますが、各APIの実行にはキーが必要です)。

```bash
curl -H "X-API-Key: your-secret" http://localhost:8000/status
```

## モデルの状態

| 状態 | `model_in_memory` | `model_on_gpu` | 説明 |
|---|---|---|---|
| 未ロード | false | false | 初期状態、または `unload?full=true` 後 |
| GPU上 | true | true | 推論可能 |
| CPUに退避 | true | false | `unload` 後。RAMに残るので再ロードが速い |

`/generate` は未ロード/退避中でも、自動でGPUへロードしてから実行します。

## エンドポイント

### `GET /status`

状態とVRAM使用量を返します。

```json
{
  "device": "cuda:0",
  "model_in_memory": true,
  "model_on_gpu": true,
  "idle_timeout_sec": 0,
  "idle_for_sec": 12.3,
  "vram_allocated_mb": 1608.5,
  "vram_reserved_mb": 3050.0,
  "vram_free_mb": 19677.8,
  "vram_total_mb": 22905.9
}
```

VRAM関連のキーはCUDA利用時のみ含まれます。

### `POST /load`

モデルをGPUへロードします(未ロードならディスクから読み込みます)。レスポンスは `/status` と同じです。

### `POST /unload`

GPUからモデルを解放します。

| クエリ | 型 | デフォルト | 説明 |
|---|---|---|---|
| `full` | bool | `false` | `false`: CPU(RAM)へ退避。`true`: モデルを完全に破棄 |

レスポンスは `/status` と同じです。推論中は完了まで待ちます。

### `POST /generate`

画像から3Dメッシュを生成します。`multipart/form-data` で送信します。

| フィールド | 型 | デフォルト | 説明 |
|---|---|---|---|
| `image` | file | (必須) | 入力画像(PNG/JPEG等) |
| `format` | string | `glb` | `glb` または `obj` |
| `mc_resolution` | int | `256` | Marching Cubesの解像度(32〜320)。大きいほど高精細でVRAM消費増 |
| `remove_background` | bool | `true` | 背景除去(rembg)を行う |
| `foreground_ratio` | float | `0.85` | 背景除去時の前景比率(0.5〜1.0) |

成功時は200で、メッシュのバイナリを返します。

| format | Content-Type | ファイル名 |
|---|---|---|
| glb | `model/gltf-binary` | `mesh.glb` |
| obj | `text/plain` | `mesh.obj` |

エラー:

| ステータス | 原因 |
|---|---|
| 401 | APIキーが無い、または不一致 |
| 400 | `format` / `mc_resolution` / `foreground_ratio` が範囲外、または画像が不正 |
| 507 | CUDAメモリ不足(モデルを解放して返す。`mc_resolution` を下げて再試行) |

## 使用例

```bash
# 生成
curl -H "X-API-Key: $KEY" -F image=@chair.png -F format=glb -o out.glb http://localhost:8000/generate

# 背景除去なし、OBJ、解像度128
curl -H "X-API-Key: $KEY" -F image=@obj.png -F remove_background=false -F format=obj \
     -F mc_resolution=128 -o out.obj http://localhost:8000/generate

# 状態確認 / アンロード / 完全破棄
curl -H "X-API-Key: $KEY" http://localhost:8000/status
curl -H "X-API-Key: $KEY" -X POST http://localhost:8000/unload
curl -H "X-API-Key: $KEY" -X POST "http://localhost:8000/unload?full=true"
```

Python:

```python
import requests

H = {"X-API-Key": "your-secret"}

with open("chair.png", "rb") as f:
    r = requests.post("http://localhost:8000/generate",
                      headers=H, files={"image": f}, data={"format": "glb"}, timeout=300)
r.raise_for_status()
open("out.glb", "wb").write(r.content)

requests.post("http://localhost:8000/unload", headers=H)
```

## 並行処理・制約

- 推論とロード/アンロードは1つのロックで排他制御されます。同時リクエストは直列に処理され、キューの上限や順位取得の仕組みはありません(待機中は接続が開いたままです)。
- 自動アンロード(`--idle-timeout`)は推論中には動作しません。
- 認証はAPIキー1つのみです(HTTPSではないため、外部公開時はTLS終端のリバースプロキシ経由を推奨)。
- 生成結果は一時ファイルとして作られ、レスポンス送信後に削除されます。
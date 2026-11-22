# dev (`ai-router-dev`) への配備と実機の確認: 行の事実をバックエンドから取る (2026-11-22)

対象は main の HEAD `4c25f97` ([model-facts-from-backend-2026-11-22.md](model-facts-from-backend-2026-11-22.md)。sskrc/ai-router#5)。**コードは変えていない** (配備と実機の確かめだけ)。dev の DB は作り直していない。行の表も変えていない。

## 配備

- コンテナはこの作業ツリーをマウントしている (`dev-source`: `/home/riichi/Desktop/ai-router` → `/opt/ai-router`)。追跡されるファイルの変更は無かった (未追跡は `apps/ai-router-admin-beta/`・`docs/AI/research/open/music-gen-oom-2026-11-19.md`)。
- `./ai-router-setup.sh --dev` を `~/claude-heavy.sh` の枠 (`CARGO_BUILD_JOBS=3`・`CARGO_INCREMENTAL=0`) で流した。**`rc=0`・2 分 3 秒**。
- `/healthz` は `{"status":"ok","version":"0.7.1"}`。`caddy`・`ai-router`・`ollama`・`ai-embedding`・`ai-whisper`・`ai-yomitoku`・`ai-face`・`ai-clip`・`ai-kokoro`・`ai-separator`・`ai-searxng`・`ai-loopback-guard` はすべて active。

## 実機の行の事実 (`GET /admin/endpoints` の `status[].server`)

確かめるために管理トークン `check-20261122` を作り、読んだあとすぐ取り消した。26 行のうち LLM の 13 行はすべて up。

| 種類 | モデル | `server` の窓 | 画像 | 思考 | 道具 |
| --- | --- | ---: | --- | --- | --- |
| openai (Gemma-V100 のパッチ入り router) | gemma4-12b | 32768 | ✓ | - | - |
| 同 | gemma4-e4b | 32768 | ✓ | - | - |
| openai (Bonsai2-V100 のパッチ入り router) | bonsai-2-27b | 65536 | ✓ | - | - |
| openai (パッチ無しの router。起動引数から) | qwen3.8-27b | 16384 | ✓ | - | - |
| 同 | jevk5-4b | 262144 | ✗ | - | - |
| 同 | gemma-4-12b / gemma-4-26b | 131072 / 65536 | ✓ | - | - |
| 同 | lfm3-vl-2b (2 台) | 128000 / 32768 | ✓ | - | - |
| 同 (読み込み済み) | gemma-4-e4b (2 台) | 65536 / 16384 | ✓ | toggle | ✓ |
| strata (SyncStrata) | qwen3.8-flash-next-sync-xs | 262144 | ✓ | toggle | - |
| strata | qwen3.8-flash-next-gsq-rco-iq3_xxs | - | - | toggle | - |

- Gemma・Bonsai・SyncStrata の窓と画像は、Issue の表と同じ。パッチ無しの router の窓は、調査の実測 (読み込み後の `/props`) と同じ。読み込まれていない router のモデルの思考と道具は分からない (方針 F4 のとおり)。モデルは読み込まれなかった。
- **Strata (`:8080`) の行だけ窓と画像が空**。Strata の一覧の id は `qwen3.8-flash-next-iq3_xxs` で、行の `model` (`qwen3.8-flash-next-gsq-rco-iq3_xxs`) と違うため、一覧にその行のモデルが無い。コードの誤りではなく、行の `model` の名前が古い。直すかは利用者が決める (行の `model` を `qwen3.8-flash-next-iq3_xxs` にすれば取れる)。
- 2 台の Strata とも、`GET /v1/models` は Issue の形 (`meta.n_ctx`・`architecture.input_modalities`・`status.value`) で答え、`GET /v1/models/{id}` は **404** だった。Strata の行は一覧だけが出所 (一覧を先に読む方針 F3 と合う)。

# RN4: 環境変数 `RAG_*` を `AI_ROUTER_*` にした (2026-11-07)

方針: [ai-router-rag-remnants-2026-11-07.md](../plan/open/ai-router-rag-remnants-2026-11-07.md) の RN4・§1。

## 何を変えたか

`RAG_` で始まる環境変数の名前を、`AI_ROUTER_` に替えた (チャットに移る `RAG_MCP_*` を除く)。コード・コメント・試験の期待・セットアップ (`setup/`)・`setup/constants.json`・`ai-router-deploy.toml.example`・`docs/ai-router.md`・`scripts/setup/gpu_probe.py`・`apps/ai-worker/install_worker_requirements.py`・生成した型 (`apps/ai-types/src/*.generated.ts` の先頭の注) が対象。

| 前 | 後 |
| --- | --- |
| `RAG_DATA_DIR` | `AI_ROUTER_DATA_DIR` (下の「衝突」) |
| `RAG_WRITE_GENERATED` | `AI_ROUTER_WRITE_GENERATED` |
| `RAG_GPU_FILE` | `AI_ROUTER_GPU_FILE` |
| `RAG_NATIVE_BINARY_ROOT`・`_PROBE`・`_SELECT`・`_BACKEND`・`_STACK_ROOT`・`_SOURCE_ROOT` | `AI_ROUTER_NATIVE_*` |
| `RAG_CONVERT_USER`・`_WORKSPACES`・`_SOCKET`・`_CLIENTS_GROUP` | `AI_ROUTER_CONVERT_*` |
| `RAG_FFMPEG_HWACCEL` | `AI_ROUTER_FFMPEG_HWACCEL` |
| `RAG_TEST_*`・`RAG_SD44_PROBE_INTERNAL_TOKEN`・`RAG_SR44_…`・`RAG_TEST_SR69_…`・`RAG_TEST_SD64*` (試験だけの名前) | `AI_ROUTER_…` |
| Rust の定数 `RAG_BACKEND_ENV` (`native_binaries.rs`) | `NATIVE_BACKEND_ENV` (名前が env 名の写しだったので) |

## 衝突

- `RAG_DATA_DIR` と、既にあるセットアップの設定 `AI_ROUTER_DATA_DIR`。`92-ai-router.sh` はユニットの `RAG_DATA_DIR` に `$AI_ROUTER_DATA_DIR` と同じ値を書いていたので、同じ意味である。1 つの名前 `AI_ROUTER_DATA_DIR` にまとめた。セットアップの設定は書き出す側 (ホストのシェル) の変数で、ユニットの環境は各プロセスのものなので、読み違えは起きない。
- 注意: whisper のユニットの環境 (`40-env-files.sh`) は、これまでも `RAG_DATA_DIR` にコンテナのデータの場所 (`$AI_CONTAINER_DATA_DIR`) を書いていた。値はルーターと違う (別のプロセスの別の環境ファイルなので衝突はしない)。そのまま `AI_ROUTER_DATA_DIR` になった。
- 上のほかは、`AI_ROUTER_*` の既存の名前 (`AI_ROUTER_URL`・`_TOKEN`・`_CONFIG` など) と重ならない (`rg -o 'RAG_[A-Z0-9_]+'` の一覧と `AI_ROUTER_[A-Z0-9_]+` の一覧を突き合わせた)。

## 変えなかったもの

- `RAG_MCP_*` (`RAG_MCP_USER`・`RAG_MCP_HOME`・`RAG_MCP_HIDE`): チャットに移る。チャットの方針の G5 が替える。
- `FS_*` の環境変数: RN13 の ⑦。
- `docs/AI_Chat.md` の `$RAG_DATA_DIR/ai_backups/` (チャットの文書で、RAG-System の本体の話。チャットが移るときに書き換わる)。
- `docs/AI/` の過去の記録。

## 確かめたこと

- `AI_ROUTER_WRITE_GENERATED=1 cargo test --workspace --locked`: 全部通過 (生成した型 7 ファイルの先頭の注だけが変わった)。
- `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0。
- `scripts/check-shell.sh` (shellcheck 0.11): OK。`python3 -m unittest discover -s scripts/tests`: 16 件 OK。`python3 -P scripts/check-settings-example.py`: OK (75 の設定・例に 18)。`check-doc-links.py`: 0 broken。`check-code-doc-refs.py`: OK。
- 実機 (dev) は触っていない。RN11 で作り直して確かめる。

## 残したこと

- `RAG_MCP_*` (上のとおり)。

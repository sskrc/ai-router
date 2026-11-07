# RN5: 置き場のパスを `ai-router` の名前にした (2026-11-07)

方針: [ai-router-rag-remnants-2026-11-07.md](../plan/open/ai-router-rag-remnants-2026-11-07.md) の RN5・§1。

## 何を変えたか

`/opt/rag-system`・`/var/lib/rag-system`・`/etc/rag-system`・`/run/rag-system` を、`/opt/ai-router`・`/var/lib/ai-router`・`/etc/ai-router`・`/run/ai-router` に替えた。

方針を書いた時点で、`setup/`・`deploy/`・nftables・systemd のユニットは既に `/etc/ai-router/…`・`/run/ai-router/…`・`/opt/ai-router` を使っていた (`setup/constants.json` の `AI_ROUTER_GPU_FILE` の先 `/etc/ai-router/gpu.json` も同じ)。残っていたのは、コードの既定値・試験の期待・コメントだけである。

- `apps/ai-worker/ai_worker_common.py`・`fetch_models.py`・`separator_worker.py`・`tts_worker.py`: `AI_MODEL_DIR` の既定 `/var/lib/ai-router/ai-models`。
- `core/src/converter.rs`: 変換用の利用者の割り当ての名簿 `/run/ai-router/converter-uids`。
- `core/src/backend_runtime.rs`・`native_binaries.rs`・`whisper_service/runtime.rs`: native スタックの試験の期待 `/opt/ai-router/native-stack/…`。
- `core/src/converter_sandbox.rs`: 隠す場所の試験は、データの場所 `/var/lib/ai-router` と「同じ機械の別のアプリのデータ」を別の名前にしておく必要がある。後者の例を `/srv/app-data` にした (期待の 3 件・重複の 1 件の筋は変えない)。
- `harness/src/mcp.rs` の試験の例の `/var/lib/rag-system` も同じ置換に入った (チャットに移る側のファイルだが、パスの例だけ)。

## 変えなかったもの

- チャットに移るもの: `/var/lib/rag-mcp`・`/run/rag-mcp-dev` (`harness/src/mcp.rs`)・`rag-code-sandbox`・`rag-yt-dlp` の置き場。チャットの方針の G5 が替える。
- `docs/AI_Chat.md` の `/var/lib/rag-mcp`。

## 確かめたこと

- `cargo test --workspace --locked` 全部通過・`cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings` 警告 0。
- `scripts/check-shell.sh` (shellcheck 0.11) OK・`python3 -m unittest discover -s scripts/tests` OK・`python3 -P scripts/check-settings-example.py` OK。
- `git grep -E '/(opt|var/lib|etc|run)/rag-' -- . ':!docs/AI'` の残りは、上のチャットに移る `rag-mcp` だけ。
- 実機 (dev) は触っていない。RN11 で作り直して確かめる。

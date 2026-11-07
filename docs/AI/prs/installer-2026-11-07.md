# AI-Router のインストーラをこのリポジトリへ持ってきた (2026-11-07)

RAG-System (`sskrc/RAG-System-2`) の `e7b09490` にある `async-setup.sh`・`setup/`・`scripts/` のうち、**AI-Router に要るものだけ**を持ってきて、AI-Router を単独で入れられるサーバーにした。RAG-System のインストーラは AI を入れない (向こうの担当がそう直す)。移行・後方互換のコードは書いていない。元の方針は RAG-System の `docs/AI/plan/open/ai-router-switch-2026-11-02.md` (5b-3)。

## 何を移したか

| 何 | 場所 |
| --- | --- |
| 入口 | `ai-router-setup.sh` (`settings`・`render`・`apply-config`・`tokens`、`--dev`)。設定は TOML 1 つ (`ai-router-deploy.toml`・`ai-router-dev.toml`、ひな形 `ai-router-deploy.toml.example`) |
| ホストの段 | `setup/host/`: 設定の表 (`10-settings.sh`)・検査・LXD (GPU のパススルー・データのマウント・proxy デバイス 1 つ)・送るもの・dev・**トークン (`65-tokens.sh`)**・完了の表示 |
| コンテナの段 | `setup/container/`: 基本のパッケージ・Rust/uv/pnpm・ビルド (`ai_router`・`ai_router_image`・`whisper_service`・`rag_convert_run`・`llama-native-launcher`・管理画面・ai-worker の venv)・Ollama・realesrgan・Caddy (AI-Router の 1 サイトだけ)・ループバックの番 (nftables)・ユニット |
| 共有 | `setup/lib/` (ログ・AI サービスの一覧・並列のジョブ)・`setup/constants.json` (サーバーも読む)・`setup/bundle-container.sh` |
| GPU の判別 | `scripts/setup/gpu_probe.py` (コンテナの中で 1 回。`/etc/ai-router/gpu.json`)・`gpu_attach_plan.py` |
| native-stack | `native-stack.manifest.json` と `scripts/assets-dist.py`。束は**このリポジトリの Release** `native-stack-20261107` (RAG-System の `native-stack-20261018` と同じ 15 の束・同じ sha256) |
| Python のロック | `scripts/hashed-locks.py` と `apps/ai-worker/locks/`・`deploy/yt-dlp` (前の分け方で済) |
| 検査 | `scripts/check-shell.sh` (shellcheck)・`scripts/check-settings-example.py`・`scripts/check-pack-crates.sh`・`core/src/setup_script.rs` (16 件)・`router/src/setup_files.rs` (12 件)・`scripts/tests/test_assets_dist.py` |

持ってこなかったもの: ファイル共有・FUSE・SMB・Authentik・Collabora・Qdrant・Redis・SearXNG・Docker・RAG の DB・フロントのビルド・インデックスのワーカーと、`RAG_NODE_ROLE` の考え (このインストーラは常に AI-Router 専用)。

## 名前

`rag-` の接頭辞は RAG-System のものなので外した。コンテナ `ai-router` (dev は `ai-router-dev`)・ユニット `ai-router`・`ai-embedding`・`ai-whisper`・`ai-yomitoku`・`ai-face`・`ai-clip`・`ai-kokoro`・`ai-separator`・`ai-convert.socket`・`ai-loopback-guard`・設定 `/etc/ai-router/`・木 `/opt/ai-router`・状態 `/var/lib/ai-router-state/`・データ `/srv/ai-data` (既定)・利用者 `ai-service`・`ai-convert`・`ai-mcp`。コードが読む名前は、読む側を直した: `setup/constants.json` の値 (`rag-core` の `setup_constants` は使う項目だけに減らした)・`router/src/config.rs` の既定の設定の場所 (`/etc/ai-router/ai-router.toml`)・`core/src/converter_sandbox.rs` の「要る場所」 (`/opt/ai-router`・`/var/lib/ai-convert`)・`deploy/ai-services.json` のユニット名。環境変数の名前 (`RAG_DATA_DIR`・`RAG_NATIVE_*`・`WHISPER_CPP_*` など、コードが読むもの) は変えていない。

## コンテナの作り方

`docs/setup.md`。要点: `./ai-router-setup.sh` が LXD のコンテナ (`ubuntu:26.04`、GPU は CDI で渡す) を起こし、GPU を 1 回調べ、native-stack の束をこのリポジトリの Release から取り、設定とインストーラと git が追う木を送って、中で `bootstrap`・`workers` (並列のビルド) を流す。`--dev` はホストの木をマウントして `dev` の段で同じビルドを流す。1 台に本番 (`ai-router`・既定 28090) と dev (`ai-router-dev`・28190) を置いてもポートは重ならない。

## RAG-System との接続

AI-Router のセットアップが、短い範囲のトークン `rag-system` と `rag-index` を作り、コンテナの `/etc/ai-router/tokens/` (root の 0600) に置く。RAG-System へは `./ai-router-setup.sh tokens --env` で `AI_ROUTER_URL`・`AI_ROUTER_TOKEN`・`AI_ROUTER_WORKER_TOKEN` を渡す (標準出力へ。端末かファイルを利用者が選ぶ)。RAG-System のリポジトリには何も書いていない。`docs/connect-rag-system.md`。

## 確かめたこと (2026-11-07、dev の実機 `ai-router-dev`、ホストは Ubuntu・RTX 2060 12GB)

- ✅ `./ai-router-setup.sh --dev` が最後まで通り (1 回目は途中で止まり、直して流し直した。下)、全ユニットが active: `ai-router`・`ai-embedding`・`ai-whisper`・`ai-yomitoku`・`ai-face`・`ai-clip`・`ai-kokoro`・`ai-separator`・`ollama`・`caddy`・`ai-loopback-guard`。
- ✅ `/healthz` (`{"status":"ok","version":"0.2.0"}`)・`/v1/capabilities` (`rag-system` のトークン)。トークンなしは 401、公開のポートの `/admin/` と `/ui/` は 404、コンテナの中の 127.0.0.1 では `/ui/` が 200。
- ✅ 実の Ollama の `gemma4:e4b` で、チャット (`/v1/chat/completions`) とターン (`/v1/turns`、`turn_end` まで 65 の出来事) が往復した。
- ✅ GPU で (または CPU で。サービスごとのデバイスは各サービスの選び方による): 埋め込み (bge-m3、1024 次元)・読み上げ (Kokoro の WAV)・文字起こし (Whisper、読み上げた文がそのまま返る)・音源の分離 (ジョブ `separation`、`vocals.wav`)・高解像度化 (ジョブ `upscale`、Vulkan の realesrgan、2 倍の PNG)・Ollama は CUDA を見た。
- ✅ `apply-config`: 変えなければ何も再起動せず、`AI_WORKER_*` を変えると ai-worker の 5 ユニットだけが再起動する (router・whisper は動かない)。
- ✅ `cargo test --workspace --locked`: 1,040 件が通る (`rag-core` 186・router 325・`rag-core` の lib 488 ほか。うち、インストーラを読む試験は `setup_script` 17 件と `setup_files` 12 件)。`clippy -D warnings` は警告 0。負荷の中で 1 回、`job_api` の 1 件が落ちた (単独では通る。流し直しで全部通った)。shellcheck (`scripts/check-shell.sh`)、`scripts/tests`、`check-settings-example.py`、`check-pack-crates.sh`、`check-code-doc-refs.py`、`check-doc-links.py`、`ui-kit`・`chat-ui`・SDK の eslint・tsc・vitest、`ai-types`・管理画面・最小の例の tsc。
- 実機で見つかって直したもの: (1) 管理画面を置く手順が、ビルドの利用者が入れない `/root` から `find` を流して落ちた (`92-ai-router.sh`)。(2) `PHOTO_IMAGE_EMBEDDING_MODEL` が `a` (ai-worker.env) だけで `c` が無く、空の値が ai-clip に届いて画像の埋め込みが `null` だった。`ca` にし、`a`・`w`・`l` の行が `c` を持つことを見る試験 (`a_setting_for_an_env_file_is_sent_to_the_container`) を足した。直してから、CLIP の画像 (siglip2、768 次元) とテキストが返った。
- ✅ OCR (cuda)・顔 (空の画像で `faces: []`) の往復。

## 残り

[installer-remaining-2026-11-07.md](../plan/open/installer-remaining-2026-11-07.md): 本番の形 (`--dev` なし) の実機・arm64・RAG-System 側の切り替えのあとの往復・Docker の無い `run_code`。

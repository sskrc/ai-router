# BiRefNet (画像の背景を消す) を ai-worker のモード `birefnet` と `POST /v1/images/background-removal` として足した (2026-12-01)

利用者の依頼: 「AI-Router のコンテナの中にある AI 郡に BiRefNet を追加して、画像の背景を削除できるように。AI-Router にも新しいバックエンド/API/ドキュメントを追加する」。
方針: [birefnet-background-removal-2026-12-01.md](../plan/open/birefnet-background-removal-2026-12-01.md)。実測: [birefnet-onnx-probe-2026-12-01.md](../research/done/birefnet-onnx-probe-2026-12-01.md)。

## 変えたこと

| 何 | どこ |
| --- | --- |
| ai-worker の 6 つ目のモード `birefnet` (ポート 8607)。`GET /api/ai/background-removal` (モデルと `max_pixels`)・`POST /api/ai/remove-background` (multipart の `image` と `options` の `output`・`model`。答えは PNG)・状態・読み込み・下ろす。onnxruntime のセッションと画像のデコードは子のプロセス (`birefnet_engine.py`) が持ち、下ろす・アイドル・失敗・モデルの切り替えで子を止める。アリーナを縮める設定 (`enable_mem_pattern = False`・`kSameAsRequested`・実行ごとの shrinkage)。画素は 36,000,000 まで、EXIF の向きを直し、元の透明を保ち、出力は入力と同じ大きさ | `apps/ai-worker/birefnet_worker.py`・`birefnet_engine.py` (新)、`main.py` (`_birefnet_routes`)、`ai_worker_common.py` (ページキャッシュを捨てる置き場) |
| 重みの組 `birefnet`: general (Hugging Face `onnx-community/BiRefNet-ONNX` のコミット固定)・matting・lite (swin v1 tiny。作者の GitHub の Release `v1`)。sha256 で固定 | `apps/ai-worker/models.json` |
| 試験: 偽のエンジン (本物の子のプロセスとパイプ) で API・断り方・子の作り直し・下ろす、偽のセッションで切り抜きの処理 (前景・正規化・マスク・透明・EXIF・上限) | `apps/ai-worker/tests/test_birefnet_api.py`・`fake_birefnet_engine.py` (新) |
| 一覧に `birefnet` (系統 `background-removal`、runtime `ai-worker`、ユニット `ai-birefnet`、設定 `INSTALL_AI_BIREFNET`) | `deploy/ai-services.json` |
| `Family::BackgroundRemoval`・`ServiceKind::BackgroundRemoval` (`background-removal`、`ALL` は 16)・`BackgroundRemovalModel`・`CutOutput` | `contract/src/ai_services.rs`・`engine.rs` |
| エンジンのクライアント `AiService::background_removal`・`remove_background` (PNG の署名と Content-Type、160 MiB まで) | `core/src/ai_service_client/heavy.rs` |
| `POST /v1/images/background-removal` (`image`・`output`・`background_removal_model`・`model`・`priority`)。エンジンの `413`・`415` を `413 image_too_large`・`415 unreadable_image` に、ほかは `engine_rejected`・`upstream_error` | `router/src/background_removal.rs` (新)・`api.rs` |
| `GET /v1/engines` の `background-removal` (`models`・`outputs`・`max_pixels`)、行の選び方 (`Need::BackgroundRemovalModel`)、ベンチマーク (段なし) | `router/src/engine_info.rs`・`benchmark/measure.rs`、`router/client/src/engines.rs` (`BackgroundRemovalEngines`) |
| `ai-router-client` の `remove_background` | `router/client/src/services.rs` |
| セットアップ: `INSTALL_AI_BIREFNET` (既定は `INSTALL_AI_WORKER`)、重みを取る組、venv を作る条件、型 `app` のトークンの方針に `background-removal` | `setup/host/10-settings.sh`・`20-config.sh`、`setup/container/60-builds.sh`・`40-env-files.sh`、`setup/lib/ai-services.sh`、`ai-router-deploy.toml.example` |
| 管理画面: 種類 `birefnet` (分類「画像生成・加工」、アイコン `Eraser`)・系統の名前・手で保つ型 | `apps/ai-router-admin/src/`、`apps/ai-types/src/aiSettings.generated.ts` |
| 文書 | `docs/backends/birefnet.md` (新。`GET /admin/docs` にも)、`api/reference.md` (3.17 ほか)、`ai-router.md`、`backends/README.md`、`ai-service-protocols.md`、`ai-features.md`、`setup.md`、`connect-apps.md`、`api/README.md`・`glossary.md`・`admin-api.md`、`README.md` |

## 前提と、残したこと

- この系統を足す前に作ったトークンは、方針の `services` に `background-removal` が無いので `403 service_not_allowed`。移す道は書かない (セットアップが作る型 `app` のトークンは、セットアップのたびに方針を当て直すので入る。手で作ったトークンは管理画面で足す)。
- ワーカーの設定の行 (`a` の印) は増やしていない。装置は写真の AI と同じ `PHOTO_AI_DEVICE_POLICY`。行を増やすと RAG-System の写しの指紋 (`worker-settings-rows.txt`) が変わる。
- `background_removal_model` を名指した依頼で、どの行も巡回でそのモデルを言っていなければ、選んだ行のエンジンが `422 unsupported` で断り、呼び手には `422 engine_rejected`。

## RAG-System への影響 (次に crate の tarball を上げるとき)

- `ai-contract` の `Family` と `ServiceKind` に値が 1 つずつ増えた (`ServiceKind::ALL` は 16)。`_` 無しで全部挙げる `match` は、コンパイルが止まる。
- `ai-router-client` の `Engines` に欄 `background_removal` (`Option`、前のルーターの答えには無い) と、`remove_background`・`CutOutput` が増えた。

## 確かめたこと

- `cargo test --workspace` (足した試験: ルートの 4・ベンチマークの 1・contract の 1。既定の表・セットアップの一覧・型 `app` の方針の試験を直した)・`cargo clippy --workspace --all-targets` (警告なし)。
- ai-worker の試験は dev の venv で 179 件のうち、足した 13 件 (`test_birefnet_api.py`。前は 166 件) を含めて通った。落ちる 5 件 (`test_photo_services_api` と `test_ocr_worker_speedups` の画素の上限。Pillow の誤りの文が変わった) は、この変更の前から落ちる。
- 管理画面の `pnpm typecheck`・`pnpm lint`・`pnpm test` (193 件)。`python3 -m unittest discover -s scripts/tests` (34 件)。`scripts/check-doc-links.py`。
- 文書の最小の模擬サーバー (`docs/backends/birefnet.md`) を動かし、書いた curl のとおりに答えることを確かめた。
- shellcheck はこの機械に無く (取りに行くのは止められた)、手元では `bash -n` だけ。CI (f91b38a の run 46641798297) の「インストーラ (shellcheck・設定の書き出し)」「scripts と文書」「frontend (pnpm)」は通った。
- 同じ CI で落ちたもの: `backend (cargo)` は `cargo clippy` だけで、`llm-wire` (この変更は触っていない) の `Result<_, ()>` (新しい stable の clippy の lint)。`cargo test --workspace --lib` は通った。`ai-worker (unittest)` は手元と同じ前からの 5 件だけ (BiRefNet の試験は onnxruntime の無い CI でも通った)。管理画面の e2e (本物の ai_router) はサインインの段から広く落ちる。`audit` も落ちた。11-30 からの CI は、どれも数秒で全部のジョブが落ちていて (走っていない)、比べられる緑の回が無い。この変更との関わりは見ていない。

## 動いているものに入れたこと

2026-12-01 20:50〜20:56 JST に `./ai-router-setup.sh --dev` を流した (利用者に確かめた。dev の設定は `~/ai-router-2026-11-09-clean/ai-router-dev.toml` を写し、`INSTALL_AI_BIREFNET = true` を足した。git の外)。入れたのは、この記録と同じコミットの作業ツリー。

- セットアップが Rust (`ai_router`・`ai_router_image` ほか) と管理画面を作り直し、重みの組 `birefnet` (3 つ、sha256 を確かめた) を `/var/lib/ai-router-state/dev/ai-models/birefnet/` に取り、ユニット `ai-birefnet` を作って起こし、`ai-router` を再起動した。設定の型 `app` のトークン `rag-system` の方針に `background-removal` が入った (手で作ったトークンには入らない)。
- そのあと VRAM の測り方を直した (下) ので、`ai-birefnet` だけ再起動した (Rust は変えていない)。
- `curl -fsS http://127.0.0.1:8700/healthz` → `{"status":"ok","version":"0.9.0"}`。`ai-router`・`ai-birefnet` は `active`。`journalctl -u ai-router -u ai-birefnet` に error・panic なし。
- エンジンに直に (コンテナの 127.0.0.1:8607、root) 本物の写真 (venv の中の sklearn の `flower.jpg` 640×427、insightface の `t1.jpg` 1280×886) を送った: `rgba`・`mask` とも 200 の PNG で、大きさは入力と同じ。GPU (RTX 2060、`device: cuda`) で 2 枚目から 1.2〜1.3 秒、最初の 1 枚 11.2 秒、モデルを替えた 1 枚 6.2〜6.5 秒 (lite は 3.4 秒)。花の切り抜きを緑に重ねて見て、背景が抜けていることを確かめた。画像でないファイルは 415。`POST /api/ai/unload` のあと GPU にプロセスは残らない。
- 入れて分かって直したこと: モデルを替えると子のプロセスが新しくなり、サービスの間の仕組み (`VramMeter` はモデルが下りている要求でだけ測る) では測れず `vram_bytes` が `null` になった。子を起こすたびに `birefnet_worker._ask` が自分で測るようにし、試験 (`test_each_new_engine_is_measured_however_it_was_started`) を足した。直したあとは general・matting で 1,291,845,632、lite で 417,333,248。
- **ルーターを通した確かめはできていない**。dev の `router.db` には表がもうあるので、既定の表 (`birefnet` の行を含む) は使われず、`GET /v1/capabilities` の `background-removal` は `unavailable` (行 0)。行を足すための管理のトークンを作るのは、こちらでは止められた。管理画面で種類 `birefnet`・URL `http://127.0.0.1:8607`・グループ (ほかの ai-worker の行と同じ) の行を足せば、ルーターの道は試験 (`router/src/background_removal/tests.rs`) と同じに動くはず。確かめのために作ったトークン `check-birefnet-20261201` は取り消した。
- 試しの重みと出力 (`/var/tmp/birefnet-probe`・`/var/tmp/birefnet-out`・`/root/birefnet-check`) は消した。ホストのディスクは残り 6.2 GB。
- 2026-12-01 21:05 JST: 文書を直したあと (`GET /admin/docs` は文書を実行ファイルに埋め込む)、CLAUDE.md の手順で `ai_router`・`ai_router_image` を作り直し、`ai-router` を再起動した。`/healthz` は `{"status":"ok","version":"0.9.0"}`、journal に error・panic なし。
- ループバックの番: ビルド用の利用者 `ai-dev-build` から 8607 (と比べに 8606) へは繋がらない (root だけ)。
- CPU の道も、入れた重みで 1 度通した (6 コア、1280×886): general 17.8 秒・lite 9.1〜9.3 秒。

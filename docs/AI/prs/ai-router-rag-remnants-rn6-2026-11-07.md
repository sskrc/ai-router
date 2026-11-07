# RN6: 利用者・グループ・Python のプロジェクト・バイナリ・試験の名前 (2026-11-07)

方針: [ai-router-rag-remnants-2026-11-07.md](../plan/open/ai-router-rag-remnants-2026-11-07.md) の RN6・§1・RN13 の ⑨。

## 利用者・グループ・ユニット・nftables の表: 替えなかった (方針の前提が既に成り立っている)

方針は `rag-convert`・`rag-data`・`rag-ai`・`rag-native-*` を `ai-router-` 付きにするとしたが、インストーラ (`setup/`・`setup/constants.json`) の名前は、RAG-System の名前とは分かれた **`ai-` 接頭辞**になっている: 利用者 `ai-convert`・`ai-service`・`ai-mcp`、グループ `ai-convert-clients`、ユニット `ai-convert.socket`・`ai-whisper`・`ai-embedding`・`ai-loopback-guard` ほか、nftables の表 `owner-router`・`owner-whisper`・`owner-embedding`・`owner-ollama` (`owner-<名前>.nft`)。`CLAUDE.md` も「ユニット・設定・利用者の名前は `ai-` 接頭辞 (`rag-` は RAG-System のもの)」と書いている。理由 (同じ機械に RAG-System を入れても、同じ名前の利用者・置き場を分け合わない) は `ai-` で満たされている。`ai-router-` に替えるのは、ユニットの名前の長いもの (`ai-router-convert@.service` など) と、既に動いている環境の作り直しだけを増やすので、行わなかった。`rag-` から始まる利用者・グループ・ユニット・表は、チャットに移るもの (`rag-mcp`・`rag-code-sandbox`・`rag-yt-dlp`) のほかに残っていない。

## 何を変えたか

- Python のプロジェクト `rag-ai-worker` → `ai-router-worker` (`apps/ai-worker/pyproject.toml`)。`uv.lock` は CI と同じ版の uv (0.13.5。ai-worker の一覧の見出しの版) で `uv lock` を作り直した (パッケージの置き換えと、マーカー名 `extra-13-rag-ai-worker-*` → `extra-16-ai-router-worker-*` だけの差)。`scripts/hashed-locks.py export` で `apps/ai-worker/locks/{cpu,cu126,cuda}.txt` と `requirements-bootstrap.txt`・`requirements-test.txt` (`# via` の名前) を書き出し直した。`PROJECTS` は `apps/ai-worker` などのディレクトリで、プロジェクト名は持たないので、そのまま。
- バイナリ `rag_convert_run` → `ai_convert_run` (`core/src/bin/`・`convert_broker.rs` の試験が読むパス・`setup/container/60-builds.sh`・`95-units.sh` の `ExecStart`・`setup/host/10-settings.sh`・`docs/setup.md`)。ユニット `ai-convert@.service` と揃えた。
- 変換用の作業場所の名前の接頭辞 `rag-convert-` → `ai-convert-` (`converter.rs` が作り、起動時の掃除が `starts_with` で探す。両方を同時に替えた)。
- 注と試験の持ち主の名前 (RN13 の ⑨): `rag-index`・`rag-ai` → 注は `ai-service` (変換の仲介の相手はウィスパーのサービスの利用者だけ) に、`arbiter/models.rs` の試験の持ち主 `rag-index-worker` → `index-worker`。
- 試験・既定の名前: 作業用の一時ディレクトリの `rag-…` → `ai-router-…`、`.rag-dev` → `.ai-router-dev`、`rag-system-work` → `ai-router-work` (`scratch.rs`)、`data_dir.rs` の `$XDG_DATA_HOME/…` → `ai-router`、`rag-system-dev` → `ai-router-dev`、`rag-llama-embedding` → `ai-embedding` (ユニット名)、試験のトークン名 `"rag-system"` → `"app"` (`router/src/client_tests.rs`・`router/client/src/capabilities.rs`)、`/srv/rag-data`・`/mnt/rag` → `/srv/app-data`・`/mnt/app`、`ASYNC_TMUX_SESSION` の `rag-setup-` → `ai-router-setup-`、Python の `_rag_local`・`rag-separator-jobs`。
- `router/src/bin/ai_router_image.rs` の注の「RAG-System の `rag_parse`」を消した。

## 確かめたこと

- `cargo test --workspace --locked` 全部通過・clippy (`-D warnings`) 警告 0・`scripts/check-shell.sh` (shellcheck 0.11)・`python3 -m unittest discover -s scripts/tests`・`python3 -P scripts/check-settings-example.py`・`check-doc-links.py`・`check-code-doc-refs.py`・`check-pack-crates.sh` OK。
- `scripts/hashed-locks.py --uv <uv 0.13.5> check`: rc 0。ネットワークは使えた (`uv lock` は解決に成功した)。ホストの `uv` は 0.11.19 で `--emit-index-url` を持たず `export` が落ちるので、venv に `uv==0.13.5` を入れて `--uv` で渡した。`deploy/code-sandbox`・`deploy/yt-dlp` の一覧は、見出しの `uv 0.13.1` が 0.13.5 に変わるので、書き出した結果を戻した (チャットに移るもの。`check` は通る)。
- 実機 (dev) は触っていない。作り直しは RN11。

## RN7 (番人) のための数え

範囲: `apps/backend-rs` (`harness/`・`router/src/turns/` を除く)・`apps/ai-worker` (`locks/`・`uv.lock` を除く)・`setup`・`deploy`・`scripts`。`git grep -oF` の出現数 (RN4〜RN6 の後)。

| 語 | 出現 | 内訳 |
| --- | --- | --- |
| `RAG-System` | 48 (34 ファイル) | ほぼ全部が文・コメント (`router/src/*.rs` の「RAG-System の…」の説明、`Cargo.toml` の冒頭、`contract/`・`host-contract/` の注)。文書の整理は RN10 (文書) と、コメントの言い換え。コードの値は `core/src/settings.rs:719` の `instance_name` の既定 `"RAG-System"` (RN13 ①・`FS_INSTANCE_NAME`) のみ。`apps/ai-worker/tests/` の 5 件 (RAG-System の表の写しを突き合わせる試験の説明・`worker-settings-rows.txt` の注) は RN13 の「RAG-System と同じ中身を見る試験」。`deploy/yt-dlp/pyproject.toml` はチャット側 |
| `rag-system` | 5 | `source_scan.rs:22`・`scripts/pack-packages.sh:11` の `@rag-system/ai-types` 等 (RN8 のパッケージの scope)、`scripts/check-doc-links.py` の `imported-from-rag-system.txt` (記録の写しの一覧のファイル名。RN13 でなく名前を替えるなら記録側と同時) |
| `rag-` | 18 | チャットに移る: `rag-mcp`・`rag-code-sandbox` (`converter.rs:1898`・`router/src/config.rs` の 2 件・`deploy/code-sandbox/`・`deploy/yt-dlp/` の 8 件)。残り: `llm.rs:764` の文書名 `rag-score-threshold-2026-10-13.md` (RAG-System の記録の名前)、`scripts/check-doc-links.py` の 2 件・`source_scan.rs`・`pack-packages.sh` (上の `rag-system`・`@rag-system`) |
| `RAG_` | 15 | 全部 `RAG_MCP_USER`・`RAG_MCP_HOME` (チャットに移る。`setup/constants.json`・`setup/container/85-…`・`92-…`・`core/src/setup_constants.rs`・`setup_script.rs`)。G5 が替える |
| `rag_core` | 0 | |

そのほか、RN7 の語では捕まえられないもの (RN13): `FS_*`・`rag_index_worker` (`core/src/http.rs` の番人の一覧 `AI_SERVICE_FILES`・`logging.rs`)・`src/ai_chat/mcp.rs` の名簿。`docs/ai-features.md:192` の「rag-index」は文書 (RN10)。

## 残したこと

- 利用者・ユニットの `ai-router-` への改名 (上の理由で行わない)。
- チャットに移るもの (`rag-mcp`・`rag-code-sandbox`・`rag-yt-dlp`・`RAG_MCP_*`・`CONTAINER_LABEL`)。

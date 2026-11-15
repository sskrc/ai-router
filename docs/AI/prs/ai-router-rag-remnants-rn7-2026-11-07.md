# RN7: AI-Router のコード・設定・インストーラがアプリの名前を言わない番人

方針: [ai-router-rag-remnants-2026-11-07.md](../plan/done/ai-router-rag-remnants-2026-11-07.md) の §4 と RN7。RN6 の記録の「RN7 用の語の数え」から始めた。

## 番人

`apps/backend-rs/router/src/guards.rs` の `ai_router_says_nothing_of_the_app_that_calls_it`。ハーネスの `the_harness_says_nothing_of_the_app` と同じく、ファイルを集め、行を見て、当たりを並べて assert する。

- 語: `RAG-System`・`rag-system`・`rag-`・`RAG_`・`rag_core`。
- 範囲: `apps/backend-rs`・`apps/ai-worker`・`setup`・`deploy`・`scripts` と、根の `ai-router-setup.sh`・`ai-router-deploy.toml.example`。リポジトリの根は `CARGO_MANIFEST_DIR` から辿る。`docs/` は見ない。
- 範囲から外すもの (`LEFT_OUT`): `harness/`・`router/src/turns/`・`chat/` (A1・C0 でチャットへ)、`deploy/code-sandbox`・`deploy/yt-dlp` (G5)、`apps/ai-worker/locks`・`uv.lock`・`target`・`Cargo.lock` (生成物)。
- コメント・文字列・シェルのコメント・`#[cfg(test)]` の中も見る。番人自身のファイルだけ除く。
- 読んだファイルが 100 に満たなければ落ちる (範囲の取り違えを見張る)。

## 例外 (`ALLOWED`: ファイル, その語, 外れる時期)

| ファイル | 語 | 外れる時期 |
| --- | --- | --- |
| `core/src/setup_constants.rs`・`core/src/setup_script.rs`・`setup/constants.json`・`setup/container/85-users-and-storage.sh` | `RAG_MCP_USER`・`RAG_MCP_HOME` (チャットの MCP の利用者とホーム) | G5 (チャットのインストーラ) |
| `setup/container/92-ai-router.sh` | `RAG_MCP_HOME` | G5 |
| `core/src/converter.rs` | `rag-mcp` (MCP の子の名簿の注) | A1 |
| `router/src/config.rs` | `rag-code-sandbox` (コードの箱の画像の既定) | A1 |
| `core/src/source_scan.rs`・`scripts/pack-packages.sh` | `@rag-system/` (パッケージの scope) | RN8 |

`CONTAINER_LABEL` の `rag-system.run-code=1` は `router/src/turns/` の中なので範囲外。

## 言い換えたもの

- 文・コメントの `RAG-System` は、「呼び手のアプリ」「つなぐアプリ」「チャットを載せるアプリ」など、文の意味に合わせて言い換えた (`router/src/*.rs`・`Cargo.toml` の冒頭・`contract/`・`host-contract/`・`core/src/{arbiter/mod,convert_broker,converter_sandbox,http,logging,source_scan}.rs`・`router/client/Cargo.toml`・`scripts/check-pack-crates.sh`)。
- 値: `core/src/settings.rs` の `instance_name` の既定を `"AI-Router"` にした (RN13 ①)。この値を読む試験・例の設定・生成した型・利用者向け文書は無く、ほかに合わせるものは無かった。
- `core/src/llm.rs` の注の `rag-score-threshold-2026-10-13.md` (RAG-System の記録の名前) は、文書名の参照ごと外した。
- `scripts/check-doc-links.py` の `imported-from-rag-system.txt` は `docs/AI/imported-from-origin.txt` に改めた。参照していた `CLAUDE.md`・`docs/AI/README.md` も同じコミットで合わせた (`docs/AI/prs/` の過去の記録は、当時の名前のまま)。
- `apps/ai-worker/tests/`: RAG-System の設定の表の写し (`worker-settings-rows.txt`) と、その写しの指紋を RAG-System の試験と突き合わせる `test_worker_settings_rows_copy.py` があった。表の本体は今このリポジトリの `setup/host/10-settings.sh` にあり、a の行の既定値は写しと同じだった (説明の文だけが違った)。`table_env.py` が本体の表を直接読むようにして、写しと指紋の試験を消した。写しが無くなったので、ずれる相手がいない。削除の理由は 3 つ。(1) 表の本体はこのリポジトリの `setup/host/10-settings.sh` にある。(2) RAG-System 側に突き合わせの相手 (`test_worker_rows_copy.py`・`worker-settings-rows.txt` への参照) はもう無い (D2 段 5 で AI を消した)。(3) a の行 10 件の既定値は写しと全部同じで、違いは `PHOTO_IMAGE_EMBEDDING_MODEL` のフラグ表記 (写しは `a`、本体は `ca`) と説明の文だけ。方針の「写しとのずれの検査なら止まる」に当たるので親に聞き、**親が承認した** (`CLAUDE.md` の参照の 1 語の直しも)。

## 確かめたこと

- `cargo test --workspace --locked`: 全部通過 (router 326 件)。clippy `-D warnings`: 警告 0。
- わざと語を入れた: `scripts/check-shell.sh` に `RAG-System`・`apps/ai-worker/main.py` に `rag_core`・`setup/constants.json.tmp` に `rag-` を足すと、番人が 3 件を `ファイル:行` で並べて落ちた。戻した。
- `scripts/check-shell.sh` (shellcheck-py)・`python3 -m unittest discover -s scripts/tests`・`check-settings-example.py`・`check-doc-links.py`・`check-code-doc-refs.py`: 通過。
- `apps/ai-worker/tests`: `test_worker_settings.py` 7 件通過。`fastapi` の無いホストの Python では、`test_ai_services_list` など 6 つが import で落ちる (今回の変更の前からの環境の問題)。

## 残したこと

- 上の例外 (G5・A1・RN8 で外す)。
- RN13 の持ち越し (`FS_*`・`rag_index_worker`・`AI_SERVICE_FILES` など、語に当たらないもの)。

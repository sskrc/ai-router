# クレート rag-core を ai-router-core に改めた (RN2、2026-11-07)

方針は [ai-router-rag-remnants-2026-11-07.md](../plan/done/ai-router-rag-remnants-2026-11-07.md) の RN2。元の調査は [rag-system-remnants-2026-11-07.md](../research/open/rag-system-remnants-2026-11-07.md)。

## 何を変えたか

- `apps/backend-rs/core` のパッケージ名 `rag-core` を `ai-router-core` に、コードの `rag_core::` を `ai_router_core::` に替えた。`Cargo.toml` の依存 (`harness`・`router`)・`Cargo.lock`・`-p rag-core` を書いた `setup/container/60-builds.sh`・`router/client/src/guards.rs` の依存禁止の一覧・CI のコメント・`docs/ai-router.md`・`docs/AI_Chat.md`・コメントとスキーマ内の言及を同じ名前に揃えた (112 ファイル)。ディレクトリ名 `core/` は変えていない。
- RAG-System のリポジトリにある `rag-core` を指す 2 か所 (`CLAUDE.md`・`README.md` の「RAG-System の `rag-core` の写し」) は、機械的に替えたあとで元に戻した。
- `docs/AI/` の過去の記録は書き換えていない。`*.generated.ts` に crate 名は入っていないので、作り直しは要らなかった。

## どう確かめたか

- `cargo test --workspace --locked` 全部通過・`cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings` 警告 0
- `scripts/check-pack-crates.sh` OK・`scripts/check-shell.sh` OK・`python3 -m unittest discover -s scripts/tests` 16 件 OK・`check-doc-links.py` 0 broken・`check-code-doc-refs.py` OK
- `git grep -E 'rag-core|rag_core' -- . ':!docs/AI'` の残りは、上の RAG-System の別物を指す 2 行だけ

## 残したこと

- `RAG_*` の環境変数・`/etc/rag-system`・`rag-convert` などは RN4〜RN6

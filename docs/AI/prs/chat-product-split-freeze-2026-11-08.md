# turns 用のハーネスの凍結 (chat-product-split-2026-11-07.md §6 の 4・C2 の前提)

方針は [chat-product-split-2026-11-07.md](../plan/open/chat-product-split-2026-11-07.md) の §6 (分ける手順 4・実装で決めたこと (凍結))・§9 (A1)。

## 何を・なぜ

AI-Router の `router/src/turns` (RAG-System が S4 まで使うターン API) は、C0 から A1 まで `chat/apps/backend-rs/harness` を path で読んでいた (`router/Cargo.toml` の `ai-harness`。本体と dev-dependencies)。次の段 C2 は、ハーネスの口 (`ChatContext.llm_slots`・`row_choice`、`TurnSettings.ai_endpoints` ほか) を消してチャットサーバーの形に作り替える。そのままだと `router` の `turns` が組めなくなる。

そこで C2 より前に、`turns` が読むハーネスと host-contract を、HEAD (a14c801) の写しに固定した。方針 §6 の 4 (「`chat/` は凍らせ、`turns` を A1 まで動かすためだけに残す」) を、D1 を待たずに、AI-Router の側の写しとして先に行う形である。`chat/` の生きた側は、以後 C2・C2b・B1 などで自由に作り替える。

## 変えたもの

- `apps/backend-rs/router/turns-frozen/{harness,host-contract}` を新設 (`git archive HEAD` の写し、59 ファイルから下の削りを引いたもの)。パッケージ名 (`ai-harness`・`ai-host-contract`)・版・`edition`・`[lints] workspace = true` はそのまま。README に、何か・なぜ・A1 で消すこと・直さないこと・生きた側を書いた。
- 写しの `Cargo.toml` の path: harness の `ai-router-core`・`llm-wire` を `../../../core`・`../../../llm-wire` に、host-contract の `ai-contract` を `../../../contract` に。harness から host-contract は `../host-contract` のまま。`ts` 機能のコメントを、写しは何も書かない旨に直した。
- `router/Cargo.toml`: `ai-harness` (本体と dev-dependencies) の path を `turns-frozen/harness` に。コメントも直した。`ai-host-contract` は `router` が直接は読まない (harness 経由)。
- `Cargo.lock`: 2 行だけ増えた (写しが dev-dependencies に持つ `axum`・`bytes` が `ai-harness` の欄に入った)。パッケージの名前・版は動いていない (`git diff` で確かめた)。
- 番人 `router/src/guards.rs` の `ai_router_says_nothing_of_the_app_that_calls_it` の `LEFT_OUT` に `apps/backend-rs/router/turns-frozen` を足した (A1 で `turns` と一緒に消える。中にチャットの名前・RAG-System の語が残りうる)。
- `.github/workflows/ci.yml` の冒頭の説明 (router が harness を `chat/` から読む、という文) を直した。`CLAUDE.md`・`README.md` の説明に 1 行ずつ。方針 §6 に「実装で決めたこと (凍結)」、A1 の行に `router/turns-frozen/` を足した。

## Cargo の入れ子の扱い

`apps/backend-rs/Cargo.toml` の `members` は変えていない。workspace のディレクトリの中にある path 依存は自動で members になるので、写しの 2 つのパッケージは members である (`cargo test --workspace`・clippy がそのまま流す)。`[workspace] exclude` は要らない。`version`・`rust-version`・`[lints]` は ai-router の workspace を継ぐ (値は `chat/` の workspace と同じ 0.2.0・1.93・同じ 2 つの clippy 許可)。`chat/` のほうが `apps/backend-rs` の下にないので、2 つの workspace が衝突することはない。

## 写しの中で削った試験

写しは ai-router の木の中にあるので、`chat/` の木の形と `chat/apps/chat-types` を前提にする試験は成り立たない。生きた側に同じ試験があるので、写しからは削った。

| 削ったもの | 理由 |
| --- | --- |
| `harness/src/guards.rs` の `the_chat_reads_only_the_crates_it_is_allowed_of_ai_router` (と補助の `lexical`) | `chat/` の workspace・members・`chat/` から出る path を読む。生きた側の番人 |
| `host-contract/src/ts_tests.rs` (`the_frontend_types_are_generated_from_the_chat_host_answers`・`..._from_the_chat_jobs`) | `chat/apps/chat-types` に `chatApi.generated.ts`・`chatJobs.generated.ts` を書く・突き合わせる |
| `host-contract/src/contract.rs` の `the_frontend_types_are_generated_from_the_card` | 同じく `hostTools.generated.ts` |
| `host-contract/src/testing.rs` (`chat_types_dir`・`settle_generated` の再公開)、`lib.rs` の `mod testing`・`mod ts_tests` | 上の試験だけが使う。`router` は使わない |

`harness/src/guards.rs` の残り 8 本 (backend に頼らない・環境変数・static・converter・読み取りの上限・tracing・アプリの名を言わない など) は写しのまま通る。ts-rs の書き出しは写しからは書かない (生きた側が `chat/apps/chat-types` に書く)。`turns::wire` の試験が `apps/ai-types` に書くものは `router` のもので、変わらない (作業ツリーに差分なし)。

## 試験の件数

| | 前 | 後 |
| --- | --- | --- |
| ai-router の workspace | core 304・llm-wire 89・router 383・contract 13・client 9・image 7+7 | 同じ。加えて写しの harness 186 (+1 ignored)・host-contract 3 |
| chat の workspace (`--all-features`) | server 80・harness 187 (+1 ignored)・host-contract 6 | 変化なし (`chat/` は変えていない) |

## 番人

- `router/src/guards.rs` の `LEFT_OUT` に写しを足した (上)。
- `core/src/source_scan.rs` の `rust_sources` は `src`・`core/src`・`contract/src`・`llm-wire/src` だけを読むので、写しは読まない。`core/src/http.rs` の `BOUNDED_READ_FILES` は名指しのファイルだけで、写しを新しく読むことはない。
- `llm-wire` の番人 (`NOT_THESE` に `ai-harness`・`ai-host-contract`)・`ai-router-client` の番人は、`llm-wire`・`client` が写しに頼らないことを見るもので、写しが members になっても通る。
- チャットの番人 (`chat/apps/backend-rs/harness/src/guards.rs`・`chatWorkspaceBoundary.test.ts`) は `chat/` の側で、変えていない。

## scripts・CI

`scripts/pack-crates.sh` は host-contract の tarball を、これまでどおり生きた側 `chat/` から取る (写しは入らない)。`check-pack-crates.sh` は通る。`hashed-locks.py`・`setup/` は harness・host-contract のパスを見ない。CI の手順は変えていない (workspace 2 つの流しはそのまま)。

## 確かめ

- `cd apps/backend-rs && cargo test --workspace --locked`: 全部通る (件数は上)。`router` の `turns` の試験 (ターン API の経路) も前と同じく通る。
- `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0。
- `scripts/check-pack-crates.sh`: OK。
- `cd chat/apps/backend-rs && cargo test --workspace --locked --all-features`: server 80・harness 187・host-contract 6、全部通る。
- 凍結の目的の確認: HEAD の clean な写しの scratchpad の木に、この変更を重ねて、`chat/apps/backend-rs/harness/src/loop_context.rs` の `ChatContext` の欄 `llm_slots` を消した。`chat/` の側の `cargo check -p ai-harness` は落ち (7 件)、ai-router の側の `cargo check --workspace --locked --all-targets` は**通った**。リポジトリの `chat/` は触っていない。
- `python3 -P scripts/check-doc-links.py`・`check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests`・`scripts/check-shell.sh`: 下の「検査」。

## A1 で消すもの

`router/src/turns` と一緒に、`router/turns-frozen/` (写し 2 つと README)・`router/Cargo.toml` の `ai-harness` の 2 行・`router/src/guards.rs` の `LEFT_OUT` の写しの行・`Cargo.lock` の写しの欄。写しは A1 まで直さない。

## 残したこと

- `chat/` の側の凍結 (D1 の後、手順 4) は、リポジトリを分けるときの残りの扱いで、これとは別。
- C2a は、この写しを前提に `chat/` のハーネスを自由に作り替えてよい。`router` の `turns` を変える必要が出たら、写しではなく A1 の前倒しを検討する。

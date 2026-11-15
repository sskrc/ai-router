# `chat/` の木を作り、ハーネス・呼び手の取り決め・画面の部品・SDK・例・像を集めた (段 C0、2026-11-07)

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §6 (木の形・分ける手順の 1) と C0。元の調査は [harness-placement-2026-11-07.md](../research/done/harness-placement-2026-11-07.md)。RAG-System から AI-Router を分けたときの手順は [repo-split-2026-11-02.md](repo-split-2026-11-02.md)、先に済んだ段は [chat-product-split-l1-2026-11-07.md](chat-product-split-l1-2026-11-07.md) (`llm-wire`)・[chat-product-split-r-2026-11-07.md](chat-product-split-r-2026-11-07.md)・[ai-router-rag-remnants-rn9-2026-11-07.md](ai-router-rag-remnants-rn9-2026-11-07.md) (ui-kit を `vendor/` の tarball から `file:` で読む形)・RN7 の番人 (`router/src/guards.rs`)。

`chat/` は、別のリポジトリ `sskrc/ai-chat` の根に当たる。D1 で `git filter-repo` により `chat/` を根にして移すので、`chat/apps/…`・`chat/deploy/…` の形にした。この段では、動きは変えず、置き場と、2 つの workspace の境目と、番人だけを入れた。

## 何を移したか (どれも普通の `mv`)

| 前 | 後 |
| --- | --- |
| `apps/backend-rs/harness` (`ai-harness`) | `chat/apps/backend-rs/harness` |
| `apps/backend-rs/host-contract` (`ai-host-contract`) | `chat/apps/backend-rs/host-contract` |
| `apps/chat-ui` (`@rag-system/chat-ui`) | `chat/apps/chat-ui` |
| `apps/ai-router-sdk-ts` (`@rag-system/ai-router-sdk`) | `chat/apps/chat-sdk-ts` (ディレクトリ名だけ。パッケージ名は P1・P2 が替える) |
| `apps/example-minimal-chat` | `chat/apps/example-minimal-chat` |
| `deploy/code-sandbox` | `chat/deploy/code-sandbox` |
| `deploy/yt-dlp` | `chat/deploy/yt-dlp` |

動かさなかったもの: `apps/ai-types` (P1)・`apps/e2e-kit` (P4)・`router/src/turns` (C1 が写し、A1 で消す)・`apps/ai-router-admin`・`apps/backend-rs/{core,router,contract,llm-wire}`。移した 7 つのうち、node_modules と dist は、移すと相対のリンクが切れるので消し、`chat/` で入れ直した。

## Cargo の workspace の解き方

```
apps/backend-rs/Cargo.toml          ai-router の workspace   members = core, contract, llm-wire, router, router/client
chat/apps/backend-rs/Cargo.toml     チャットの workspace      members = harness, host-contract   (自分の Cargo.lock・.cargo/audit.toml)
```

- **2 つの根は交わらない。** cargo は、パッケージを「その親ディレクトリを上へたどって最初に見つかる `[workspace]`」に属させる。`chat/` は `apps/backend-rs` の下にないので、harness と host-contract は ai-router の workspace に数えられない。`exclude` は要らなかった。`workspace = true` の継承 (`version`・`rust-version`・`lints`) は、各クレートが属する側の根から効く。チャットの根に、ai-router の根と同じ `[workspace.package]` (版 0.2.0・rust-version 1.93)・`[workspace.lints.clippy]` の 2 つ・`[profile.release]` を写した。`rust-toolchain` のファイルは、元から無い。
- **harness (チャットの側) → ai-router の側。** `ai-router-core`・`llm-wire`・(host-contract の) `ai-contract` を、`../../../../apps/backend-rs/…` の path 依存で読む。path 依存の先が別の workspace の根の下でも、cargo は先の根を見つけて、先のクレートの継承をその根から解く。
- **ai-router の側 (`router`) → harness。** `ai-harness = { path = "../../../chat/apps/backend-rs/harness" }` (本体と dev-dependencies の 2 か所)。A1 で `turns` と一緒に消える。
- **`Cargo.lock` は 2 つに分かれた。** 元の lock を両方に置いてから、`cargo metadata` でそれぞれの根が要るものだけに切り詰めさせた。**版は動いていない** (元の 314 パッケージの (名前・版・取得元) に対し、ai-router の側は同じ 314、チャットの側は 274 で、どちらにも元に無いものは 1 つも無い)。ai-router の lock から消えたのは、harness の dev-dependencies だけが引いていた `axum`・`bytes` の 2 行。
- **`--all-features`。** host-contract の型の書き出しの試験 (`the_frontend_types…`) は feature `ts` の下にある。前は ai-router の workspace で `router` が harness を `features = ["test-support", "ts"]` で読むので、feature の統一で自然に流れていた。チャットの workspace では、`cargo test --workspace --locked --all-features` で流す (README・`chat/README.md`・CI に書いた)。付けないと host-contract は 2 件しか流れない。
- **host-contract の書き出し先。** `hostTools.generated.ts` を書く試験の相対パスを `../../ai-types/…` から `../../../../apps/ai-types/…` に替えた (生成物の 1 行目の「Made from」と、書き出しの案内も合わせた)。ai-types は P1 までここにある。
- **`scripts/pack-crates.sh`。** Release の crate の tarball は、これまでどおり `ai-router/apps/backend-rs/host-contract/` に host-contract を置く (RAG-System の v0.2.0 の読み方を変えない。S2 が替える)。元を `chat/apps/backend-rs/host-contract` から取り、`ai-contract` への path を `../contract` に書き替える。`scripts/check-pack-crates.sh` は通る (別の workspace の下で 4 つの crate を組み、tarball の中で `llm-wire` の 83 件が通る)。

## pnpm の workspace の解き方

- `chat/pnpm-workspace.yaml` (`packages: apps/*`)・`chat/package.json` (`packageManager` は直下と同じ pnpm 10.30.1 の sha512)・`chat/pnpm-lock.yaml`・`chat/.npmrc` (直下の写し)。直下の `pnpm-workspace.yaml` は `apps/*` のまま、`apps/chat-ui` などが無くなっただけ。
- **ui-kit は今どおり。** パッケージは `"@sskrc/ui-kit": "0.2.0"` と版で書き、`chat/package.json` の `pnpm.overrides` が `file:../vendor/ui-kit/sskrc-ui-kit-0.2.0.tgz` (ai-router の `vendor/` の tarball) を名指す。`scripts/vendor-packages.py` は、直下と `chat/` の 2 つの根の overrides と、2 つの `apps/*` の版を、`ui-kit-assets.manifest.json` の表と突き合わせる形にした (D1 で `file:vendor/…` に替わる)。
- **`@sskrc/ai-router-types` は `link:`。** chat-ui と SDK は、前は `workspace:*` だったのを、ui-kit と同じ「版で書いて、根の overrides が物を決める」形に替えた (`"0.2.0"`、overrides は `link:../apps/ai-types`)。`workspace:*` は `pnpm pack` が版に書き換えるので、**配る tarball の `package.json` は前と同じ** (`@sskrc/ai-router-types: 0.2.0`・`@sskrc/ui-kit: 0.2.0` を見た)。`link:` なので、ai-types を書き出し直すと、すぐ chat-ui に見える (`file:` だと入れ直しが要る)。P1 までの暫定で、分けたリポジトリでは Release の tarball の `file:` になる。
- 2 つの lock の版も動いていない (パッケージの版の集合は元の lock に含まれ、新しいのは ui-kit の `file:../vendor/…` の行だけ)。
- `apps/ai-router-admin` は chat-ui・SDK を読んでいない (依存にも import にも無い)。切る案は要らない。管理画面と `apps/ai-types` は、直下の workspace だけで入って、通る。
- chat-ui のパッケージ単独の確かめ用の `sourceGraph.ts` が ai-types の場所を `../../../ai-types/` で引いていたのを、`chat/` から見た位置 (`../../../../../apps/ai-types/`) に替えた。

## 番人 (`chat/` が `apps/` から読んでよいもの)

読んでよいのは `ai-contract`・`ai-router-client`・`llm-wire`・`ui-kit` だけ。**今は harness が `ai-router-core` と ai-types (TypeScript) を読んでいるので、一時の例外として、外れる段つきで一覧に入れた。** 一覧の項目は、使われなくなると試験が落ちる (外す段が、その項目も消す)。

| 側 | 試験 | 例外 | 外れる段 |
| --- | --- | --- | --- |
| Rust | `harness/src/guards.rs` の `the_chat_reads_only_the_crates_it_is_allowed_of_ai_router` (チャットの workspace の全メンバーの `Cargo.toml` の `path` と、ソースの `CARGO_MANIFEST_DIR` からの相対の `.join("../…")` を読む。メンバーが読めなければ落ちる) | `apps/backend-rs/core` (`ai-router-core`: ループの基盤と行の順番待ち) | C2 (順番待ち・行) と B1 (基盤を `base` に写す) |
| Rust | 同上 | `apps/ai-types/src/hostTools.generated.ts` (host-contract の型の書き出し先) | P1 |
| 画面 | `chat-ui` の `src/__tests__/chatWorkspaceBoundary.test.ts` (3 つのパッケージの `package.json`・`chat/package.json` の overrides・`.ts`/`.mjs` の相対 import を読む。パッケージが 1 つ欠けても落ちる) | `@sskrc/ai-router-types` を `link:../apps/ai-types` で | P1 |
| 画面 | 同上 | `apps/e2e-kit/chrome.mjs` (chat-ui の `examples/check.mjs` と例の `check/check.mjs` が読む) | P4 |

恒久で読んでよいもの (`ai-contract`・`ai-router-client`・`llm-wire`・`@sskrc/ui-kit`) は例外ではなく、一覧に外れる段が無い。`chat-ui` の既存の `packageBoundary.test.ts` (`@sskrc/` は ui-kit と ai-types だけ・`src/` の外を import しない) は、そのまま通る。

## パスを持つ番人と読む側

- RN7 の `router/src/guards.rs`: ROOTS (`apps/backend-rs`・`apps/ai-worker`・`setup`・`deploy`・`scripts`…) に `chat/` が無いので、チャットの名前は見られない (そのため通る)。`LEFT_OUT` から、無くなったパス (`apps/backend-rs/harness`・`apps/backend-rs/chat`・`deploy/code-sandbox`・`deploy/yt-dlp`) を消し、`chat/` の 3 つのパスが在ることを assert する形にした。
- `core/src/source_scan.rs`・`core/src/http.rs` の `BOUNDED_READ_FILES`: もともと harness・host-contract を読んでいない (`src`・`core/src`・`contract/src`・`llm-wire/src`)。直すものは無かった。
- chat-ui の 2 つの試験 (`cardPreview.test.ts`・`simulationHtml.test.ts`) は、harness の Rust (`mcp.rs`・`simulation.rs`) を ai-types の `routerSource` (ai-router の `apps/backend-rs` の下) で読んでいた。harness が動いたので落ちたため、`chat-ui/src/__tests__/chatSource.ts` (`chat/apps/backend-rs` の下を読む。無い・空なら落ちる) に替えた。
- `scripts/hashed-locks.py` の `PROJECTS` を `chat/deploy/…` に。`export` で一覧を作り直した (1・2 行目の入力のパスと uv の版が変わっただけ)。`scripts/audit-deps.sh`・`scripts/pack-packages.sh` (chat-ui と SDK は `chat/apps/…` から、ai-types は `apps/ai-types` から)・`scripts/pack-crates.sh`・`.github/workflows/ci.yml` (チャットの workspace の test・clippy・audit と、`chat/` の pnpm の install・各パッケージの確かめ)・`setup/container/10-packages.sh` (yt-dlp の一覧と venv の場所を `/opt/ai-router/chat/deploy/yt-dlp` に。ペイロードは `git ls-files` なので `chat/` も入る)・`README.md`・`docs/` の利用者向けのパス・`CLAUDE.md` を合わせた。`docs/AI/` の過去の記録は書き換えていない。
- `chat/README.md` を置いた (何か・D1 で分けること・木の形・読んでよいもの)。`chat/CLAUDE.md` は D1 で置く。

## 試験の件数 (前 → 後)

| クレート | 前 | 後 |
| --- | --- | --- |
| core | 304 | 304 |
| llm-wire | 83 | 83 |
| router | 341 | 341 |
| contract | 14 | 14 |
| ai-router-client | 9 | 9 |
| image (`ai_router_image` 7 + `tests/image_helper` 7) | 7 + 7 | 7 + 7 |
| harness (チャットの workspace) | 186 | 187 (番人を 1 つ足した) |
| host-contract (チャットの workspace、`--all-features`) | 4 | 4 |
| chat-ui (vitest) | 310 | 314 (`chatWorkspaceBoundary.test.ts` の 4 件) |

ai-router の workspace は合計 765、チャットの workspace は 191 で、合わせて 956 (前は ai-router の 1 つの workspace で 955)。減ったものは無い (Rust の番人 1 件と chat-ui の 4 件が増えた)。

## どう確かめたか

- `apps/backend-rs`: `cargo test --workspace --locked` (上の件数。失敗 0)・`cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings` (警告 0)。
- `chat/apps/backend-rs`: `cargo test --workspace --locked --all-features`・`cargo clippy --workspace --all-targets --all-features --no-deps --locked -- -D warnings` (警告 0)。
- `scripts/check-pack-crates.sh` (OK)・`scripts/pack-packages.sh` (画面の 3 つの tarball と crate の tarball。`package.json` の中身と、tarball の host-contract の `path = "../contract"` を見た)。
- `chat/`: `corepack pnpm install --frozen-lockfile`・chat-ui・SDK・例の ESLint と tsc・chat-ui の vitest (43 ファイル 314 件)・SDK の vitest (71 件)・SDK の build・chat-ui の `build`・`build:bundle`・chat-ui の `check:example` (8 件通る)・例の `check:example` (15 件通る。後述)。直下: `install --frozen-lockfile`・管理画面の ESLint・tsc・vitest (47 件)・build・`apps/ai-types` の tsc。
- `python3 -P scripts/hashed-locks.py check` (uv 0.13.5 を scratchpad の venv に入れて `--uv`)・`python3 -m unittest discover -s scripts/tests` (21 件)・`scripts/check-shell.sh` (shellcheck 0.11)・`scripts/check-doc-links.py`・`scripts/check-code-doc-refs.py`・`scripts/vendor-packages.py check`・`scripts/assets-dist.py verify ui-kit-assets.manifest.json`。`bash -n setup/container/10-packages.sh`。
- 旧パスの空ディレクトリは無い (`apps/`・`deploy/`・`apps/backend-rs/` を見た)。

## 残したこと・気づいたこと

- **実機の dev の作り直しはしていない** (後の段)。インストーラが引くパスは `setup/container/10-packages.sh` の yt-dlp だけで、直した。
- `cargo audit`・`pnpm audit`・`pip-audit` は流していない (ネットワークが要る。CI に、チャットの workspace の分を足した)。
- **このホストの Node (22.22.1) は TypeScript の型の読み飛ばしが無い (`ERR_NO_TYPESCRIPT`)**。例の `check:example` は、例のサーバー (`node src/server.ts`) を起こすので、そのままでは落ちる (この変更とは関係が無い)。scratchpad に `typescript` の `transpileModule` で `.ts` を読む小さな loader (`--import`) を置いて 15 件を通した。型を読み飛ばせる Node (CI の Node 22 の最新) では要らない。
- `scripts/assets-dist.py verify native-stack.manifest.json` は、このホストにキャッシュが無いので NG (この変更とは関係が無い)。
- 例の `check:example` は、ルーターの実行ファイルを `apps/backend-rs/target/…` (ai-router の木。`chat/` の 1 つ上) から探す。D1 のあと (チャットのリポジトリ単独) は、`AI_ROUTER_BIN` で渡すか、AI-Router の Release の実行ファイルを使う形に替える (I1・D1 の範囲)。
- ai-types の `link:` と `e2e-kit` の相対 import は、一時の例外 (P1・P4)。host-contract が ai-types へ書き出す先も P1 まで `apps/ai-types`。
- 次の段: C1 (`chat/apps/backend-rs/server`)・P1・P4。C2・B1 で `ai-router-core` の例外が外れたら、番人の一覧からそれを消す (消さないと試験が落ちる)。

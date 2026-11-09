# Release `v0.3.0` を切った: AI-Router の crate 3 つと AI-Router の型だけを載せる (2026-11-09)

方針: [chat-product-split-2026-11-07.md](../plan/open/chat-product-split-2026-11-07.md) の §6 の「配布」の表と D1・S2、[ai-router-rag-remnants-2026-11-07.md](../plan/open/ai-router-rag-remnants-2026-11-07.md) の RN12。前の Release の作り方は [repo-split-2026-11-02.md](repo-split-2026-11-02.md) と `v0.2.0` の本文。先に済んだ段は [chat-product-split-c0-2026-11-07.md](chat-product-split-c0-2026-11-07.md) (`chat/` の木と、crate の tarball の host-contract の置き場)・[chat-product-split-p-2026-11-08.md](chat-product-split-p-2026-11-08.md) (型を持ち主で分けた)・[chat-product-split-l2a-2026-11-08.md](chat-product-split-l2a-2026-11-08.md) (`llm-wire` の版は次の Release で決める。レビューは 0.3.0 を勧めた)・[ai-router-rag-remnants-rn9-2026-11-07.md](ai-router-rag-remnants-rn9-2026-11-07.md) (ui-kit を `sskrc/ui-kit` へ)。

利用者の許可 (2026-11-09、親のエージェントを通して): このリポジトリのタグ `v0.3.0` を打つこと・GitHub Release `v0.3.0` を作ること・資産を載せること。ほかのリポジトリのタグと Release、既にあるタグと Release には触れていない。

## 何を載せたか

| 資産 | 中身 | 作る道具 |
| --- | --- | --- |
| `ai-router-crates-v0.3.0.tar.gz` (156,319 バイト) | `ai-contract`・`ai-router-client`・`llm-wire` (版 0.3.0) と `deploy/ai-services.json`。展開すると `ai-router/apps/backend-rs/{contract,router/client,llm-wire}` と `ai-router/deploy/ai-services.json`。`ai-router/apps/backend-rs/Cargo.toml` が独自の workspace の根、`Cargo.lock` はこのタグの版を 3 つが要るもの (163 パッケージ) に絞ったもの | `scripts/pack-crates.sh` |
| `sskrc-ai-router-types-0.3.0.tgz` (12,071 バイト) | `@sskrc/ai-router-types` 0.3.0 (`apps/ai-types`)。`aiSettings`・`arbiter`・`userJobs` と、A1 まで残る AI-Router のターン API の凍った写し (`turn`・`chatTools`・`hostTools`)、AI-Router の木の中の試験の道具 `testing/routerSource` | `scripts/pack-packages.sh` |
| `SHA256SUMS` (195 バイト) | 上の 2 つの sha256 | 同上 |

| 資産 | sha256 |
| --- | --- |
| `ai-router-crates-v0.3.0.tar.gz` | `cc8f8653b730103dc8e83970066b386d1af70b4c1704bd6c0d4e205f99aaaac1` |
| `sskrc-ai-router-types-0.3.0.tgz` | `b36ccc00a3de58a5d55f436674dcd050c2d9d4bfb746f4ec217ea79ec419e3b6` (pnpm のロックの integrity は `sha512-OHoettjAJ/LDqZq48SBZ6SSfT5lFJaMeudTxUpyln3jCrioDWikHfldU1eIgVofVgUs12TnWVnMtKXa8QXBY9Q==`) |
| `SHA256SUMS` | `ca8ce1b0a5850d5792ec130844128cd4280ecef35e1e6eddf004cb0e47f88c07` |

2 回続けて作って、同じバイトになることを見た (`SHA256SUMS` が同じ)。

## 載せなかったものと理由

- **`ai-host-contract` (crate)。** C0 の記録は「crate の tarball は、これまでどおり `ai-router/apps/backend-rs/host-contract/` に host-contract を置く (RAG-System の v0.2.0 の読み方を変えない。S2 が替える)」と決めていた。これは、RAG-System が `v0.2.0` を読んでいる間の読み方を変えない、という決めで、`v0.2.0` の資産はそのまま残るので守られる。次の Release を誰が取るかで見ると、載せる理由が無い:
  - RAG-System が次に AI-Router の Release を取るのは S2 で、S2 は D1 (ai-chat の Release) の後に、`ai-host-contract` を ai-chat の Release から取る (方針の「配布」の表と S2 の行)。
  - ai-chat (D1) は、`host-contract` を自分の木から組む。AI-Router の tarball に同じ名前の crate があると、同じ crate の出どころが 2 つになり、版と中身がずれうる。
  - `chat/` の `host-contract` は、`chat/` の workspace の版 (0.2.0) を持つチャットの crate で、`pack-crates.sh` が AI-Router の版を書き込むのは持ち主が違う。
  - そこで `v0.3.0` には入れない。`v0.2.0` が host-contract を持つ最後の Release になる。
- **`@sskrc/chat-ui`・`@sskrc/chat-types`・`@sskrc/chat-sdk`** (前の `rag-system-chat-ui`・`rag-system-ai-router-sdk`)。`chat/` の部品で、D1 で ai-chat に移り、ai-chat の Release が配る (方針の「配布」の表)。
- **`@sskrc/ui-kit`** (前の `rag-system-ui-kit`)。RN9 で `sskrc/ui-kit` に分けた (`v0.1.0` の `sskrc-ui-kit-0.2.0.tgz`)。

## 版

- crate: `apps/backend-rs/Cargo.toml` の `workspace.package.version` を 0.2.0 → **0.3.0**。`Cargo.lock` は workspace の 7 つ (`ai-contract`・`ai-router-client`・`llm-wire`・`ai-router`・`ai-router-core` と、凍った写しの `ai-harness`・`ai-host-contract`) の版だけが動いた。`llm-wire` は、どの Release にも入ったことが無く、`v0.3.0` が最初。
- `chat/apps/backend-rs/Cargo.lock`: `chat/` の crate が path 依存で読む `ai-contract`・`ai-router-client`・`llm-wire` の 3 行の版だけが動いた (`--locked` で流すため)。`chat/` の workspace の版 (0.2.0) は動かしていない。チャットの crate の版は ai-chat の Release (D1) が決める。
- パッケージ: `apps/ai-types/package.json` の `version` を 0.2.0 → **0.3.0** (中身が `v0.2.0` の `@rag-system/ai-types` 0.2.0 と違う。`aiApi` が無い・名前が違う)。`pnpm-lock.yaml` は動かない (workspace の中は `workspace:*` で、版を持たない)。チャットの側は P2 から `@sskrc/ai-router-types` を読まない。
- タグと版を同じ数にした (`v0.3.0` に 0.3.0)。

## 変えたこと

- `scripts/pack-crates.sh`: 載せる crate を 3 つにした (`chat/` から取る道と、host-contract の path の書き替えを消した)。冒頭の注に、チャットの crate は ai-chat が配ることと、この記録の名前。
- `scripts/check-pack-crates.sh`: 取る側の見本から `ai-host-contract` を外し、**tarball の `Cargo.toml` が根と 3 つだけであること**を見る行を足した (チャットの crate が戻ると落ちる。host-contract を置いた木で落ちることを確かめた)。
- `scripts/pack-packages.sh`: パッケージは `apps/ai-types` だけ。`chat/` の 3 つを外した。冒頭の注に、空の出し先で流すこと (`SHA256SUMS` は出し先の tarball を全部数える)。
- 文書: `README.md` の「呼び手のアプリが取るもの」・`docs/ai-router.md` の「Release の crate」(host-contract の行を外し、ai-chat が配ることを書いた)・`chat/README.md` の 1 文・`chat/apps/backend-rs/Cargo.toml` の版の注・`apps/backend-rs/router/turns-frozen/README.md` の「してはいけないこと」の 1 行。

## 確かめたこと (タグを打つ前)

- `apps/backend-rs`: `cargo test --workspace --locked --no-fail-fast` 1,065 件が通る (失敗 0、ignore 1: contract 13・ai-router-client 12・llm-wire 103・ai-router-core 316・ai-router 418・image 7+7・凍った写しの harness 186 と host-contract 3)。`cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings` 警告 0。
- `chat/apps/backend-rs`: `cargo check --workspace --all-targets --all-features --locked` (ロックの 3 行の版を替えたので)。
- `scripts/check-pack-crates.sh`: OK (別の workspace の下で 3 つの crate を path で組み、tarball の workspace の中で `llm-wire` の 103 件が通る)。
- `corepack pnpm install --frozen-lockfile` (直下)・`apps/ai-types` の `tsc`・`scripts/pack-packages.sh` (exports の指す先が tarball にあることを見る検査が通る)。
- `scripts/check-shell.sh` (shellcheck 0.11)・`python3 -m unittest discover -s scripts/tests` (24 件)・`python3 -P scripts/vendor-packages.py check`・`check-doc-links.py`・`check-code-doc-refs.py`。

Release を作った後の確かめは、下の「Release」に書く。

## Release

| 項目 | 値 |
| --- | --- |
| URL | <https://github.com/sskrc/ai-router/releases/tag/v0.3.0> |
| タグ | `v0.3.0` (注釈つき。タグのオブジェクト `e18fff1`、コミット `e969ffa5bbe4531cb160f382e45be608572da8f7`。版上げと資産の作り方の替えのコミットで、打ったときは `main` の HEAD・`origin/main` と同じで、作業ツリーはきれいだった) |
| 題 | `v0.3.0 — AI-Router の crate と型 (チャットは ai-chat へ)` |
| 資産 | 上の表の 3 つ (大きさと sha256 も上のとおり) |

作り方:

1. タグのコミットを `git archive` で空のディレクトリに出し、`vendor/ui-kit/` に ui-kit の tarball を写して `corepack pnpm install --frozen-lockfile --offline`、`scripts/pack-packages.sh <空のディレクトリ>`。作業ツリーで 2 回作ったものと同じ `SHA256SUMS` になった。
2. 別の場所に crate の tarball を展開し、外の workspace の見本 (3 つを path で読み、`ai_contract::call::ToolCall`・`ServiceKind::Search`・`ai_router_client::extensions::PRIORITY`・`llm_wire::llm::OllamaWindow` を使う) で `cargo check`、tarball の中の workspace で `cargo check --workspace --all-targets --locked`。どちらも通る。
3. `git tag -a v0.3.0` → `git push origin v0.3.0` → `gh release create v0.3.0 --verify-tag --title … --notes-file …` (本文は `v0.2.0` の流儀: 何の版か・コミット・資産・取り方・外したもの・壊れるもの)。
4. `gh release view v0.3.0` で、資産が 3 つ・名前・大きさ (156,319・12,071・195) を見た。`gh release download v0.3.0` で別の場所に落とし、`sha256sum -c SHA256SUMS` が OK、作ったものと `cmp` で同じバイト。落とした型の tarball の `exports` の 7 行が、どれも tarball の中にある。

`gh release create` は、この Release を「Latest」にした (前は `native-stack-20261107`)。`scripts/assets-dist.py` は manifest の `release_tag` で Release を名指し、「Latest」を読まないので、native-stack の取り方は変わらない。

## 取る側の取り方

- **RAG-System (S2・RN12)**: 資産の表 (`ai-router-assets.manifest.json`) の `release_tag` を `v0.3.0` にし、`bundles` を `ai-router-crates-v0.3.0.tar.gz`、`files` を `sskrc-ai-router-types-0.3.0.tgz` の 1 行にする (`rag-system-ui-kit`・`rag-system-chat-ui` の行は消え、ui-kit は `sskrc/ui-kit`、chat-ui・chat-types・host-contract は ai-chat の Release から)。Cargo は今と同じ `vendor/ai-router-crates/ai-router/apps/backend-rs/{contract,router/client}` (`llm-wire` を使うなら `llm-wire`)。`package.json` は `"@sskrc/ai-router-types": "0.3.0"` と版で書き、`pnpm.overrides` に `file:vendor/ai-router-packages/sskrc-ai-router-types-0.3.0.tgz`。`scripts/ai-router-packages.py` の名前の読み (`rag-system-(.+)-版.tgz`) は `sskrc-` を読まない (RN9 の記録に同じ注)。
- **ai-chat (D1)**: `chat/` が path で読む `ai-contract`・`ai-router-client`・`llm-wire` を、この tarball の展開先 (`vendor/` の下) に向ける。

## v0.2.0 から壊れるもの (取る側)

crate:
- `ai_contract::chat_api`・`ai_contract::conversations` が無い。`ai_host_contract::{chat_api, conversations}` (ai-chat の Release) へ (P1)。RAG-System は `src/ai_chat/provider.rs`・`status_payload.rs`・`voice.rs`・`api/ai_chat_preferences.rs`・`api/ai_chat_view.rs`・`stores/ai_chat_store.rs` が読んでいる。
- `ToolCall`・`ContextUsage` は `ai_host_contract::call` から `ai_contract::call` へ (L1)。
- `ai_contract::ai_services::ServiceKind` に `Search` が増えた (`ALL` は 12)。全部を match する所は 1 本足す。
- `ai_router_client::capabilities`: `BundleInfo` に `external`・`tools`・`web_search`、`RowInfo` に `tools`・`web_search`。構造体を自分で組む所 (試験の模擬) は足す。`ai_router_client` に `search` と `extensions` が増えた。
- `ai_contract::testing::settle_generated` が読む環境変数が `RAG_WRITE_GENERATED` から `AI_ROUTER_WRITE_GENERATED` に替わった。RAG-System の `core/src/source_scan.rs` の `settle_generated` はこれを呼ぶので、生成した型を書き直すときの変数と、注と文の案内が替わる。
- `deploy/ai-services.json` のユニットの名前が `rag-*` から `ai-*` に (`ai-whisper`・`ai-yomitoku`・`ai-face`・`ai-clip`・`ai-kokoro`・`ai-separator`・`ai-embedding`)。
- 基盤の crate は `rag-core` から `ai-router-core` に名前が替わった。Release には前から入っていない (取る側は読まない)。

パッケージ:
- scope と名前: `@rag-system/ai-types` → `@sskrc/ai-router-types`。`@rag-system/chat-ui` → `@sskrc/chat-ui` (ai-chat)、`@rag-system/ui-kit` → `@sskrc/ui-kit` (`sskrc/ui-kit`)。
- `@rag-system/ai-types/aiApi` が無い。チャットの答えの型 (`AiStatus`・`ChatModelRow`・`ChatPreferences`・`ChatSession`・`MessageView` ほか) は `@sskrc/chat-types/chatApi` (ai-chat)。
- `@rag-system/ai-router-sdk` が無い。チャットサーバーに向いた `@sskrc/chat-sdk` (ai-chat、P2)。
- chat-ui は `@sskrc/chat-types` に依存する (取る側は ai-chat の tarball を overrides で張る)。

## 残したこと・決めてほしいこと

- **ai-chat の `host-contract` と `ai-contract` の出どころ。** RAG-System は S2 で、AI-Router の tarball の `ai-contract` と、ai-chat の tarball の `ai-host-contract` の両方を読む。`ai-host-contract` は `ai-contract` に path で頼るので、ai-chat の tarball の中の path が、RAG-System が読む `ai-contract` と**同じディレクトリ**を指さないと、cargo は 2 つの別の `ai-contract` として組み、`ai_contract::call::ToolCall` などの型が合わない。D1 で tarball の形 (たとえば、AI-Router の tarball を隣に展開する前提の相対の path) を決める。
- `chat/apps/chat-sdk-ts/README.md` と `chat/apps/chat-ui/src/exports.test.ts` の注は、`scripts/pack-packages.sh` がチャットの tarball を作ると言う。このリポジトリの道具はもう作らない。D1 で ai-chat が自分の `scripts/pack-packages.sh` を持てば正しい文になるので、触っていない。D1 で道具を書くときは、このコミットの前の `scripts/pack-crates.sh`・`pack-packages.sh` (チャットの分を持っていた形) が元になる。
- `docs/ai-router.md` の 29 行と「組み込み」の節は、SDK を前の名前 `@rag-system/ai-router-sdk` で呼ぶ (P2 で `@sskrc/chat-sdk` になった)。この段の範囲の外なので触っていない。
- `@sskrc/ai-router-types` の `testing/routerSource` は AI-Router の木の中の試験の道具で (Rust のソースを相対の位置で読む)、tarball から入れた先では意味が無い。`exports` にあるので載っている。
- `CLAUDE.md` の「RAG-System が取るもの (crate の tarball・画面のパッケージ・`SHA256SUMS`)」は、中身が型のパッケージだけになったが、文としては外れていないので触っていない。
- 確かめを流したとき、ホストの swap の使用が 1.87 GB (前からの置きっぱなし。`vmstat` の si/so は 0) で、「1.5 GB を超えたら待つ」の目安を超えていた。available は 18 GB で、重いコマンドは包み方 (`MemorySwapMax=0`) どおりに流した。

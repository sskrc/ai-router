# D1: チャットのリポジトリ `sskrc/ai-chat` を作った (2026-11-09)

方針は [chat-product-split-2026-11-07.md](../plan/open/chat-product-split-2026-11-07.md) の §6 (「チャットのリポジトリ」「ほかのリポジトリから読むもの」「分ける手順」「配布」) と D1 の行。手順の先例は [repo-split-2026-11-02.md](repo-split-2026-11-02.md) (AI-Router を RAG-System から分けた) と [ai-router-rag-remnants-rn9-2026-11-07.md](ai-router-rag-remnants-rn9-2026-11-07.md) (ui-kit を分けた)。取る AI-Router の資産は [ai-router-release-v0.3.0-2026-11-09.md](ai-router-release-v0.3.0-2026-11-09.md)。ai-chat の側の詳しい記録は、そのリポジトリの `docs/AI/prs/ai-chat-repo-2026-11-09.md` (<https://github.com/sskrc/ai-chat/blob/main/docs/AI/prs/ai-chat-repo-2026-11-09.md>)。

利用者の許可 (2026-11-09、親のエージェントを通して): 非公開のリポジトリ `sskrc/ai-chat` を作ること・その `main` を push すること・AI-Router の `v0.3.0` と ui-kit の `v0.1.0` の Release から資産を取ること。**許可の外で、していないこと**: ai-chat のタグと Release (v0.1.0 を含む)・ほかのリポジトリへの push (このリポジトリの記録の push を除く)・既存のタグと Release の変更・force push・このリポジトリの `chat/` の削除 (A1)。

**D1 は「v0.1.0 の Release を出す」を除いて済んだ。** Release は許可待ちなので、方針の D1 の行に ✅ は付けていない (一部だけ済み。分けるかは D1 を done にするときに決める)。

## 作ったリポジトリ

| 項目 | 値 |
| --- | --- |
| URL | <https://github.com/sskrc/ai-chat> |
| 公開の範囲 | 非公開。`gh repo create --private` で作り、push の前と後に `gh repo view sskrc/ai-chat --json visibility` が `PRIVATE` |
| 手元 | `~/Desktop/ai-chat` |
| 元 | このリポジトリの `main` の `8b425eca9ceaa457f1b2fdeee7b391bc3a532b54` (Release `v0.3.0` の記録の後) |
| 最初のコミット (リポジトリにしたコミット、push した `main`) | `b19b2da2df1e66680f4c8a2756d596467b5c6d48` |
| 履歴 | 90 コミット (`filter-repo` が残した 89 と、その上の 1)。根のコミットは `388ceb88dc7175db1f8c9d553be30352b762a5ea` (2026-09-24、RAG-System の頃の `run_code`) |
| ブランチとタグ | `main` だけ。タグは無い (写しに付いてきたこのリポジトリのタグ 4 つは、写しの側で消した) |

## 手順

1. `git clone --no-local --single-branch --branch main ~/Desktop/ai-router ~/Desktop/ai-chat` (このリポジトリの作業ツリーと履歴には触れていない)。
2. `git filter-repo` で `chat/` を根にした。`--path chat/` に、`chat/` へ**移った** (元の道が `HEAD` に無い) ものの前の道を足した: C0 で集めた `apps/backend-rs/{harness,host-contract}`・`apps/{chat-ui,ai-router-sdk-ts,example-minimal-chat}`・`deploy/{code-sandbox,yt-dlp}` と、P1 で移った `apps/backend-rs/contract/src/{chat_api,conversations}.rs`・`apps/ai-types/src/aiApi.generated.ts`。前の道は、`chat/` の下の全部のファイルを `git log --follow` でたどって集め、道がこのリポジトリの `HEAD` に今もあるもの (写しで始まったもの: `chat-types` の 3 つ・`e2e-kit`・`base`・チャットサーバーの `turns`) は外した。`--path-rename chat/:` で、C0 の前と後の道が同じになるので、履歴は同じ道で続く。直後の木は、`8b425ec` の `chat/` の木と同じ (`2bb26f9a…`)。
3. その上に 1 つのコミットを載せた (下の「資産の取り方」「`ai-contract` の件」と、ai-chat の記録の「分けた後に、このリポジトリで直したこと」)。チャットの挙動は変えていない。
4. ai-chat だけを別の場所に `git clone` した写しで確かめ (下)、秘密を調べ (下)、`gh repo create sskrc/ai-chat --private` → `git remote add origin` → `git push -u origin main`。

## 資産の取り方の決め

- RAG-System と同じ形にした: AI-Router の Release の crate の tarball を、`ai-router-assets.manifest.json` (Release `v0.3.0`・`ai-router-crates-v0.3.0.tar.gz`・大きさと sha256) で固定し、`scripts/assets-dist.py` (このリポジトリと RAG-System の同じ道具の写し) が `vendor/ai-router-crates/` に展開する。チャットのクレートの `Cargo.toml` は `../../../vendor/ai-router-crates/ai-router/apps/backend-rs/{contract,router/client,llm-wire}` を path で読む。束の行に自分の `repo`・`release_tag` を持たせたので、`pin` で版を動かせる。
- ui-kit は、このリポジトリと同じ `ui-kit-assets.manifest.json` の行 (`sskrc/ui-kit` の `v0.1.0`)。`vendor/ui-kit/` の tarball を、直下の `package.json` の `pnpm.overrides` が `file:vendor/…` で名指す (`scripts/vendor-packages.py` が manifest と突き合わせる)。`pnpm-lock.yaml` は道の 4 か所だけが変わり、版は動いていない。
- ai-chat は `@sskrc/ai-router-types` を読まない (P2 から)。AI-Router から取るのは crate の 3 つだけ。
- CI の秘密 (`AI_ROUTER_ASSETS_TOKEN`・`UI_KIT_ASSETS_TOKEN`) は置いていない (利用者の仕事。ai-chat の README の「CI」に書いた)。

## `ai-host-contract` と `ai-contract` を 1 つの crate に組むこと

[ai-router-release-v0.3.0-2026-11-09.md](ai-router-release-v0.3.0-2026-11-09.md) の最後の注の件。RAG-System は S2 で、このリポジトリの tarball の `ai-contract` と、ai-chat の tarball の `ai-host-contract` の両方を path で読む。cargo は path の依存をディレクトリで見分けるので、2 つが別のディレクトリの `ai-contract` を指すと、`two packages named ai-contract` で止まる (手で別のディレクトリに向けて確かめた)。

**決めた形**: ai-chat の crate の tarball (`ai-chat-crates-v<版>.tar.gz`、中は `ai-chat/apps/backend-rs/{Cargo.toml,Cargo.lock,host-contract/}`) の `ai-host-contract` は、`ai-contract` を `../../../../../ai-router-crates/ai-router/apps/backend-rs/contract` で読む。つまり「この tarball を展開したディレクトリの隣の `ai-router-crates/` に展開した AI-Router の tarball」。

- RAG-System は AI-Router の tarball を前から `vendor/ai-router-crates/` に置いているので、ai-chat の tarball を隣 (`vendor/ai-chat-crates/`) に展開し、`ai-host-contract` の path を `vendor/ai-chat-crates/ai-chat/apps/backend-rs/host-contract` に替えるだけで、`ai-contract` は 1 つになる。`[patch]` は使えない (path の依存は差し替えられない) し、要らない。ai-chat の tarball に `ai-contract` は入れない (出どころが 2 つになる)。
- ai-chat の中では同じ crate を `../../../vendor/ai-router-crates/…` で読み、`scripts/pack-crates.sh` がこの path だけを書き替える。tarball の根の `Cargo.toml` に、組んだ AI-Router の Release (`v0.3.0`) を書く。RAG-System の資産の表は、2 つの Release が同じ AI-Router の版を名指すようにそろえる。
- **確かめ**: ai-chat の `scripts/check-pack-crates.sh` が、tarball を作り、Release から取った `ai-router-crates-v0.3.0.tar.gz` を `<vendor>/ai-router-crates/` に、ai-chat の tarball を `<vendor>/ai-chat-crates/` に展開した木で、外の workspace の crate (`ai-contract` と `ai-host-contract` を path で読み、自分で作った `ai_contract::call::ContextUsage` を `ai_host_contract::wire::UsageReading::from` に渡す) を組み、`cargo tree -d --depth 0` に `ai-contract`・`ai-host-contract` が出ず、`cargo metadata` の `ai-contract` が 1 つであることを見る。通った (作業ツリーと、別の写しの両方)。tarball の中の workspace も `--features ai-host-contract/ts` で `cargo check --all-targets --locked` が通る。
- RAG-System の側で変えることは、S2 の範囲 (上の 2 点) で、今は何も変えていない。

## 写した文書

ai-chat の `docs/AI/` に、このリポジトリの `docs/AI/` と同じ場所で 123 ファイルを写した (一覧は ai-chat の `docs/AI/imported-from-origin.txt`)。

- ai-chat のコード・道具・README が名指す記録の全部 (同じ名前の `prs/` と `plan/`・`research/` の両方。このリポジトリが RAG-System から写したものを含む)。
- チャットを分ける段の記録 `prs/chat-product-split-*` の全部 (27。履歴として)。この記録 (d1) は、ai-chat の最初のコミットの後に書いたので写していない。ai-chat の記録が名前と URL で指す。
- `repo-split-2026-11-02.md`・`ai-router-split-2026-11-02.md`・`ai-router-release-v0.3.0-2026-11-09.md`・`ai-router-rag-remnants-rn9-2026-11-07.md`・`ai-router-copies-guard-2026-11-08.md`。
- 内訳: `prs/` 75・`plan/done/` 30・`plan/open/` 1 (`yue2-music-backends-2026-10-29.md`。RAG-System の記録の写しの写し)・`research/done/` 17。

**写さず、このリポジトリの文書として指すもの** (ここで生きている文書。ai-chat の `docs/AI/kept-in-ai-router.txt` に並べ、ai-chat の `check-code-doc-refs.py` がファイル名で数える。文書からは GitHub の URL で指す): この方針 `chat-product-split-2026-11-07.md`・`ai-chat-split-prompts-2026-11-07.md` (README の表だけ)・`ai-router-web-search-2026-11-07.md`・`gvisor-in-lxd-2026-11-07.md`・`docs/ai-router.md`・`docs/setup.md`。ai-chat の README と CLAUDE.md に「方針は AI-Router にあり、ai-chat で済ませた段の記録は ai-chat の `prs/` に、方針の行の ✅ は AI-Router の側に書く」と書いた。

## 秘密の検査 (push の前)

ai-chat の全部の履歴 (`git log -p --all`、90 コミット) を調べた。

- トークンの形 (`aic_`・`aics_`・`air_`・`airs_`・`gh?_`・`github_pat_`・`sk-`・`sk-ant-`・`AKIA`・`xox?-`・`hf_`・`AIza`・`glpat-`): 出たのは試験の作り物の名前だけ (`air_secret_app_token`・`aic_secret_app_token`・`air_bound-secret`・`aics_not_the_apps` ほか 11 種)。
- `BEGIN … PRIVATE`: 0。鍵らしい長い文字列を `key`・`secret`・`token`・`password` に入れる行: 0。`Bearer` のあとの長い値・URL の中の利用者と合言葉: 試験の作り物だけ (`air_an-ai-router-token`・`https://user:pw@mcp.example.com`・`postgresql://app:hunter2@db.internal` ほか)。`.env`・`.pem`・`.key` のファイル: 無い。
- **実物で、残したもの**: 内部のアドレス (Tailscale の `100.119.12.1`・`100.119.12.2` (dev の P40 の機械)・`100.89.33.65` (dev のホスト)、LAN の `192.168.5.4` (Pascal の機械)) が、写した記録 5 ファイル (security-review-fixes の 3・`chat-agent-upgrade`・`chat-model-switcher-missing`) と、RAG-System の頃の試験の作り物の履歴にある。どれもプライベートの範囲のアドレスで、外からは届かない。作者のメールアドレス (`[redacted-email]`) が全部のコミットにある。どちらも、このリポジトリ (非公開) の同じ履歴にあり、新しい漏れではない。ai-chat を公開するなら、その前に `filter-repo --replace-text` で消す。
- 最初の写しのコミットに `scripts/**/__pycache__/*.pyc` (`.gitignore` を置く前に足したもの) が紛れていたので、push の前にコミットから外した (中身はこのホストのパスだけ)。

## 確かめたこと (ai-chat だけを別の場所に `git clone` した写しで)

- 資産: `assets-dist.py ensure` (2 つ、空のキャッシュに `gh` で取り、sha256 が合う)・`vendor-packages.py check`。
- Rust: `cargo test --workspace --locked --all-features --no-fail-fast` 581 件が通る (失敗 0、ignore 1): `ai-chat-base` 75・`ai-chat-sandbox-broker` 27 (+1 ignored)・`ai-chat-server` 222・`ai-harness` 236・`ai-host-contract` 21。この `chat/` で通っていた数と同じ。root でないので、封じ込めの試験は中身を流さずに `skipped` で戻る (30 回。実機は I2)。`cargo clippy --workspace --all-targets --all-features --no-deps --locked -- -D warnings` 警告 0。クレートごとの feature なしの `cargo check -p` (5 つ) 警告 0。`cargo build -p ai-chat-server --release --locked`。`CARGO_TARGET_DIR` はこのリポジトリと別 (写しの中)。
- 画面: `corepack pnpm install --frozen-lockfile`。chat-ui の ESLint・`tsc`・vitest 380 件・`build`・`build:bundle`・`check:example` 10 件。chat-types の `tsc`。SDK の ESLint・`tsc`・vitest 102 件・`build`。最小の例の ESLint・`tsc`・`check:example` 18 件 (release の `ai_chat` と台本の AI-Router。このホストの Node 22.22.1 は型を読み飛ばせないので、C0・P2・G12 と同じく scratchpad の `transpileModule` の loader で)。
- 道具と文書: `scripts/tests` の unittest 13 件・`check-doc-links.py`・`check-code-doc-refs.py`・`check-shell.sh` (shellcheck 0.11.0)・`hashed-locks.py check` (uv 0.13.1)。
- Release の資産 (載せていない): `check-pack-crates.sh` が通る。`pack-packages.sh` の `SHA256SUMS` が、作業ツリーで 2 回作ったものと別の写しで作ったもので同じ (`ai-chat-crates-v0.2.0.tar.gz`・`sskrc-chat-ui-0.2.0.tgz`・`sskrc-chat-types-0.2.0.tgz`・`sskrc-chat-sdk-0.2.0.tgz`)。

## このリポジトリで変えたこと

- この記録。
- 方針の D1 の行の進みの欄: Release を除いて済んだこと・ai-chat の URL と最初のコミット・この記録の名前・**チャットの正は ai-chat で、この `chat/` は A1 まで凍らせる (触らない)** こと。✅ は付けていない。
- `chat/README.md` の先頭に 1 行: チャットの正は `sskrc/ai-chat` で、この `chat/` は A1 まで凍らせた写し。`chat/` の中で触ったのはこの 1 行だけ。

## 残したこと・決めてほしいこと

- **ai-chat の v0.1.0 の Release** (タグ・資産) は許可待ち。作り方と検査は ai-chat にある (README の「Release の資産」)。出すときに、ai-chat の crate と画面のパッケージの版 (今は 0.2.0。この名前で出したことは無い) をタグにそろえるか (0.1.0) を決める。
- このリポジトリの `CLAUDE.md` の `chat/` の段落 (「別のリポジトリ `sskrc/ai-chat` の根に当たる」「両方の workspace を流す」) と CI の `chat/` のジョブ、`scripts/hashed-locks.py` の `chat/deploy/…`、`scripts/vendor-packages.py` の `chat/` の workspace は、この段の範囲 (記録と `chat/README.md` の 1 行) の外なので変えていない。凍らせた `chat/` を A1 まで流し続けるか (CI の時間) と、`CLAUDE.md` に凍結を書くかは、親が決める。
- この方針の後の段のうちチャットのもの (G6・G7・I1・I2・P3・V1 のチャットの側・V2) は ai-chat で行う。記録は ai-chat の `prs/` に書き、この方針の行に文書名と ✅ を書く (ai-chat の CLAUDE.md に書いた)。

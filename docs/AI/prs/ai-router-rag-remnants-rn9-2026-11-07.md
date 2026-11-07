# RN9: ui-kit を独立のリポジトリ `sskrc/ui-kit` へ

方針: [ai-router-rag-remnants-2026-11-07.md](../plan/open/ai-router-rag-remnants-2026-11-07.md) の §5 (U-1) と RN9。ui-kit の側の記録は、そのリポジトリの `docs/AI/prs/ui-kit-repo-2026-11-07.md`。

利用者の許可 (2026-11-07、親のエージェントを通して): 非公開のリポジトリ `sskrc/ui-kit` を作ること・`filter-repo` の写しをそこへ push すること・`v0.1.0` のタグと Release・このリポジトリの `main` への push。

## 作ったリポジトリ

- <https://github.com/sskrc/ui-kit> (非公開)。手元は `~/Desktop/ui-kit`。
- 写し方: `git clone --no-local --single-branch --branch main ~/Desktop/ai-router ~/Desktop/ui-kit` の写しに `git filter-repo --subdirectory-filter apps/ui-kit` をかけた (`b00c967` の時点。このリポジトリの履歴は書き換えていない)。履歴は 11 コミット。写しに付いてきたこのリポジトリのタグ (`v0.1.0`・`v0.2.0`・`native-stack-20261107`) は、写しの側で消した。
- ui-kit の側で足したもの (コミット `1f0dcf1`): `CLAUDE.md` (このリポジトリの規約に、ui-kit のことを足した)・`README.md` (使う側に届ける手順)・`docs/AI/` (入れ物と、コードの注釈が名指す記録の写し 26 ファイル・`imported-from-origin.txt`)・`scripts/` (`pack.sh`・`release.sh`・`check-doc-links.py`・`check-code-doc-refs.py`・`check-shell.sh`)・CI・`pnpm-lock.yaml`。`package.json` には `packageManager` (pnpm 10.30.1)・`files` (tarball に入るもの)・`exports` の `./package.json` を足し、`./testing/routerSource` を外した (下)。番人は `exports` の行がどれも `files` の中にあること。

## Release (RN12 と D1 が取るもの。秘密ではない)

| 項目 | 値 |
| --- | --- |
| URL | <https://github.com/sskrc/ui-kit/releases/tag/v0.1.0> |
| リポジトリ・タグ | `sskrc/ui-kit` (非公開。読むには `gh` の認証か、Contents: Read の `GITHUB_TOKEN`・`GH_TOKEN`)・`v0.1.0` (コミット `1f0dcf1`) |
| パッケージ | `@sskrc/ui-kit` 0.2.0 |
| 資産 | `sskrc-ui-kit-0.2.0.tgz` (152,392 バイト) と `SHA256SUMS` |
| sha256 | `4911a91aebe2a762e97208c9fdeeac6bbcc7e13878e806f7d17f3dd547a89b17` |
| sha512 (pnpm のロックの integrity) | `sha512-jIWZLolUSI8avBADDa3XstKKkswuH6jbyoZojrFNxgGyiVhNtcoQVd8cNFcxMBC1VllCSmMDcNS4wTHL4hrRjQ==` |

タグ (`v0.1.0`) とパッケージの版 (0.2.0) は別の数である (版は、このリポジトリの Release `v0.2.0` で出ていた `@rag-system/ui-kit` 0.2.0 の続き)。tarball の名前は版から付く。中身は、Release `v0.2.0` の `rag-system-ui-kit-0.2.0.tgz` と同じ並びで、`README.md` が増え、`src/testing/routerSource.ts` が無い。`pnpm pack` は時刻を固定するので、同じコミットから作ると同じバイトになる (手元・別の写し・`release.sh` の 3 回で同じ sha256)。

資産の表 (manifest) の行の形 (このリポジトリの [ui-kit-assets.manifest.json](../../../ui-kit-assets.manifest.json)):

```json
{ "path": "vendor/ui-kit/sskrc-ui-kit-0.2.0.tgz", "asset": "sskrc-ui-kit-0.2.0.tgz", "size": 152392,
  "sha256": "4911a91aebe2a762e97208c9fdeeac6bbcc7e13878e806f7d17f3dd547a89b17", "release_tag": "v0.1.0" }
```

(manifest の `repo` は `sskrc/ui-kit`。別のリポジトリの Release を同じ manifest に混ぜるときは、行に `repo` と `release_tag` を持たせる。)

## このリポジトリで変えたこと

- **`apps/ui-kit` を消した** (`rm -r`)。`pnpm-workspace.yaml` は `apps/*` のままで、ディレクトリが無くなったので外れる。`scripts/hashed-locks.py` の `PROJECTS` は Python のプロジェクトだけで、ui-kit の行は元から無い (変えていない)。
- **取り方** (RAG-System が AI-Router の Release を取る形と同じ):
  - [ui-kit-assets.manifest.json](../../../ui-kit-assets.manifest.json): `sskrc/ui-kit` の `v0.1.0` の tarball を、大きさと sha256 で固定する。値は `scripts/assets-dist.py pin` が Release から取って書いた。
  - `scripts/assets-dist.py`: **Release の資産 1 つをそのまま置く `files` の行** (`asset`、manifest か行の `repo`・`release_tag`) を足した。RAG-System の同じ道具の足し方と同じ (取る・sha256 を確かめる・`pin` で版を上げる・`pack`/`upload` は触らない)。試験 4 件 (`test_assets_dist.py`: 取り方・sha256 の違いで止まる・`pin` と `pack`・ui-kit の manifest の形)。
  - `scripts/vendor-packages.py` (と試験 `test_vendor_packages.py`): 直下の `package.json` の `pnpm.overrides` (`"@sskrc/ui-kit": "file:vendor/ui-kit/sskrc-ui-kit-0.2.0.tgz"`) と、使うアプリの依存の版 (`"@sskrc/ui-kit": "0.2.0"`) を、manifest から書く (`write`)・ずれたら落ちる (`check`)。
  - **アプリは版で依存し、`file:` は overrides の 1 か所だけ**にした。chat-ui は Release に載るパッケージで、`pnpm pack` は依存の書き方をそのまま tarball に入れる。`file:../../vendor/…` と書くと、取る側に意味の無いパスが渡る。版で書けば、chat-ui の tarball は前と同じ `"@sskrc/ui-kit": "0.2.0"` を言い、取る側はそれを自分の overrides で tarball に向ける (前からの取り決め)。管理画面も同じ書き方にそろえた。
  - `.gitignore` に `/vendor/`。
- **`pnpm-lock.yaml`**: パッケージの版は 1 つも増減していない (`packages` の名前と版の組 684 → 685。増えたのは tarball の 1 行)。キットの `katex` は、元から `rehype-katex` が使っていた 0.16.47 にそろった (キットのリポジトリのロックは 0.16.38 のまま)。`apps/ai-types` の `@types/node` は、元からロックにある 24.19.2。新しい版が入らないように、`apps/ui-kit/package.json` を一時的に置いて `--lockfile-only` で解いてから消して解き直した。
- **`routerSource` を `@sskrc/ai-router-types` に移した** (`apps/ai-types/src/testing/routerSource.ts`、行 `./testing/routerSource`)。AI-Router の Rust のソースを読む試験の道具で、キットの隣に `apps/backend-rs` がある前提だった。キットはアプリを知らない独立のリポジトリになり、tarball から入れたキットの隣には Rust が無い。AI の型のパッケージは、Rust が画面のために書く型の置き場で、Rust が書かない値 (上限・一覧) を画面の試験が読む道具はその隣が合う。使うのは管理画面の `contract.test.ts` と chat-ui の `cardPreview.test.ts`・`simulationHtml.test.ts`。`apps/ai-types` の `tsconfig.json` は `types: ["node"]`、`devDependencies` に `@types/node`。
- **chat-ui の番人** (`packageBoundary.test.ts`・`sourceGraph.ts`): キットのソースを `apps/ui-kit` ではなく、入れた先 (`require.resolve('@sskrc/ui-kit/package.json')`、キットに足した行) から引く。持ち運んでよい場所 (`CARRIED`) はチャット自身の `src/` と、2 つのパッケージの `src/`。作り物の木で漏れを見る試験は、自分の `carried` を渡す。
- **chat-ui の `tsconfig.json`** に、管理画面の `tsconfig.app.json` と同じ `paths` (`react`・`react-dom`・`react-i18next`・`i18next`・`lucide-react` をこのパッケージの写しに)。入れたキットの `.tsx` は、pnpm の置き場から React の型を探し、ワークスペースの別の版 (`@types/react` 19.3.0) を見つけて、chat-ui の 19.2.14 と 2 つの型になっていた (`tsc` が落ちた)。
- **管理画面の `vitest.config.ts`** に `esbuild: { jsx: 'automatic' }`。tarball から入れたキットの `.tsx` には、管理画面の tsconfig が効かず、試験の変換が古い JSX になって `React is not defined` で落ちた (8 件)。組み立ては `@vitejs/plugin-react` が同じことをしている。RAG-System の切り替えのときと同じ直し方。`vite.config.ts`・`tsconfig.app.json` の注を、キットが tarball から来る形に直した。
- **`scripts/pack-packages.sh`**: ui-kit を外した (chat-ui・ai-types・SDK と crate)。
- **インストーラ**: ホストが `ensure_ui_kit_assets` で tarball をキャッシュに取り (`--dev` では作業ツリーの `vendor/ui-kit/` にも置く)、`push_assets` が本番のコンテナに送り、コンテナの `unpack_assets` が `/opt/ai-router/vendor/ui-kit/` に置く (本番だけ。dev のツリーはホストのもの)。管理画面の組み立ての指紋 (`admin_sources_hash`) は `apps/ui-kit` の代わりに manifest を読み、dev の組み立ての写しは `vendor/ui-kit` も持つ。コンテナはトークンを持たない (native-stack と同じ)。
- **CI**: `frontend`・`router-e2e` は `pnpm install` の前に `assets-dist.py ensure ui-kit-assets.manifest.json` (秘密 `UI_KIT_ASSETS_TOKEN`。置くのは利用者) と `vendor-packages.py check`。ui-kit の ESLint・tsc・vitest の段は消した (ui-kit のリポジトリの CI にある)。Actions は課金の都合で動かず、書いただけで動かしていない。
- **文書**: `README.md`・`docs/setup.md` (ホストの流れ・固定した値の表・「共通の部品 (ui-kit)」の節)・`CLAUDE.md`。

## 確かめたこと

- **ui-kit** (`~/Desktop/ui-kit` を別の場所に `git clone` した写しで): `corepack pnpm install --frozen-lockfile`・`lint`・`typecheck`・`test` (27 ファイル・217 件)・`scripts/pack.sh` (sha256 `4911a91a…`)。手元で `check-shell.sh` (shellcheck 0.11)・`check-doc-links.py`・`check-code-doc-refs.py`。Release から落とした tarball は `SHA256SUMS` と合い、sha512 も上の値。
- **このリポジトリ**: `assets-dist.py ensure`/`verify ui-kit-assets.manifest.json` (gh で Release から取った)・`corepack pnpm install --frozen-lockfile`。ESLint・tsc・vitest: 管理画面 47 件・chat-ui 310 件・SDK 71 件。tsc: ai-types。ESLint・tsc: 最小の例。build: 管理画面・chat-ui・`build:bundle`・SDK (`NODE_OPTIONS=--max-old-space-size=7000`)。chat-ui の `check:example` (headless Chrome、8 件)。管理画面の e2e (`e2e/checks.mjs`、手元の debug の `ai_router` と新しい `dist/`、全段が走った)。`scripts/pack-packages.sh` (ui-kit の tarball が無く、chat-ui の tarball の依存が `"@sskrc/ui-kit": "0.2.0"`)。`python3 -m unittest discover -s scripts/tests` (21 件)・`check-shell.sh`・`check-doc-links.py`・`check-code-doc-refs.py`・`cargo test --workspace --locked`。
- インストーラの新しい段は、shellcheck と目で確かめただけで、LXD の上ではまだ流していない (`ai-router-dev` を作り直す RN11 で通る)。

## ui-kit を直して、AI-Router と RAG-System に届ける手順

1. **ui-kit** (`~/Desktop/ui-kit`): 直して、`package.json` の `version` を上げる (出した版の中身は変えない。使う側のロックが sha512 を持つ)。`lint`・`typecheck`・`test`・`scripts/pack.sh`・文書の検査を通して commit し、`main` に push。
2. `git tag vX.Y.Z && git push origin vX.Y.Z`、`scripts/release.sh vX.Y.Z` (タグの写しで、変更が無いこと。既にある Release は触らない)。最後の行に資産の名前・大きさ・sha256 が出る。
3. **AI-Router**: `ui-kit-assets.manifest.json` の行の `path`・`asset` を新しい名前にし、`scripts/assets-dist.py pin ui-kit-assets.manifest.json sskrc-ui-kit-<版>.tgz --tag vX.Y.Z`・`scripts/vendor-packages.py write`・`scripts/assets-dist.py ensure ui-kit-assets.manifest.json`・`corepack pnpm install`。画面の検査を流し、manifest・`package.json` (直下と管理画面と chat-ui)・`pnpm-lock.yaml` を 1 つのコミットにする。インストーラは、次のセットアップで新しい tarball を送って組み直す (指紋に manifest が入っている)。chat-ui は版でキットを名指すので、AI-Router の次の Release の chat-ui の tarball は新しい版を言う。
4. **RAG-System**: 自分の資産の表に同じ行を持ち、同じ手順 (`pin`・`package.json` の `file:` と overrides・`ensure`・`pnpm install`) で上げる。chat-ui を AI-Router の Release から取るので、**chat-ui が名指すキットの版と、RAG-System が overrides で向ける tarball の版をそろえる** (overrides が名前で向けるので、ずれても入るが、chat-ui が試されたキットとは違うものになる)。

## 残したこと・気づいたこと

- `docs/ai-router.md` の管理画面の節の 1 行 (「共通の部品は `apps/ui-kit` (`@sskrc/ui-kit`) から読みます」) は、同じ時刻に別の段 (T-R) が同じファイルを書きかけで持っていたので、このコミットでは直していない。直す文: 「…は、別のリポジトリ `sskrc/ui-kit` の Release の tarball (`@sskrc/ui-kit`。取り方は `docs/setup.md` の「共通の部品 (ui-kit)」) から読みます」。RN10 (文書) で一緒に直せる。
- RAG-System (RN12): 資産の表に `sskrc/ui-kit` の行を足す (manifest を分けるか、`ai-router-assets.manifest.json` の行に `repo`・`release_tag` を持たせるか)。`scripts/ai-router-packages.py` の名前の読み (`rag-system-(.+)-版.tgz`) は `sskrc-` の名前を読まない。キットに `./package.json` の行が入ったので、`vite.config.ts` の `kitRoot` は `resolve('@sskrc/ui-kit/package.json')` で引ける (RAG-System の `ai-router-switch-remaining-2026-11-07.md` の頼みの、ui-kit の分。chat-ui と ai-types にはまだ無い)。`@sskrc/ui-kit/testing/routerSource` はもう無い (RAG-System は使っていない)。
- タグとパッケージの版を別に数えている (最初だけ `v0.1.0` と 0.2.0)。次の版からそろえるかは、決めていない。
- キットの tarball には、キットの試験と ESLint・vitest の設定が入ったまま (RAG-System の番人が入れた先のソースを歩くため)。
- CI の秘密 `UI_KIT_ASSETS_TOKEN` (Contents: Read の `sskrc/ui-kit`) は利用者が置く。

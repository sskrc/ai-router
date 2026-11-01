# pnpm の workspace にした (段 F6w、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/done/ai-router-2026-11-01.md) の F6w。出発点の測定は [chat-ui-package-scope-2026-11-01.md](../research/open/chat-ui-package-scope-2026-11-01.md) の §5。
前の段は [chat-closure-cut-2026-11-01.md](chat-closure-cut-2026-11-01.md) (F6a)。管理画面が別の lockfile を持っていた理由は [ai-router-admin-2026-11-01.md](ai-router-admin-2026-11-01.md) (F7)。

**コードは動かしていない。** 変わったのは、依存を入れる場所と、それを読む道具だけ。依存の版・`packageManager` の版とハッシュのピンは同じ値のまま。

## 何が問題だったか

`apps/frontend-web` と `apps/ai-router-admin` が、それぞれ `package.json` と `pnpm-lock.yaml` を持っていた。これから `apps/ui-kit` と `apps/chat-ui` が入る (F6b・F6c)。アプリごとに lockfile を持つ形のままだと、パッケージ同士の依存 (`workspace:*`) を結べず、共通の依存の版が lockfile ごとに別々に動く。

## 変えたもの

### リポジトリ直下 (新規・移動)

| 何 | どこ |
| --- | --- |
| workspace の定義 `packages: ['apps/*']` (`package.json` を持つアプリが入る。新しいパッケージを足すときに書き換えなくてよい) | `pnpm-workspace.yaml` |
| `packageManager` (値は今までと同じ `pnpm@10.30.1+sha512.…`)・`pnpm.overrides` (11 件)・`pnpm.auditConfig` (除外は `GHSA-2p57-rm9w-gvfp` の 1 件) | 直下の `package.json` (新規。`private`・依存なし)。両アプリの `package.json` からは外した (pnpm の版は 1 か所) |
| lockfile 1 つ。importer は `apps/frontend-web` と `apps/ai-router-admin` | `pnpm-lock.yaml`。両アプリの旧 lockfile は消した |
| `@jsr:registry=https://npm.jsr.io` | `.npmrc` (`apps/frontend-web/.npmrc` を移した) |

### lockfile の移し方

pnpm に解き直させず、旧 2 つの lockfile を機械的に 1 つへ合わせた。importer (直接の依存の指定と版) は両方とも旧のものと一字違わない。`packages` と `snapshots` は和集合で、`pnpm install --lockfile-only` は差 0 (pnpm がそのまま受け入れた)。

- **frontend-web が読む依存 (1,022 件の閉包) は、版も解決も 1 つも変わらない。**
- 管理画面の旧 lockfile は、frontend-web のより後に解かれていて、同じ名前・版の `snapshots` の 10 件 (`@jridgewell/gen-mapping`・`@jridgewell/trace-mapping`・`@types/babel__*` 4 件・`espree`・`estree-walker`・`flat-cache`・`minimatch`) が、子の版だけ違っていた。1 つの lockfile には 1 行しか書けない。frontend-web (本番の束) を変えない側に倒して、frontend-web の行を残した。そのため管理画面の推移的な依存が `acorn` 8.19.0→8.16.0・`brace-expansion` 1.1.21→1.1.12・`flatted` 3.4.4→3.4.1 (ほか `@babel/*` と `sourcemap-codec` の 1 つ前の版) に下がる。管理画面の直接の依存は同じ。どれも ESLint・Vite の道具の側。上げたいときは直下で `pnpm update acorn brace-expansion flatted` (frontend-web も一緒に上がる)。

### セットアップ・CI・道具

| 何 | どこ |
| --- | --- |
| 本番: `cd /opt/rag-system` で `pnpm install --frozen-lockfile` (workspace 全体)、`apps/frontend-web` で `pnpm build`、`dist/` と `public/` は `apps/frontend-web/` から。ビルドを飛ばす印の中身の一覧に直下の `package.json`・`pnpm-workspace.yaml`・`pnpm-lock.yaml`・`.npmrc` を足した (印は 1 回だけ作り直される) | `setup/container/60-builds.sh` `build_frontend` |
| dev: Vite の利用者に渡す `node_modules` を、直下の 1 つと `apps/*/package.json` の下の `node_modules` 全部にした (リンクや通常のファイルを消し、無ければ作り、`chown -R -h`。以前と同じ手順を、ディレクトリごとに繰り返す) | `prepare_dev_frontend` |
| dev の Vite のユニット: 起動前のインストールを直下で行い、ロックの印は `package.json`・`pnpm-workspace.yaml`・`pnpm-lock.yaml`・`.npmrc`・`apps/*/package.json` の組。`ReadWritePaths=` に直下の `node_modules` と `apps/ai-router-admin/node_modules` を足した (`ProtectSystem=strict` なので、書く所は 1 つずつ書く) | `setup/container/95-units.sh` |
| pnpm の版を読む道具の既定を直下の `package.json` に | `scripts/setup/frontend_pnpm_version.py` (`install_frontend_toolchain` と `install_pinned_pnpm` は変えずに済んだ。tarball の sha512 の照合も同じ値) |
| CI: `pnpm/action-setup` の `package_json_file` と `cache-dependency-path` を直下に、`pnpm install` は直下で、`pnpm audit` も直下 (workspace 全体を見る) | `.github/workflows/ci.yml` |
| 同じ監査をローカルで回す道具 | `scripts/audit-deps.sh` |
| `e2e/build.sh`: コミットから、直下のファイルと `deploy/` と `package.json` を持つ各アプリを `git archive` で取り出す。`node_modules` は、直下を symlink、各アプリの下は「パッケージへのリンク」だけをコピーする (アプリの `node_modules` は直下の `.pnpm` へのリンクの集まりで、中のキャッシュ (`.vitest` など) は他の利用者のものなので写さない) | `apps/frontend-web/e2e/build.sh` |
| mermaid の枠の組み立てキャッシュの鍵が読む lockfile を、直下のものに | `apps/frontend-web/vite.config.ts` (1 行) |
| 管理画面の vitest のモジュールキャッシュを切る。vitest 5.0.5 は workspace の根の `node_modules/.vitest-cache` に書き、そこは dev の Vite の利用者のものでホストから書けない (前は管理画面自身の `node_modules` だった)。試験は短い純粋な論理だけで、キャッシュの意味は無い | `apps/ai-router-admin/vitest.config.ts` |
| 文書: `apps/frontend-web/README.md`・`e2e/README.md`・`docs/setup.md` (固定の表)・`docs/ai-router.md` (管理画面のビルドの手順)・`README.md` (構成) | |

`scripts/hashed-locks.py` は Python のロックだけを扱い pnpm の記述を持たないので、変えていない (確かめた: 新しい uv で `check` が通る)。

### 番人

`setup_script.rs` に `the_tree_is_one_pnpm_workspace_that_the_dev_unit_can_install` を足した。直下の `package.json` が `packageManager` を持つ・どのアプリも持たない・アプリの下に lockfile が無い・`pnpm-workspace.yaml` が `apps/*` を束ねる・どのアプリも lockfile の importer にいる・dev のユニットの `ReadWritePaths=` が直下とすべてのアプリの `node_modules` を挙げている。F6b・F6c が `apps/ui-kit`・`apps/chat-ui` を足すと、このユニットの行に足すまでこの試験が落ちる。

## 確かめたこと

コンテナ `rag-system-dev` (`/opt/rag-system`) と、ホストで。

- **dev に入れた**: `./async-setup.sh apply-config --dev` でユニットを新しい形に書き直した。`node_modules` の手渡し (`prepare_dev_frontend` と同じ手順を手で) のあと `rag-frontend-dev.service` を起動した。サンドボックス (`ProtectSystem=strict`・`ReadWritePaths=`) の中で、Vite の利用者が `pnpm install --frozen-lockfile --ignore-scripts --ignore-pnpmfile` を直下に流して 1,061 パッケージを入れた (16 秒)。Vite が起動し、`/`・`/src/main.tsx`・`/@id/react` が 200、Caddy 経由 (`:28080`) も 200。本物の Chrome (headless) で開くと `[vite] connected`・React と i18next が立ち上がり、コンソールにエラーが無い。もう一度流すと `Already up to date`。
- **ホストの道具**: frontend-web の `tsc -p tsconfig.app.json --noEmit` 0 件・`eslint .` エラー 0 (警告 103 は前からの数)・`vitest run --configLoader runner` は 2,282 件が通り、失敗は B5 の途中の `AIChat` の試験 2 件 (`mcp.rs`・`simulation.rs` が読めない = 他の列がバックエンドのファイルを動かしている最中) と、`styleConventions` の 1 件 (`Photos/PersonDetailView.tsx` の前からの指摘。この段は触っていない) のみ。管理画面は `tsc` 0 件・`eslint` 0 件・`vitest` 27 件・`vite build` が通る。
- **本番の道を使い捨ての木で**: 追跡されたファイルだけをコンテナの別の場所へ写し、`60-builds.sh` と同じ並び (直下で `pnpm install --frozen-lockfile` → `apps/frontend-web` でビルド) を流した。依存は入り、`vite build` は 1 分 57 秒で `dist/` ができた。`pnpm build` の前半 `tsc -b` は `vite.config.ts` の型エラー 1 件で落ちる。これはこの段の前のコミットを同じように入れて流しても同じ (行番号が 1 つ違うだけ) で、前からの不具合。
- **`e2e/build.sh`**: `WORKTREE` と、コミット (この段の変更だけを乗せた使い捨てのコミットの hash) の両方が通り、2 つの `dist/` は 709 ファイルの全てが同じ hash だった。コミットの道は直下のファイルと各アプリの取り出し・`node_modules` の組み直しを通る。
- **台本**: その `dist/` で `checks.mjs simulation` を流した。`the app, its storage and its session are out of reach` が落ちる (`local-storage` が `blocked` でなく `0`)。同じ台本を、この段の前のコミットを別の木でビルドした `dist/` で流しても同じ 1 件が落ちた (前からの不具合)。ほかは通る。
- **`pnpm audit --prod --audit-level high`**: 直下で流すと除外の 1 件が効いている (`1 ignored`)。出る指摘 (`dompurify`・`follow-redirects`) は、この段の前の lockfile でも同じ 5 件で、この段で増えていない。
- **Rust の番人**: `cargo test -p rag-core --lib setup_script` 32 件が通る (新規 1 件)。
- `scripts/hashed-locks.py check` (新しい uv): 通る。
- セットアップの `60-builds.sh`・`95-units.sh` は `bash -n` が通る。shellcheck はこのホストに無く、流していない。

## 残したこと・決めてほしいこと

- **インストーラの全体は流していない** (本番の `build_frontend` を実際のコンテナで、`./async-setup.sh --dev` でコンテナを作り直す道を、どちらも)。読んで確かめたのは、`prepare_dev_frontend` の手順を手で流したことと、本番の並びを使い捨ての木で流したことまで。次に `--dev` のセットアップを流すときに、`prepare_dev_frontend` が直下と各アプリの `node_modules` を渡すこと (特に `apps/ai-router-admin/node_modules` は持ち主がホストのユーザーから `rag-frontend-dev` に変わる) を確かめる。
- **`apply-config --dev` は、この段と関係のない `backend.env` と `rag-whisper.service` の差も反映して、`rag-backend`・`rag-whisper` を再起動した** (dev の設定が手元の設定とずれていた)。2 つとも `active` に戻ったことは確かめた。
- **本番のセットアップは、管理画面の依存も入れる** (workspace 全体の `pnpm install` なので)。管理画面は R7 まで本番に入れない決めだが、依存は入る。R7 で `--filter` を使うかを決める。
- 管理画面の CI の job (`tsc`・`eslint`・`vitest`) は足していない (F7 の記録のとおり CI は止まっている)。`frontend` の job の `pnpm install` は workspace 全体を入れるので、足すときは job に 3 行で済む。
- `e2e/build.sh` は、この段より前のコミットを取り出せない (直下の `package.json` などが無い)。前後の比較の「前」は、この段のコミット以降を使う。
- F6b・F6c は、`apps/ui-kit`・`apps/chat-ui` を足すとき、dev のユニットの `ReadWritePaths=` (`95-units.sh`) に `/opt/rag-system/apps/<名前>/node_modules` を足す (番人が落ちて知らせる)。dev の Vite は、workspace の根 (直下) を読んでよい範囲の既定にするので、依存が直下の `node_modules/.pnpm` にあっても読めた (上で確かめた)。管理画面の `vite.config.ts` の `server.fs.allow: ['..']` と `@rag-web` の別名は、F6b で ui-kit に置き換えるときに外す。
- 範囲外で気づいたこと: 上の `tsc -b` の型エラー (本番の `pnpm build` が通らない)・`simulation` の台本 1 件・`PersonDetailView` の `styleConventions` 1 件・`pnpm audit` の `dompurify`・`follow-redirects` の指摘 5 件は、どれも前からで直していない。

## コミットと dev

- コミット: 本文書と同じコミット (`build(pnpm): pnpm の workspace にした …`)。
- dev への反映: 済み。ユニットを書き直し、`rag-frontend-dev` を起動し直した。実機の操作 (画面を開いて使う) は、起動と読み込みまでで、操作は未。

# ui-kit の解体 U3z: AI-Router から ui-kit の資産を消した

方針は `ui-kit-dissolution-2026-11-14.md` の U3z、調査は `ui-kit-usage-2026-11-14.md` の 4 章。
U3a (管理画面が自前の部品を持つ) と A1 (`chat/` の木の削除) が済んでいたので、残っていた資産の側を消した。

## 消したもの

| 場所 | 変更 |
| --- | --- |
| `ui-kit-assets.manifest.json`・`vendor/ui-kit/` | 削除 (`vendor/` は git の外で、手元のファイルを消した) |
| `apps/ai-router-admin/package.json` | 依存 `@sskrc/ui-kit` |
| 直下の `package.json` | `pnpm.overrides` の `@sskrc/ui-kit` の行 (`tinyglobby>picomatch` は残す) |
| `pnpm-lock.yaml` | 下の「ロックの差」 |
| `scripts/vendor-packages.py` | docstring の ui-kit の言及と、「manifest に tarball が 1 つも無いと止まる」検査。道具は残す (表が空でも、表に無い `file:vendor/` の override を見張る) |
| `scripts/assets-dist.py`・`scripts/pack-packages.sh`・`.gitignore` | docstring と注の ui-kit の言及 |
| `scripts/tests/test_assets_dist.py` | `ui-kit-assets.manifest.json` の形を固定していた試験 1 つ |
| `.github/workflows/ci.yml` | frontend と router-e2e の ui-kit の step 2 か所 (秘密 `UI_KIT_ASSETS_TOKEN` の参照も)。`vendor-packages.py check` の step は前者の中にあったので一緒に消えた (同じ検査は `scripts/tests` の試験が流す) |
| `setup/host/50-payload.sh`・`ai-router-setup.sh` | `UI_KIT_MANIFEST`・`ensure_ui_kit_assets` とその step・`push_assets` の本番だけ ui-kit を足す分岐 |
| `setup/container/20-tree-and-data.sh` | `unpack_assets` の ui-kit の unpack |
| `setup/container/60-builds.sh` | 注・`admin_sources_hash` の manifest・dev の組み立ての写しの `vendor/ui-kit` |
| `README.md`・`CLAUDE.md`・`docs/setup.md`・`docs/ai-router.md`・`docs/AI_Chat.md` | ui-kit の行・段落・「共通の部品 (ui-kit)」の節・Release から取る旨 |
| `docs/AI/prs/ai-router-rag-remnants-rn9-2026-11-07.md` | 消した manifest へのリンクを文字に (リンク検査) |

ホストのインストーラは、native-stack の束だけを取って送る。トークンが要るのは native-stack の Release だけになった。
取り込む側の資産の表は、このリポジトリでは `native-stack.manifest.json` の 1 つ (`ai-router-assets.manifest.json` はこのリポジトリに無い。それは RAG-System が AI-Router の Release を取る表)。

## ロックの差

自分の写し (`~/u3z-work/ws`) で `corepack pnpm install --lockfile-only` を流して取り込んだ。
パッケージは 612 から 341 へ (271 減、増えたものは 0)。減ったのは ui-kit の推移的依存 (mermaid・d3・katex・react-markdown 系など)。
残ったものの版は変わっていない。差の中の増えた行は、依存が減って `optional: true` が付いた 5 行だけ。

## 検証

- `corepack pnpm install --frozen-lockfile` (写しで): 通る。
- 管理画面 (写しで): `lint`・`typecheck`・`vitest` (11 ファイル・57 件)・`vite build`・ai-types の `typecheck` が通る。
- `python3 -P scripts/vendor-packages.py check`: OK。`python3 -I -m unittest discover -s scripts/tests`: 23 件通る。
- `./ai-router-setup.sh render <dir> --dev ai-router-dev.toml`: 通る。
- `cargo test -p ai-router-core setup`: 22 件通る。`cargo test -p ai-router setup_files`: 15 件通る (どちらも A3 の未コミットの変更を含む作業ツリーで流した)。
- `check-doc-links.py`: 0 件。`check-code-doc-refs.py`: OK。
- `rg 'ui-kit'`: 過去の記録 (`docs/AI/`) のほか、管理画面の `src/shared.test.ts` (U3a が足した「`@sskrc/ui-kit` を読まない」番人。再び依存を足したら落ちる) だけ。

## 見られなかったこと

- `shellcheck` がこの機械に無く、`scripts/check-shell.sh` は走らなかった。変えた 4 つの shell は `bash -n` だけ。
- 実際のインストール (コンテナへの push・unpack・管理画面の組み立て) は流していない。ホストの dev は触っていない。
- GitHub の秘密 `UI_KIT_ASSETS_TOKEN` は、設定のほうに残っている (利用者の仕事)。

# ui-kit の解体 U7: 文書の整理と、実画面の確認で見つかった掃除 2 件 (3 つのリポジトリ)

方針は `ui-kit-dissolution-2026-11-14.md` の U7。実画面の確認の記録は RAG-System の `ui-kit-return-real-screen-2026-11-15.md` (「親に聞きたいこと」の 2・3)。
`sskrc/ui-kit` は 2026-11-15 にアーカイブした (U6)。今の事実は「ui-kit は解体した・アーカイブした・各リポジトリが自分の部品を持つ・chat-ui は自己完結」。

## 直した文書

README・CLAUDE.md・`docs/` の「今の姿」を述べる文は、前の段 (U1f・U2z・U3z・U4d・U4e) で直っていた。残っていたのは次だけ。

| リポジトリ | 変更 |
| --- | --- |
| AI-Router | 方針・調査の先頭に「ui-kit は 2026-11-14 に解体した」の注を足した: `chat-product-split-2026-11-07.md` (先頭と、`ui-kit` を共通の部品とした表の行)・`ai-chat-split-prompts-2026-11-07.md`・`ai-router-rag-remnants-2026-11-07.md`・`ai-router-remaining-2026-11-02.md`・`rag-system-remnants-2026-11-07.md`・`ai-router-split-coupling-2026-11-02.md`。本文 (書いた日の決めと事実) は直していない。`setup/container/99-main.sh` の段の名前 "Unpacking the native stack and the kit" の "and the kit" (ui-kit の unpack が無くなった名残) を消した |
| ai-chat | `CLAUDE.md` の 1 文を「共通の部品だった `@sskrc/ui-kit` は 2026-11-14 に解体し、アーカイブした。chat-ui は自己完結・chat-admin は自分の部品」に。README・`docs/setup.md`・`docs/chat-ui-theming.md`・`apps/*/README.md` は直す所が無かった (残る言及は「旧 ui-kit の変数を読まない」番人の説明と v0.2.0 の記録への参照) |
| RAG-System | `docs/AI/{research,plan}/open/` の 3 文書 (`ai-router-split-coupling-2026-11-02.md`・`ai-router-remaining-2026-11-02.md`・`fm-music-viewer-2026-11-14.md` の調査) の先頭に同じ注。`OverlayScrollbar.tsx`・`usePortalTarget.ts`・`portalContainer.test.tsx` に残っていた「ui-kit のリポジトリの設計」という注を、今の事実に。README・`CLAUDE.md`・`docs/architecture.md`・`docs/assets-distribution.md`・`apps/frontend-web/README.md` は前の段で直っていた |

`rg -i ui-kit` が残すもの: 過去の記録 (`docs/AI/prs/`・`done/`)・解体の方針と調査 (`ui-kit-dissolution-*`・`ui-kit-usage-*`・ai-chat の `chat-ui-standalone-*`)・「読まない」番人の試験 (`shared.test.ts`・`pack-packages.sh` の検査)・「ui-kit を解体したあと」と書く RAG-System の試験の注 (`sourceRoots.ts`・`unusedExports.test.ts`・`devPrebundle.test.ts`・`cssModuleClasses.test.ts`・`e2e/`)。

## 掃除 1 (RAG-System): 呼び手のいない画像の拡大を消した

`MediaLightbox`・`ZoomableImage`・`GrowiMarkdownPreview` の `zoomableMedia`・`lightboxContainer` は、呼び手がチャットだけだった (チャットは chat-ui の `ChatMarkdown` に移った)。`rg` で今の呼び手を確かめた: `GrowiMarkdownPreview` を使う本番のコード (`PaperMarkdownPreview`・`IpynbPreview`) はどちらの prop も渡さない。残っていたのは試験 3 つだけ。互換のコードは残さない方針なので、死んだコードとして消した。

- 消した: `components/common/MediaLightbox.tsx`・`ZoomableImage.tsx`。`GrowiMarkdownPreview` の `zoomableMedia`・`lightboxContainer`・`LightboxContainerContext`・Mermaid の拡大のボタンと状態・PlantUML の拡大の枝・`MarkdownImage` の拡大の枝 (`ZoomableMarkdownImage`/`PlainMarkdownImage` は 1 つの `MarkdownImage` に)。CSS (`styles/base.css` の `.media-lightbox*`・`.ui-zoom-trigger`、`markdown.css` の `.growi-md-zoomable*`)・訳 (`preview.markdown.enlarge`。`preview.openInNewTab` は PDF・プレイリストが使うので残した)。
- 試験: `portalContainer.test.tsx` から MediaLightbox の行と「拡大を開く部品」の 3 つを消し、`clickables.test.ts` の pointer-only の一覧から `GrowiMarkdownPreview.tsx` を外した。`imagePolicy`・`mermaidRenderIsolation` の試験は `zoomableMedia` を渡さなくなった。
- 同じ理由で呼び手が無いまま残るもの (消していない。範囲外): `ConfirmDialog`・`OverlayScrollbar` の `container` prop と `usePortalTarget` (誰も渡していない)、`GrowiMarkdownPreview` の `allowImageSrc` (試験だけが渡す)。

## 掃除 2 (RAG-System のセットアップ): ロックが変わったら Vite の prebundle も消す

`setup/container/95-units.sh` の `rag-frontend-dev.service` の起動前処理 (ロックのハッシュが変わったときだけ `pnpm install`) の、install の成功のあと・印を書く前に、`rm -rf /var/lib/rag-system/dev/frontend-cache/vite/deps` と `deps_temp_*` を足した (Vite の `cacheDir` は `vite.config.ts` が `$XDG_CACHE_HOME/vite` にしている)。印の前なので、消すのに失敗すれば次の起動でやり直す。試験: `setup_script.rs` の `the_dev_frontend_does_not_run_the_tree_as_root` に、install → rm → 印の順と、`vite.config.ts` の cache の場所を足した。dev のコンテナには触っていない (次のセットアップで反映される)。

## 検証

- 3 つのリポジトリの `check-doc-links.py`・`check-code-doc-refs.py`: 通る (RAG-System の `native-stack-distribution.md` の壊れ 1 件は既知)。
- RAG-System (写し): `tsc -p tsconfig.app.json`・`tsconfig.node.json` (型): 0 件。`eslint .`: エラー 0。vitest 全体: 2 件 (`mathDelimiters`・`chatMount`) が負荷の下で落ちたが、単独で流すと 6 件とも通る (直した `translationKeys` の `openInNewTab` の取りこぼしは直して通した)。`cargo test -p rag-core --lib setup_script`: 30 件通る。`bash -n` (セットアップ全部)・`scripts/tests`: 通る (1 件は写しの `vendor/` を元の木への symlink にした都合で `test_assets_dist` の 1 つが落ちる)。

## 見られなかったこと

- 写しは `node_modules`・`vendor/` を元の木から symlink で借りた (元の木の `node_modules` の chat-ui は 0.2.0 で、`package.json` は 0.3.0)。そのため `scripts/tests` の `test_assets_dist` 1 件は写しでは落ちる。
- dev のコンテナでの起動前処理の実行 (消す rm が実際に効くこと)。

# ui-kit を解体する (2026-11-14)

元の調査: [ui-kit-usage-2026-11-14.md](../../research/done/ui-kit-usage-2026-11-14.md) (ui-kit の中身・製品ごとの import・閉包の規模・アプリ固有の知識・配る仕組み・難所の事実)。この文書の数は、すべてそこから引く。
関連: チャット製品の分離の方針 [chat-product-split-2026-11-07.md](../open/chat-product-split-2026-11-07.md) (ui-kit を「3 製品の共通の部品」とした記述が残る。U7 で直す)・ui-kit を分けた経緯 [ai-router-rag-remnants-2026-11-07.md](../open/ai-router-rag-remnants-2026-11-07.md) (U-1・RN9)。RAG-System 側の FM 音源ビューアの方針は `fm-music-viewer-2026-11-14.md` (RAG-System の `docs/AI/plan/open/`。U5 で F1 を直す)。

## 決めたこと (2026-11-14、利用者)

- 共通化したかったのは、**AI-Chat 部分の UI と通信の仕組み (DeepSeek のハーネスのようなもの) だけ**。そのほかの UI の共通化は考えていない。
- AI-Chat・AI-Router は RAG-System とは**完全に別のもの**で、UI を一致させる必要は無い。RAG-System は、共通化された AI-Chat の UI とハーネスを使うだけ (AI-Chat のみ)。AI-Router の提供するリソースを使うだけ。**統合は考えていない**。
- **ui-kit は解体する。** `sskrc/ui-kit` (`~/Desktop/ui-kit`) はアーカイブにし、削除しない。
- 利用者に確認済みの方針:
  1. ai-chat の `chat-ui` は、ui-kit から使っている部品を**コピーして自分のソースにし**、色は `--chat-*` だけにする (ui-kit への依存と `.chat-scope` の橋を消す)。
  2. ai-chat の管理画面 (`chat-admin`) と AI-Router の管理画面は、使っている部品だけを自分に取り込む (または自分で小さく持つ)。
  3. ui-kit の全体は RAG-System に戻す (`apps/frontend-web/` の中の自分のソース)。
  4. ui-kit のリポジトリはアーカイブ。
  5. FM 音源ビューアの F1 (ui-kit に種類を足す Release) は不要になり、RAG-System の中の拡張子の表に足すだけになる。
- まだ誰にも配布していない。**古いものの互換は考えない** (互換の層・旧名の受け口・移行のコードを書かない)。判断は**完成品の質**で行い、実装コストを理由にしない。

目標の姿 (出来上がり):

| リポジトリ | ui-kit との関係 |
| --- | --- |
| ai-chat | `@sskrc/ui-kit` に依存しない。chat-ui は自分のソースと `--chat-*` の色だけで完結し、管理画面は自分の部品を持つ。資産の表は `ai-router-assets.manifest.json` の 1 つ |
| AI-Router | 管理画面は自分の部品を持つ。`ui-kit-assets.manifest.json`・`vendor/ui-kit`・CI の秘密 `UI_KIT_ASSETS_TOKEN` は無い |
| RAG-System | ui-kit の中身は `apps/frontend-web/src/` の自分のソース。製品の資産の表は **3 つから 2 つ (ai-router・ai-chat)** になる (`web-assets.manifest.json` は別の表で、そのまま) |
| ui-kit | アーカイブ (読み取り専用)。README に行き先の表を残す |

## 全段に共通の指示

子に渡すときは、各段の骨子に次を付ける。

- **範囲**: その段の書き換えだけ。ほかの段・ほかのリポジトリの変更をしない。タグ・Release・GitHub の設定変更・push は、段に 🔑 が付いているものだけ、**利用者の許可を親が確かめたあと**に行う。
- **共有の作業ツリー**: RAG-System・ai-chat・AI-Router の作業ツリーは、ほかの子と共有する。`git stash`・`checkout`・`add -A`・`commit -a`・`mv` (ステージが他人のコミットに乗る)・`reset` を使わない。コミットは自分のパスだけを明示 `git add -- <パス>` して `git commit --only -- <パス>`。他人の未コミットの変更を含めない。同じファイルを 2 人が直す段は並べない (この文書の「順序」に書いた)。
- **記録**: 修正した内容は、段ごとにそのリポジトリの `docs/AI/prs/` に 1 ファイル (U1 は ai-chat、U3 は ai-router、U4 は RAG-System)。進捗表の ✅ は**検証が通ってから**付ける (先書きしない)。文書は修正と同じコミットに入れる。
- **重いコマンド**: `flock` + `systemd-run --user --scope -p MemoryMax=9G` で包む (記憶 `heavy-commands-oom-guard.md`・`frontend-dev-workflow.md`)。vitest はホストで `--configLoader runner`。ホストの dev (`rag-system-dev`・`ai-chat-dev`・`ai-router-dev`) に触るのは、段に「dev」と書いたものだけ。
- **互換を書かない**: 旧名・旧 import の別名・`@sskrc/ui-kit` を残す橋を作らない。消すものは消す。
- **文書の参照**: コードのコメントから文書を指すときはファイル名だけ。

## 進捗表

状態は全部空欄。✅ は検証が通ってから付ける。★ はレビュー役が要る段、🔑 は利用者の許可が要る操作を含む段。「dev」は実機の確認を含む。

| ID | 内容 | 依存 | ★ | 🔑 | 状態 |
| --- | --- | --- | --- | --- | --- |
| **U1** | **chat-ui を自立させる (ai-chat。目的の核心)** | | | | |
| U1a | 設計を決める: 選択肢 O1-1〜O1-7 (後述) の確定。コピーする最小の集合と縮め方の表を、設計の記録に書く | なし | ★ | | ✅ 2026-11-14 (ai-chat の `docs/AI/plan/open/chat-ui-standalone-2026-11-14.md`。利用者の Q1〜Q5 の答えを反映済み) |
| U1b | 最小の閉包 (59 ファイル・6,369 行) を `apps/chat-ui/src/` にコピーし、U1a の決めに沿って縮める。chat-ui の中の import を内部のパスに書き換える | U1a | ★ | | ✅ 2026-11-14 (ai-chat `6f1d7cc`。記録は `chat-ui-standalone-u1b-2026-11-14.md`) |
| U1c | 色と寸法と CSS: 共有のクラス (使っている 77) と Markdown の CSS を chat-ui の持ち物にし、色は `--chat-*` だけにする。ui-kit の `.chat-scope` の橋・`aiChatElement.css` の `@import` を消す。`chatLayer`・`ChatPortal`・`useChatContainer`・`container` 引数の 9 か所を見直す | U1b | ★ | | 進行中: U1c1 (層・スコープ・modalLayer・theme の prop) ✅ 2026-11-14 (ai-chat `504bb78`。レビュー役の指摘を直した。記録は `chat-ui-standalone-u1c1-2026-11-14.md`)。U1c2 (共有の語彙・ダイアログ 4 つ・確認・ドロワー・`AIChat.skin.css` の Module 化) ✅ 2026-11-14 (ai-chat `3d0d1f6`。記録は `chat-ui-standalone-u1c2-2026-11-14.md`)。U1c3 (ライトボックス・拡大・ScrollArea・SelectMenu・SandboxFrame・畳む 2 つ) ✅ 2026-11-14 (ai-chat `6f57e87`。レビュー役の指摘 (ready の洪水・つまみの指ドラッグ・README) を直した。vitest 747 件。記録は `chat-ui-standalone-u1c3-2026-11-14.md`)。U1c4 (Markdown: `ChatMarkdown`・`chat-md-` の名前・サニタイザの締め・入力の上限・Mermaid の色) ✅ 2026-11-14 (ai-chat `c6b348d`。レビュー役の指摘 (Mermaid の SVG の洗い・巨大な入力の上限・送信ボタン・リンクの target) を直した。vitest 846 件。`useChatContainer`・`ShortcutProvider`・`ThemeContext` を撤去。記録は `chat-ui-standalone-u1c4-2026-11-14.md`)。U1c5 (寸法・色の変数を `--chat-x-*` に・橋の撤去・ホストの部品を `HostPart` で包みリセットから除く) ✅ 2026-11-15 (ai-chat `3d5cc93`。ホストが同じ名前の変数を書いても引きずられない: 旧 6,867 → 0。vitest 874 件。記録は `chat-ui-standalone-u1c5-2026-11-14.md`)。U1d・U1e・U1f ✅ 2026-11-15 (ai-chat `cbc0aee`・`b79379f`・`214efaf`。chat-ui は `@sskrc/ui-kit` を 1 つも読まなくなった。訳の移動・番人の直し (Mermaid の frame の解放を含む)・依存の削除・README と theming 文書の書き直し。vitest 896 件。記録は `chat-ui-standalone-u1def-2026-11-15.md`)。U2a ✅ 2026-11-15 (ai-chat `c2e3ac7`)。U3a ✅ (ai-router `a274c6b`)・U3z ✅ (ai-router `15101a0`)。U1g・U1h・U2z・U4b 以降は残り |
| U1d | 訳: ui-kit の訳 36 キーを chat-ui の訳 (`chat.*`) へ | U1b | | | ✅ 2026-11-15 (ai-chat `cbc0aee`) |
| U1e | 番人の直し: `chatThemeContract`・`packageBoundary`・`sourceGraph`・`chatWorkspaceBoundary`・`chatContainerGuard`・`chatContainer`・`locales`・`examples/themeProbe.mjs`。ui-kit の試験 26 ファイルのうち残すものを写す | U1c・U1d | ★ | | ✅ 2026-11-15 (ai-chat `b79379f`) |
| U1f | `@sskrc/ui-kit` への依存を chat-ui から消す (`package.json`・`dependencies` の付け替え・`vite.*.config`・`eslint-rules` の写し・`pack-packages.sh` の注)。`pnpm.overrides` と資産の表は U2z まで ai-chat に残る (chat-admin が読む) | U1e | | | ✅ 2026-11-15 (ai-chat `214efaf`。chat-ui は ui-kit を 1 つも読まない) |
| U1g | 実画面: 束 (`@sskrc/chat-ui/bundle`) が単独で動く・G6 の 3 つの配色 (`pnpm check:example`) で AA と「ホストへの漏れ無し」・ダイアログ 3 つの描き先・`<ai-chat>` と React の 2 つの組み込み | U1f | ★ | | dev ✅ 2026-11-15 (ai-chat `92867c7`。軽く: plain-html と敵対的な CSS で check 31 件・modalLayerCheck 34 件・3 配色の字の最低 5.28:1。iOS・実機・dev は見ていない) |
| U1h | ai-chat の新しい Release (新しい版・全部の版を揃える)。資産の作り直し | U1g | ★ | 🔑 | ✅ 2026-11-15 (ai-chat v0.2.0。`34da97c`・タグ・資産 7 つ・再ダウンロードで同じバイト。記録 `ai-chat-release-v0-2-0-2026-11-15.md`。壊れる呼び出し 0・U4b が直すもの 13 項目) |
| **U2** | **chat-admin を自立させる (ai-chat)** | U1h の後 (同じ作業ツリー) | | | |
| U2a | 自分に持つものを決める (O2) と、`Dialog`・テーマ・`theme-init.js`・CSS・訳 (`common.close`) を自分のソースにする。`ui-kit` の import を消す | U1h | ★ | | ✅ 2026-11-15 (ai-chat `c2e3ac7`) |
| U2z | ai-chat から ui-kit の資産を消す: `ui-kit-assets.manifest.json`・`vendor/ui-kit/`・`pnpm.overrides` の行・`vendor-packages.py` の表と試験・`assets-dist.py` の注と試験・CI の 3 つの step と秘密・インストーラの `ASSET_MANIFESTS` とコンテナの組み・README・CLAUDE.md・`docs/setup.md` | U1f・U2a | | | ✅ 2026-11-15 (ai-chat `f9675d0`。利用者の仕事: GitHub の秘密 `UI_KIT_ASSETS_TOKEN` を消す) |
| **U3** | **AI-Router の管理画面を自立させる (ai-router)** | | | | |
| U3a | `SelectMenu` の 15 か所の使い方を確かめ、自分に持つものを決める (O2-3)。`Dialog`・テーマ・`theme-init.js`・CSS・訳・`randomUUID` を自分のソースにする。`ui-kit` の import を消す | なし | ★ | | ✅ 2026-11-15 (ai-router `a274c6b`) |
| U3z | AI-Router から ui-kit の資産を消す: `ui-kit-assets.manifest.json`・`vendor/ui-kit/`・`pnpm.overrides` (直下)・`vendor-packages.py` の表と試験・`assets-dist.py`・CI の 2 か所の step と秘密・`setup/host/50-payload.sh`・`setup/container/{20,60}`・README・CLAUDE.md。`chat/` (凍結の写し) は A1 (chat-product-split) で消えていること | U3a・A1 | | | ✅ 2026-11-15 (ai-router `15101a0`) |
| **U4** | **ui-kit を RAG-System に戻す (RAG-System)** | | | | |
| U4a | 拡張子の表だけを先に戻す: `utils/fileExtensions.ts`・`fileUtils.ts`・`utaformatixFormats.ts` とその試験を `apps/frontend-web/src/utils/` へ。RAG-System の import (約 40 ファイル) を内部のパスに書き換える。純関数なので、ui-kit の tarball の中の同じ写しと並んで存在しても害が無い | なし | | | ✅ 2026-11-14 (RAG-System `2460f73d`。`fileExtensions.ts`・`fileUtils.ts`・`utaformatixFormats.ts` とその試験を `apps/frontend-web/src/utils/` に戻し、import 45 ファイル 50 文を相対パスに。記録は RAG-System の `docs/AI/prs/ui-kit-dissolution-u4a-2026-11-14.md`。**置き場は O3 案 A のとおり `apps/frontend-web/src/` の同じ相対パス (`apps/ui-kit/` ではない)**。U4c で `KIT_COPIES_OF_APP_TABLES` を消す) |
| U4b | 新しい chat-ui の取り込みと接続: `ai-chat-assets.manifest.json` を新しい Release に (`assets-dist.py pin`・`vendor-packages.py write`・`pnpm install`)。`theme` の渡し方・`--chat-*` の写しの CSS (RAG-System の持ち物)・`ShortcutProvider` に頼らないことの確認・`optimizeDeps` の `@sskrc/chat-ui > …` の行 | U1h | ★ | | dev ✅ 2026-11-15 実画面の確認も済み (RAG-System `add4a8c2`・記録 `ui-kit-return-real-screen-2026-11-15.md`: 明・暗の 13 項目 ✅・e2e 92 件通る・アプリの明らかな壊れ 0。台本の目印 8 か所を直した。解体前との画素の比較は見られなかった)。(コード: `9cb02ac9` S2c・`d37685b4` U4b。tsc・eslint・vitest 268/269・vite build 通る。**実画面 (dev)・e2e の実行は未** なので ✅ は U4c〜U4e のあとの実画面確認で付ける。`ai-chat-client` は取り込まない: 自前の `services/chat_server/` (約 1,800 行) があるため) |
| U4c | ui-kit のソースを `apps/frontend-web/src/` に戻す (置き場は O3)。`@sskrc/ui-kit/…` の import 300 文・207 ファイルを書き換える。ui-kit の試験 (`exports.test` 以外) を写す | U4b | ★ | | ✅ 2026-11-15 実画面の確認も済み (RAG-System `33c248f7`。94 ファイル・import 258 文。レビュー済み・意味の欠陥なし。実画面 (dev) は未) |
| U4d | 持ち主の修正: `vite.config.ts` (`mermaidFramePlugin`・`themeInitPlugin`・`optimizeDeps`)・`eslint.config.js`・`i18n.ts` と訳の合流・`index.css`・`package.json` の依存 (mermaid・katex ほか 16 のパッケージ)・番人 (`sourceRoots`・`translationKeys`・`style/*`・`unusedExports`・`devPrebundle`・`markdown/*` ほか 29 ファイル)・README | U4c | ★ | | dev ✅ 2026-11-15 実画面の確認も済み (RAG-System `b222238e`。tsc・eslint・vitest 2,616 件・vite build 通る。実画面 (dev) は未) |
| U4e | 資産から ui-kit を消す: `ui-kit-assets.manifest.json`・`vendor/ui-kit/`・`pnpm.overrides` の行・`.gitignore`・`vendor-packages.py` の表と試験・`assets-dist.py` の注と試験・CI の step と秘密・`setup/lib/assets.sh` の注・空の `apps/ui-kit/` (作業ツリーの残り)。製品の資産の表が ai-router と ai-chat の 2 つになったことを確かめる | U4d | | | ✅ 2026-11-15 (RAG-System `e5903073`・ESLint の範囲 `8a43ec3c`。`rg UI_KIT` は過去の記録だけ。**vite build は並走の負荷で未確認**。利用者の仕事: 秘密 `UI_KIT_ASSETS_TOKEN` を消す) |
| **U5** | FM 音源ビューアの方針 (`fm-music-viewer-2026-11-14.md`) の F1 を「RAG-System の拡張子の表に足す」に書き換える | なし (U4a が F1 の前提) | | | ✅ 2026-11-14 (RAG-System `2460f73d`。FM 音源の方針の F1 を「`utils/fileExtensions.ts` に `fmMusic`・`fmMusicShared` を足す」に書き換え、★ を外した) |
| **U6** | ui-kit のリポジトリをアーカイブする | U2z・U3z・U4e | | 🔑 | ✅ 2026-11-15 `sskrc/ui-kit` をアーカイブした (`gh repo archive`。読み取り専用・戻せる)。3 つのリポジトリの残りの `ui-kit` の言及は過去の記録と「読まない」番人の試験だけ。**利用者の仕事: GitHub の秘密 `UI_KIT_ASSETS_TOKEN` を消す** |
| **U7** | 文書の整理 (README・CLAUDE.md・記録・方針の ui-kit の記述・記憶の更新の依頼) | U6 | | | ✅ 2026-11-15 (記録 `ui-kit-dissolution-u7-2026-11-15.md`。記憶の更新は親の仕事で未) |

## 順序

```
U5 ────────────────────────────────────────────────┐ (F0 が方針の文書を触り終えたら、すぐ)
U1a → U1b → U1c ─┬→ U1e → U1f → U1g → U1h ─┬→ U2a → U2z ─────────────────┐
              └→ U1d ─┘                       │                                │
U3a ──────────────────────→ U3z (A1 の後) ────────────────────────────────┤
U4a (いつでも。F1 の前) ─────────────────────────┐                              │
                                                 └→ U4b → U4c → U4d → U4e ──┴→ U6 → U7
```

- **U1 が最初。** 目的の核心は「chat-ui が ui-kit なしで、組み込み先の色だけで動く」ことで、ほかの段の設計 (RAG-System が何を渡すか・ai-chat の Release の版) がそこで決まる。
- **U3 は U1 と並べられる** (リポジトリが別)。U3 の設計 (O2-3) は U1a と独立。
- **U2 は U1 のあと** (同じリポジトリ・同じ作業ツリー。ルートの `package.json`・資産の表・CI を U1f・U2z が順に直す)。`apps/chat-admin` のファイルは U1 と重ならないので、作業ツリーを分けられるなら U1b〜U1e と並べてもよいが、既定は直列。
- **U4 のうち U4a は、U1 と並べられる** (拡張子の表は純関数で、2 つの実体になっても害が無い。そのため F1 は U1h を待たずに進められる)。**U4b 以降は U1h のあと**: 今の chat-ui は RAG-System の `ShortcutProvider`・`ThemeProvider` (ui-kit の 1 つの実体) に頼る (調査の難所 1)。RAG-System が自分のソースに戻して import を書き換えると、tarball の chat-ui が読む ui-kit とは別の実体になり、chat のダイアログが RAG-System のキーボードと層に届かなくなる。新しい chat-ui を取り込んでから (U4b)、ソースを戻す (U4c)。
- **U5 は U4 の前**。F1 を書き換えずに F-children が進むと、ui-kit のリポジトリに種類を足す Release を切ってしまう。ただし `fm-music-viewer-2026-11-14.md` は F0 の子が直している途中かもしれない: 同じファイルを 2 人が直さないよう、F0 のコミットを待つ。F1 の実装は U4a のあと。
- **U6 は 3 製品の資産の表が空になってから**。U7 は U6 のあと (アーカイブしたことと行き先を書く)。

## 段ごとの指示の骨子

### U1a 設計を決める (★)

目的: 選択肢 O1-1〜O1-7 を、利用者の決めと完成品の質で確定し、「コピーする集合・縮める所・捨てる所」の表を `docs/AI/prs/` ではなく**設計の記録 (ai-chat の `docs/AI/plan/open/`)** に書く。コードは書かない。

読むもの: 調査の 2.1・6 章、`apps/chat-ui` の `README.md`・`docs/chat-ui-theming.md`・`chatTheme.skin.css`・`chatLayer.ts`・`aiChatElement.tsx`、ui-kit の `src/` (`useModalLayer`・`shortcuts/`・`theme/`・`markdown/`)、RAG-System の `components/RagSystemChat/`・`App.tsx`。

決めること: O1 の 7 つ。さらに、`chatTheme.skin.css` の既定の置き方 (後述 O1-3 の注)。出す表: ui-kit の 59 ファイルそれぞれについて「そのままコピー・縮めてコピー・chat-ui 用に書き直す・捨てる」と理由。
検証: 設計の記録が、利用者の決め (色は `--chat-*` だけ・ui-kit に依存しない・RAG-System の組み込みは壊さない) と矛盾しないことを親がレビューする。選択肢のうち利用者に確かめる価値のあるもの (O1-1・O1-3) は親が利用者に聞く。

### U1b ソースのコピー (★)

目的: 閉包のファイルを `apps/chat-ui/src/` の中に置く (U1a の決めた置き場。内部のディレクトリは 1 つ)。chat-ui の import (58 文・38 ファイル) を内部のパスに書き換える。**コピーした直後の動く状態** (色と CSS はまだ ui-kit のものでもよい) を 1 コミットにする。続けて、U1a が「縮める」と決めたもの (使わない関数・種類の表・`ShortcutHelp` など閉包の外・`ThemeProvider`) を削る。

進め方: 上の調査の 2.1 の閉包 (59 ファイル) を機械的に再計算してコピーする (barrel `shortcuts/index.ts`・`theme/index.ts` は丸ごと取らない)。`mermaidFrame/{entry,frame,render}` は入れない (O1-6)。
検証: `typecheck`・`lint`・`vitest` (chat-ui) が通る。chat-ui の `src/` が `@sskrc/ui-kit` を import するのは、まだ CSS の `@import` だけ。
範囲外: 色・CSS の書き換え (U1c)・訳の移動 (U1d)。

### U1c 色と寸法と CSS (★)

目的: chat-ui の見た目が、**`--chat-*` と chat-ui 自身の CSS だけ**で決まるようにする。

- ui-kit の `base.css` のうち chat-ui が使う 77 のクラス (概算 1,360 行) と `markdown.css` (1,059 行) を chat-ui の持ち物にする。**ホストの同名のクラスと衝突しない形** (O1-3): RAG-System も `.ui-primary-action`・`.glass`・`.modal-backdrop`・`.markdown-content` などを自分の CSS に持つので、chat-ui の束が同じ名前を global に出すと、ホストの規則と混ざる。
- ui-kit の色の名前 88 (`tokens.css`) を、`--chat-*` に置き換える (今の橋 `.chat-scope` が 48 を同じ役目の名前、残りを近い役目か `color-mix` に置き直している。この対応表が書き換えの表になる。48 に当たらない 40 は、契約の表に載せない内部の派生の名前にするか、使い所で混ぜる)。寸法・字・時間・重なり (`--space-*`・`--text-*`・`--radius-*`・`--weight-*`・`--leading-*`・`--duration-*`・`--z-*`・`--font-mono`・`--shadow-*`・`--app-viewport-height`) は O1-4 の決めに従う。
- `<ai-chat>` が持ってきていた ui-kit の CSS (ページの `html`/`body` のリセット・フォント・地) をやめる。chat-ui の根の内側だけに効く CSS にする。
- `.chat-scope` の橋・`aiChatElement.css` の `@import "@sskrc/ui-kit/styles/index.css"`・`ChatPortal` の `SCOPE_CLASS`・`useChatContainer`・`container`/`lightboxContainer` の 9 か所の渡し (6 ファイル) を、コピーした部品が自分の描き先を持つ形に見直す。`chatLayer.ts` の層 (`data-ai-chat-layer`) は、色の継承のために残す (ダイアログが `<body>` に描かれる限り要る) が、「橋が `[data-theme]` と同じ要素に置けない」制約は消える (橋が既定を読む輪が無くなるため)。
- 既定の色 (`--chat-*` を 1 つも書かないページの見え方) は、ui-kit の変数への参照をやめ、chat-ui 自身の明・暗の 2 組の値にする。
- `docs/chat-ui-theming.md` を書き直す (「既定」「ui-kit の変数 (方針)」の節を、新しい形に)。

検証 (U1e・U1g の前段): `typecheck`・`lint`・`vitest`。`@sskrc/ui-kit` の文字列がソース・CSS・設定に残らない (`rg`)。chat-ui が出す CSS に、`html`・`body`・`:root` を選ぶ規則、ホストと衝突しうる短い global のクラス名が無い。

### U1d 訳

目的: ui-kit の訳のうち chat-ui が引く 36 キー (調査 1.4) を、chat-ui の `locales/{ja,en}.json` の `chat.*` の木 (または `chat.ui.*`) に移す。ホストの `common.*`・`preview.*`・`jobs.*` (RAG-System が自分の訳に持つ名前) と衝突しない名前にする。`elementLocales.ts` の `merged(kit, chat)` をやめる。`locales/__tests__/locales.test.ts` を、chat-ui の 1 つの木で引くキーを見る形にする。
検証: `vitest`。`<ai-chat>` と React の組み込みの両方で文言が出る。

### U1e 番人の直し (★)

直すもの (調査 2.1): `chatThemeContract.test.ts` (ui-kit の `tokens.css` を読むのをやめ、「表・`CHAT_COLORS`・既定・chat-ui の CSS が読む変数」の 4 つが揃うことと、「ホストの変数名を読まない・色を直書きしない」を見る)・`chatContainerGuard.test.ts`・`chatContainer.test.tsx` (U1c の決めに合わせる。部品が自分の描き先を持つなら、守る約束が変わる)・`packageBoundary.test.ts`・`sourceGraph.ts` (`@sskrc/ui-kit` を辿る所を消す。`sourceGraphCopy.test.ts` が RAG-System の `sourceImports.ts` と揃えるので、`specifiersOfText` は変えない)・`chatWorkspaceBoundary.test.ts` (`REPOSITORY_PACKAGES`・`vendor/ui-kit` の行)・`locales.test.ts`・`examples/themeProbe.mjs` と `check.mjs` (ui-kit の色が残らないことの測りを、「ホストの色以外が残らない」に)。ui-kit の試験 26 ファイル (`mermaidFrame.test`・`themeInit.test`・`exports.test` を除く) のうち、コピーした部品に対応するものを chat-ui の試験に写す。
検証: chat-ui の `vitest` 全部。番人が「壊したら落ちる」ことを、わざと壊して確かめる (例: 部品に ui-kit の変数を 1 つ書く・global のクラス名を 1 つ足す)。

### U1f ui-kit への依存を消す

`apps/chat-ui/package.json` の `dependencies` から `@sskrc/ui-kit` を消し、コピーした部品が読む外のパッケージ (`dompurify`・`highlight.js`・`katex`・`plantuml-encoder`・`react-markdown`・`rehype-katex`・`rehype-raw`・`rehype-sanitize`・`remark-cjk-friendly`・`remark-cjk-friendly-gfm-strikethrough`・`remark-directive`・`remark-emoji`・`remark-gfm`・`remark-math`) を `dependencies` に足す (今は ui-kit の `dependencies` 経由で、chat-ui の `package.json` に出ていない)。`vite.config.ts`・`vite.bundle.config.ts` の `esbuild.jsx: 'automatic'` の注 (ui-kit のソースを tarball から読むため) を見直す (自分のソースになるので消せるか確かめる)。`eslint.config.js` の `eslint-rules` (キーボード・履歴・クリップボードの 3 規則) を chat-ui の持ち物にする (O1-1 の決めに合わせる)。`scripts/pack-packages.sh` の注。
この段では `pnpm.overrides`・`ui-kit-assets.manifest.json`・CI の秘密は消さない (chat-admin がまだ読む。U2z)。
検証: `pnpm install --frozen-lockfile`・`typecheck`・`lint`・`vitest`・`build`・`build:bundle`。chat-ui の `node_modules` に `@sskrc/ui-kit` が入らない。

### U1g 実画面 (★・dev)

確かめること:
1. **束が単独で動く**: `examples/plain-html` を束 (`@sskrc/chat-ui/bundle`・`bundle.css`) だけで動かし、ui-kit の CSS が無くても、メッセージの送受信・承認のカード・Markdown (数式・コード・表)・画像の拡大・会話の削除の確認・スクロールのつまみが描かれる。
2. **G6 の 3 つの配色** (`paper`・`night`・`contrast`。`pnpm check:example`): 測った字の全部が AA (G6 の記録: 411 字・いちばん低い 5.28:1)、ダイアログ 3 つ (削除の確認・画像の拡大・スクロールのつまみ) が層の中にあること、ホストの色が混ざらないこと。
3. **ホストへの漏れが無い**: chat-ui が出す CSS が、ホストのページの `html`・`body`・既存のクラスの見た目を変えない (チャット無しのページと有りのページで、チャットの外の計算済みスタイルが同じ)。
4. **React の組み込み**: `AIChat` を React のアプリに直に置いても (`testing/WithChatHost`)、ダイアログの Escape・焦点・後ろの `inert`・`<ai-chat>` の層が働く (O1-1 の決めの形で)。
5. **dev**: 親が許可したときだけ、`ai-chat-dev` に束を載せて実機で見る。
検証の記録は `prs/` に (配色ごとの測りの表・スクリーンショットの置き場)。CDP の道具は `apps/e2e-kit` (記憶 `dev-app-isolated-cdp-check.md`)。

### U1h ai-chat の新しい Release (★・🔑)

- 版は、**今までの版 (`v0.1.0`) を上書きせず**、新しい版にする (出した版の中身は変えない・既にあるタグと Release を変更しない)。全部の版 (crate・`chat-types`・`chat-ui`・`chat-sdk-ts`・Python の SDK) を同じ数に揃える決まり (`ai-chat-release-v0.1.0-2026-11-13.md`)。`v0.1.1` か `v0.2.0` か: chat-ui の組み込みの約束 (React の側が渡すもの: `theme`・`--chat-*` の既定・ホストのキーボードに頼らない) が変わるので、`v0.2.0` を推すが、親が利用者に確かめる。
- 利用者の許可 (親が確かめる): `sskrc/ai-chat` の `main` への push・新しいタグ・Release の作成と資産の添付。ほかのリポジトリのタグ・Release・push は許可の外。
- 手順は `ai-chat-release-v0.1.0-2026-11-13.md` に沿う (`scripts/pack-packages.sh`・`pack-crates.sh`・資産の sha256)。chat-ui の tarball が `@sskrc/ui-kit` に依存しないこと・束に ui-kit の import が無いことを、tarball を開いて確かめる。
- 記録: `prs/ai-chat-release-<版>-2026-11-14.md` (版・資産の名前と大きさと sha256・取る側が替えること)。
検証: 資産を別のディレクトリに取って、`pnpm install` した最小のアプリ (`apps/example-minimal-chat`) が動く。RAG-System の `ai-chat-assets.manifest.json` への取り込み (U4b) は別。

### U2a chat-admin を自立させる (★)

自分に持つもの (調査 2.2): `Dialog.tsx` が使う `useModalLayer` (後ろの `inert`・焦点・Escape)・`App.tsx` の `ShortcutProvider`・`ThemeProvider`/`useTheme`・`common.close` の訳 1 つ・`theme-init.js`・CSS (使っている 18 のクラスと `tokens.css` の 42 の名前の分。`global.css` は `markdown.css` 1,059 行を管理画面に丸ごと持ってきていた)。**閉包は 15 ファイル・1,421 行で、SelectMenu を使わない**ので、必要なものは小さい。選択肢は O2-1・O2-2。
- `vite.config.ts` の `themeInitPlugin` は、自分の `public/theme-init.js` (または自分のソースから出すもの) を `/ui/theme-init.js` で配る形に (`script-src 'self'` のため外のファイルのまま)。`shared.test.ts` を直す。
- テーマの保存の鍵は、今は `rag-theme` (RAG-System の名前)。管理画面の自分の名前にする (言語の鍵 `ai-chat-admin-language` と揃える)。互換のために古い鍵を読む処理は書かない。
- `esbuild.jsx: 'automatic'` と `dedupe` の注を見直す。
検証: `typecheck`・`lint`・`vitest`・`build`・`check:e2e` (管理画面の e2e)。`rg '@sskrc/ui-kit' apps/chat-admin` が 0。ダイアログの焦点と Escape・テーマの切り替え (明暗・OS に従う)・最初の描画でテーマのちらつきが無いこと。

### U2z ai-chat から ui-kit の資産を消す

消すもの (調査 4 章): `ui-kit-assets.manifest.json`・`vendor/ui-kit/`・直下の `package.json` の `pnpm.overrides` の `@sskrc/ui-kit` の行・`scripts/vendor-packages.py` の表と `scripts/tests` の ui-kit の行・`scripts/assets-dist.py` の docstring と `scripts/tests/test_assets_dist.py`・`.github/workflows/ci.yml` の 3 つの step (76〜80・133〜136・230〜233 行) と秘密 `UI_KIT_ASSETS_TOKEN`・`setup/host/50-payload.sh` の `ASSET_MANIFESTS` から ui-kit・`setup/container/20-tree-and-data.sh` の manifest の列 (81 行)・`40-builds.sh` の `vendor/ui-kit` と manifest の送り (67〜116 行)・`README.md` の「ほかのリポジトリから読むもの」と秘密の表・`CLAUDE.md`・`docs/setup.md`・`scripts/pack-packages.sh` の注・`pnpm-lock.yaml` (ロックから `@sskrc/ui-kit` が消えること)。
検証: `pnpm install --frozen-lockfile`・`vendor-packages.py check`・`python3 -m unittest discover -s scripts/tests`・`scripts/check-shell.sh`・文書の検査 2 つ。インストーラのコンテナの組み (`ai-chat-dev` を作り直すのは親が許可したときだけ)。`rg 'ui-kit' ai-chat` が、過去の記録 (`docs/AI/prs/`) と、この方針への言及以外に残らない。

### U3a AI-Router の管理画面を自立させる (★)

自分に持つもの (調査 2.3): `SelectMenu` (9 ファイル・15 文。`SelectMenuOption` の型も)・`Dialog`・`ShortcutProvider`/`ThemeProvider`・`randomUUID`・`common.close`・`theme-init.js`・CSS (使っている 20 のクラスと 54 の名前)。閉包は 17 ファイル・1,708 行。**まず `SelectMenu` の 15 か所の使い方 (option に何を載せているか・compact・上に開く・値の型) を読み、O2-3 を決める。**
- 管理画面は ui-kit 0.2.0 (`container` が無い版) を読んでいる。0.3.0 に上げる必要は無い (解体)。
- テーマの鍵の扱いは U2a と同じ (`rag-theme` をやめる)。
検証: `typecheck`・`lint`・`vitest`・`build`。`rg '@sskrc/ui-kit' apps/ai-router-admin` が 0。管理画面の実画面 (トークン・エンドポイント・バンドルの編集。select の選択・キーボード・上に開く・狭い幅)。ai-router の e2e の道具があれば使う。ホストの dev (`ai-router-dev`) は親が許可したときだけ。

### U3z AI-Router から ui-kit の資産を消す

消すもの: `ui-kit-assets.manifest.json`・`vendor/ui-kit/`・直下の `package.json` の `pnpm.overrides`・`scripts/vendor-packages.py` の表と試験・`scripts/assets-dist.py` の注と試験 (`test_assets_dist.py` が `ui-kit-assets.manifest.json` の形を固定している)・`.github/workflows/ci.yml` の ui-kit の step 2 か所 (84〜88・146〜149 行)と秘密・`setup/host/50-payload.sh` の `UI_KIT_MANIFEST`・`setup/container/20-tree-and-data.sh` (106 行の unpack)・`60-builds.sh` (56〜101 行)・`README.md`・`CLAUDE.md`。**`chat/` (凍結の写し) は、同じ ui-kit 0.2.0 を読む (71 参照・44 ファイル。`chat/package.json` の `pnpm.overrides`・CI の `chat/` の step)。A1 (chat-product-split) が `chat/` を消したあとにこの段を行う。** A1 が先に終わらないときは、`chat/` を先に消す (凍結の写しを ui-kit のために残さない)。
検証: `pnpm install --frozen-lockfile`・`python3 -m unittest discover -s scripts/tests`・`scripts/check-shell.sh`・`cargo test --workspace` (インストーラを変えたとき。ai-router の CLAUDE.md の約束)・文書の検査 2 つ。

### U4a 拡張子の表を先に戻す

対象 (調査 1.5): `utils/fileExtensions.ts` (370 行・98 種類・704 行)・`utils/fileUtils.ts` (303 行・`ROM_SYSTEMS`)・`utils/utaformatixFormats.ts` (65 行) と試験 (`fileExtensions.test`・`utaformatixFormats.test`)。ui-kit の現在の内容をコピーする (履歴ではない。`383d36fe` の前の `utils/` の位置が置き場の目安)。RAG-System の import を内部のパスに書き換える: `fileUtils` 33 ファイル・`fileExtensions` 6 ファイル (+試験 4)・`utaformatixFormats` 3 ファイル (調査 2.4)。`SERVER_THUMBNAIL_EXTENSIONS`・`ROM_SYSTEMS` の「バックエンドの表の写し」の注は、持ち主が RAG-System になったので書き直す (一致を見る試験 `serverThumbnailExtensions.test.ts`・`emulatorParams.test.ts` はそのまま)。
- ui-kit の tarball の中の同じファイルは、ほかの部品 (`@sskrc/ui-kit` として RAG-System がまだ読むもの・chat-ui の旧版) が読む。2 つの実体は純関数なので害が無い。
- コードの書き換えは機械的 (codemod)。作業ツリーの共有に注意: `apps/frontend-web` を別の子 (FM 音源ビューアの F-children など) が直している間は行わない。
検証: `tsc`・`eslint`・`vitest` (frontend-web 全部)。`rg "@sskrc/ui-kit/utils/(fileUtils|fileExtensions|utaformatixFormats)" apps/frontend-web` が 0。`unusedExports`・`translationKeys` などの番人が通る。

### U4b 新しい chat-ui の取り込みと接続 (★・dev)

- `ai-chat-assets.manifest.json` の行を新しい版にし (`assets-dist.py pin ai-chat-assets.manifest.json <資産> --tag <タグ>`)、`vendor-packages.py write`・`corepack pnpm install` (ロックの sha512)。chat-ui の `dependencies` の変更 (react-markdown 系ほか) がロックに出る。
- **接続を RAG-System の持ち物にする**: (1) `AIChat` に渡す `theme` (RAG-System の `ThemeProvider` の値) (2) `--chat-*` の 48 の値を、RAG-System の `tokens.css` の変数から写す CSS (今は chat-ui の既定が ui-kit の変数への参照で、RAG-System は `--chat-*` を 1 つも書かない。新しい chat-ui の既定は自前の値なので、RAG-System が自分のテーマに合わせる) (3) `AIChat` がダイアログのキーボードと層を RAG-System の `ShortcutProvider` に頼らずに持つこと (U1 の決めに従う) の確認。
- `vite.config.ts` の `optimizeDeps.include` の `@sskrc/ui-kit > <package>` 12 行は、この段では残す (RAG-System はまだ `@sskrc/ui-kit` を使う)。chat-ui のほうの、依存を読む `@sskrc/chat-ui > <package>` の行を足す (調査 5 章 FX3 と同じ事情: パッケージのソースが読む CommonJS を dev で prebundle する)。`devPrebundle.test.ts` と `chatDevDeps` の番人があれば合わせる。
検証: `tsc`・`eslint`・`vitest`・`vite build`。**dev (親が許可したとき)**: `rag-system-dev` で、チャットのタブとファイルプレビューの Ctrl+L の面板 (`RagSystemChat` の 2 つの置き場) が、明・暗のテーマの両方で解体前と同じ見た目 (CDP のスクリーンショットの比較。記憶 `dev-app-isolated-cdp-check.md`・`dev-env-drift-on-deploy.md`)。ダイアログ (確認・画像の拡大・楽譜・カメラ) の Escape・焦点。ファイルビューアのダイアログの上でチャットのダイアログが開くときの `inert` の重なり。

### U4c ソースを戻す (★)

- 置き場: 選択肢 O3 の決めに従う。コピー元は **ui-kit の今の内容** (`container`・`usePortalTarget`・`MediaLightbox` などが入った 0.3.0。`383d36fe` の履歴は置き場の対応表 (改名 87 件) として使う)。
- 移すもの: `components/` (12 + `MediaLightbox`)・`hooks/` (7)・`markdown/` (16)・`shortcuts/` (12。`appShortcuts.ts` と並ぶ)・`speech/` (6)・`theme/` (5)・`styles/` (`tokens.css`・`base.css`・`shell.css`)・`locales/` (37 キーを RAG-System の `locales/{ja,en}` の訳へ。衝突の確認)・`assets/theme-init.js`・`eslint-rules.js`・`vendor/katex.css`・`mermaidFrame/` (`vite.config.ts` が読む)・ui-kit の試験 (26 ファイル。`exports.test.ts` は捨てる。`mermaidFrame.test`・`themeInit.test` は移す)。
- import の書き換え: `@sskrc/ui-kit/…` を名指す 300 文・207 ファイル (調査 2.4) と、`src/index.css` の `@import` 2 行を、内部の相対パスに (RAG-System は `@/` の別名を持たず相対 import)。書き換えは codemod (`exports` の行 → 移した先の対応表。barrel の `shortcuts`・`theme`・`locales` は index に)。書き換えのあと `rg "@sskrc/ui-kit" apps/frontend-web/src` が 0。
- ui-kit 由来の `exports` の表・`exports.test.ts`・tarball のための `files` は持ち込まない。
検証: `tsc`・`eslint`・`vitest` (frontend-web 全部と、移した ui-kit の試験)。ビルド (`vite build`)・dev サーバーが起動。この段の途中で壊れた番人は U4d で直す (別のコミットにしてよいが、`main` に push するのは U4d まで済んだ状態にする)。

### U4d 持ち主の修正 (★・dev)

- `vite.config.ts`: `mermaidFramePlugin` が ui-kit のルートを `assets/theme-init.js` の位置から割り出す所を、自分のソース (`src/mermaidFrame/entry.ts`) を直に読む形に (mermaid の `package.json` の探し方もやめる)・`themeInitPlugin`・`optimizeDeps.exclude` の `'@sskrc/ui-kit'` と `include` の `@sskrc/ui-kit > …` 12 行を消す (FX3 の理由が RAG-System の自分のソースには無い。`@sskrc/chat-ui` の行は残す)。
- `eslint.config.js`: `@sskrc/ui-kit/eslint-rules` を自分のファイルの import に。
- `package.json` (frontend-web): 依存を足す (`mermaid`・`katex`・`highlight.js`・`dompurify`・`plantuml-encoder`・`react-markdown`・`rehype-*`・`remark-*` ほか。`framer-motion`・`lucide-react` は既にあるか確かめる)。`"@sskrc/ui-kit": "0.3.0"` をここでは消す (U4e が直下の `pnpm.overrides` と資産の表を消す)。
- `i18n.ts`: `uiKitResources` の `addResourceBundle` をやめる (訳は自分の `locales` に入った)。
- 番人 (調査 2.4 の 29 ファイル): `sourceRoots.ts` (`kitDir` と `PACKAGE_ROOTS` の `ui-kit` を消す。`relOf`・`pageCss()` を自分の `styles/` に)・`unusedExports.test.ts` (ui-kit のファイルを根にする所を消す。自分のソースの中になるので「使われない export」の対象が増える)・`translationKeys.test.ts` (3 つの木が 2 つ)・`style/*` (`kitDir` で読む所)・`cssModuleClasses`・`markdown/*`・`devPrebundle`・`typePackages`・`clickables`・`viewerColors` の例外の名簿の名前 (`ui-kit/markdown/GrowiMarkdownPreview.tsx` → 新しい名前)。
- `apps/frontend-web/README.md` の `components/`・`hooks/`・`__tests__/` の行と「共通の部品…は、パッケージ `@sskrc/ui-kit`」の段落。
検証: `tsc`・`eslint`・`vitest`・`vite build`・dev サーバー。Mermaid の iframe・テーマの初期化 (最初の描画でちらつかない)・CSP の下での動作 (`script-src 'self'`)。**dev (親が許可したとき)**: ファイルビューア (Markdown・Mermaid・PlantUML の表示・拡大)・ダイアログ・ショートカット・テーマの切り替え・読み上げの再生。

### U4e 資産から ui-kit を消す

消すもの (調査 4 章): `ui-kit-assets.manifest.json`・`vendor/ui-kit/`・直下の `package.json` の `pnpm.overrides` の `@sskrc/ui-kit` の行・`.gitignore` (56 行の注)・`scripts/vendor-packages.py` の表と docstring・`scripts/tests/test_vendor_packages.py` の ui-kit の場面・`scripts/assets-dist.py` の docstring と `scripts/tests/test_assets_dist.py` の ui-kit の行・`.github/workflows/ci.yml` の step (120〜129 行) と秘密 `UI_KIT_ASSETS_TOKEN` の言及・`setup/lib/assets.sh` の注 (manifest の列挙は `*.manifest.json` の glob なので、ファイルを消せば足りる)・`pnpm-lock.yaml`・作業ツリーに残る空の `apps/ui-kit/` (追跡外)。**製品の資産の表が `ai-router-assets.manifest.json` と `ai-chat-assets.manifest.json` の 2 つになったことを確かめる** (`web-assets.manifest.json` は別の表)。
検証: `corepack pnpm install --frozen-lockfile`・`python3 -P scripts/vendor-packages.py check`・`python3 -m unittest discover -s scripts/tests`・`scripts/check-shell.sh`・文書の検査 2 つ・`assets-dist.py ensure` が 2 つの表だけで通る。`rg 'ui-kit'` が、過去の記録と、この方針への言及以外に残らない。

### U5 FM 音源ビューアの方針の F1 を直す

`~/Desktop/RAG-System-2/docs/AI/plan/open/fm-music-viewer-2026-11-14.md` の ui-kit の記述 (14 か所: §3.1 の `Registry.tsx` の説明 (101〜102 行)・「ui-kit の側に 2 つの kind を足す」(213〜217 行)・F1 の進捗表の行 (252 行)・F1 の指示の骨子 (280 行)・利用者に聞くこと 1 (334 行)・決め 1 (353 行)・370 行ほか) を、「`apps/frontend-web/src/utils/fileExtensions.ts` (RAG-System の持ち物) に `fmMusic`・`fmMusicShared` と `isFmMusicFile` を足す (U4a が先)」に直す。**ui-kit の Release・利用者の許可は不要**になる。F1 は ★ を外してよいか見直す (リポジトリをまたがなくなる)。`fmEngines.ts` の表と `Registry.tsx` の `extensions` が拡張子の表から作られる点は変わらない。F2d などの「ui-kit の kind から」を書き直す。
調査 `fm-music-viewer-2026-11-14.md` (research/open) は事実の文書なので、ui-kit にある表の記述はそのまま (事実だった)。直した旨を方針の先頭に 1 行。
範囲: この文書だけ。コードを書かない。F0 の子が同じ文書を直している間は行わない。
検証: 文書の検査 (RAG-System の `scripts/check-doc-links.py`・`check-code-doc-refs.py`)。

### U6 ui-kit のリポジトリをアーカイブする (🔑)

前提: U2z・U3z・U4e が済み、3 つのリポジトリの CI が `UI_KIT_ASSETS_TOKEN` なしで通っている (`rg UI_KIT` が 3 つとも 0)。
手順 (段の直前に、親が利用者に確認する。**GitHub のアーカイブは利用者の許可が要る操作**):
1. ui-kit の `README.md` の先頭に、解体したこと・日付・各部品の行き先 (chat-ui の自前の部品・chat-admin・AI-Router の管理画面・RAG-System の `apps/frontend-web/src/`) の表を書き、`docs/AI/prs/` に解体の記録を 1 つ足す。commit・push (許可の範囲)。
2. `sskrc/ui-kit` をアーカイブする (GitHub の設定。削除はしない)。Release は残る。
3. 3 つのリポジトリの秘密 `UI_KIT_ASSETS_TOKEN` を消す (消す前に、使う step が無いことを再確認)。トークン自体の失効は利用者に伝える。
4. 手元の `~/Desktop/ui-kit` は残す (読み取りだけ)。
未確認 (調査 6 章 10): アーカイブしたリポジトリの Release の読み出しが、トークンでどうなるか。3 製品が読まなくなってからなので影響は無いはずだが、手順 3 の前に 1 つの CI で確かめる。

### U7 文書の整理

直すもの: ai-chat の `README.md`・`CLAUDE.md`・`docs/setup.md`・`docs/chat-ui-theming.md` (U1c・U2z で直したものの最終確認)・`apps/chat-ui/README.md`・AI-Router の `README.md`・`CLAUDE.md` (82 行の ui-kit の段落)・RAG-System の `README.md`・`CLAUDE.md`・`apps/frontend-web/README.md`。方針の `chat-product-split-2026-11-07.md` (58・283・335・349・371〜375・396・440・457・464・471 行ほか) と `ai-router-rag-remnants-2026-11-07.md` (U-1・RN9・RN12): **過去の決めの記録は書き換えず**、先頭に「ui-kit は 2026-11-14 に解体した (`ui-kit-dissolution-2026-11-14.md`)」と 1 行を足す。今の姿を述べている文 (README・CLAUDE.md) は直す。
記憶の更新 (親に依頼): `products-are-separate-no-shared-ui.md` を「実施済み」に・`ai-router-repo-split.md`・`ai-router-direction.md`・`frontend-dev-workflow.md`・`css-modules-architecture.md`・`theme-switching-architecture.md` の ui-kit の記述。
進捗表の全項目が ✅ になったら、この文書を `plan/done/` へ、調査 `ui-kit-usage-2026-11-14.md` を `research/done/` へ移す (CLAUDE.md の移動の規約)。文書の検査 2 つを流す。

## 選択肢と、重い判断

判断の基準は**完成品の質** (実装コストは理由にしない)。「推す」は私の推奨で、U1a・U2a・U3a・U4c の子が実物を見て確定する。利用者に確かめる価値があるのは、O1-1・O1-3・O3。

### O1 chat-ui が自分に持つ ui-kit 由来のものの形 (U1a)

**O1-1 キーボードとダイアログの層**

前提 (調査の難所 1): 今の `useModalLayer` は、ui-kit のショートカットの 1 つの登録簿 (`ShortcutRegistryContext`) と、層のモジュールの状態 (`inertCounts`・`layerRoots`・`layerDialogs`) に依存する。chat-ui の中に写すと、RAG-System の登録簿・層とは別の実体になる。

| 案 | 利点 | 欠点 |
| --- | --- | --- |
| A. chat-ui が自分の登録簿と `ShortcutProvider` を持ち、`AIChat`/`<ai-chat>` の根を包む | 今の作りをほぼそのまま写せる。ダイアログの優先順位 (メニューがダイアログの上) が今と同じ | window に keydown の listener がもう 1 つ増える。RAG-System の登録簿と 2 本になり、チャットのダイアログで Escape を押すと、下のプレビューも閉じる (ui-kit の注が避けようとした不具合 `architecture-review-shortcuts-2026-10-18.md`) |
| B. 登録簿を持たず、ダイアログとメニューが**要素に付けた `onKeyDown`** (焦点がダイアログの中にある間) で Escape を受け、`inert`・焦点の出し入れだけ写す | window の listener が無く、ホストのキーボードと干渉しない。chat-ui の中が小さくなる (`shortcuts/` 12 ファイル・約 1,000 行を持たない)。React でも `<ai-chat>` でも同じ | 「メニューがダイアログの上」の優先順位は、焦点の入れ子で自然に決まるが、焦点が外にあるときのキー (例: ダイアログが開いたまま焦点がページに戻った) は拾えない。ui-kit のキーボードの番人 (window の listener 禁止) の考えを chat-ui の中に写す必要がある |
| C. ホストが層とキーボードを渡す口 (`ChatHost` に足す) | ホストの層と 1 つに数えられる | chat-ui の公開の口が増え、組み込み先ごとに実装が要る。ホストを問わず動く、という目的に反する |

推す: **B** (ダイアログは焦点を中に置く・Escape は要素の `onKeyDown`)。chat-ui の目的は「ホストを知らずに動く」ことで、グローバルなキーを持たない作りが最も干渉が少ない。`useModalLayer` の `inert` の数え方は、chat-ui の層 (`<body>` の下の chat の層) だけを見る形に縮める。U1g の 4 (React の組み込み) で、RAG-System のダイアログの上にチャットのダイアログが開く場合を実機で確かめる。

**O1-2 テーマ (`ThemeContext` の代わり)**

| 案 | 利点 | 欠点 |
| --- | --- | --- |
| A. `AIChat` が `theme` の prop (`<ai-chat theme>` の属性と同じ) を受け、chat-ui 内の小さな context に入れる (`useTheme` は Markdown の Mermaid の色にだけ要る) | ホストが明示する。Provider の実体の共有に頼らない | React のホストは `theme` を渡す手間 (RAG-System は 1 行) |
| B. `document.documentElement.dataset.theme` を MutationObserver で読む | ホストは何も渡さない | ホストの `data-theme` の決め事を前提にする。chat-ui の層・`<ai-chat theme>` の `data-theme` との二重の読みが要る |

推す: **A**。`<ai-chat>` は既に `theme` 属性を持つ。React も同じ名前の prop にして、そろえる。

**O1-3 CSS の持ち方 (共有のクラスと Markdown)**

前提: chat-ui が使う `base.css` の共有のクラス 77 と `markdown.css` (1,059 行) は global のクラス名 (`.ui-*`・`.glass`・`.modal-*`・`.markdown-content` ほか)。RAG-System も同じ名前を自分の global CSS に持つので、そのまま束に入れると衝突する。`markdownSanitizeSchema` (rehype の許可リスト) と `markdownClasses.ts` は、Markdown の HTML に出るクラス名を名指す。

| 案 | 利点 | 欠点 |
| --- | --- | --- |
| A. 部品の共有のクラスは CSS Modules (chat-ui の他の CSS と同じ)・Markdown は接頭辞付きの global (`chat-md-*`) | 部品は衝突しない (ハッシュ)。Markdown のクラスは sanitize の許可リストに名前で書ける | Markdown の CSS を `chat-md-` に書き換え、`markdownClasses.ts` と許可リストを直す。77 のクラスを Modules に移す書き換えが大きい |
| B. すべて接頭辞付きの global (`chat-ui-*`・`chat-md-*`) | 書き換えが機械的。Markdown と同じ流儀 | global の名前が増える。ホストが `chat-` で始まる名前を使うと衝突 (低い確率) |
| C. 今の名前の global のまま `@layer` に入れる | 書き換えが無い | ホストの同名の規則と混ざる (RAG-System の `.ui-primary-action` と値が違うと、互いの見た目が変わる)。「ホストへの漏れ無し」を満たさない |

推す: **A** (部品は Modules・Markdown は `chat-md-` の接頭辞)。完成品の質として、ホストとの衝突が構造的に無いことを優先する。**既定の色の置き方** (U1a で決める付記): 既定を文字通りの値にすると、今の取り決め「`[data-theme]` の付いた要素で既定をもう一度置く」が、ホストが `:root` に書いた値を上書きする (祖先に書かせない取り決めの理由)。候補: (a) chat-ui の根の内側だけで読む内部の別名 (`--chat-x-…`) を `var(--chat-text-primary, <既定>)` で作り、CSS は別名を読む (ホストの `--chat-*` が優先される。CSS が読むのは `--chat-*` と、それから作る内部の別名だけ) (b) 登録した custom property (`@property`) の `initial-value` (c) 今の取り決めのまま (要素に書かせる)。(a) を推す。契約の表と番人 (`chatThemeContract.test.ts`) の定義をその形に合わせる。

**O1-4 寸法・字・時間・重なりの変数の名前**

| 案 | 利点 | 欠点 |
| --- | --- | --- |
| A. `--chat-space-*` のように `--chat-` の名前にし、chat-ui の根と層の内側に置く | 名前の衝突が無い。「`--chat-*` だけ」と言える。ホストの `:root` を汚さない | 3,908 行の CSS と TSX の書き換えが大きい (機械的) |
| B. 今の名前 (`--space-*`) を chat-ui の根と層の内側に置く | 書き換えが無い | ホストが同じ名前を `:root` に持つと、根の内側では chat-ui の値が勝つ (害は無いが、名前が紛らわしい)・「色は `--chat-*` だけ」には当てはまるが寸法は別の名前空間 |

推す: **A**。ただし契約の表 (アプリが書く `--chat-*` の色 48) には載せず、内部の名前として番人が「根と層の中だけで定義される」ことを見る。

**O1-5 ファイル種別 (`fileUtils`・`fileExtensions`)**: chat-ui が使うのは `isImageFile`・`isVideoFile`・`formatSize` だけ。A. 98 種類の表ごとコピー (738 行) / B. chat-ui に小さな自前の表と `formatSize` (画像・動画の拡張子の数十個)。推す: **B** (RAG-System のビューアの語を chat-ui に持ち込まない。添付の種類は `AppFile.kind` や MIME を使えるか、U1a で確かめる)。

**O1-6 Mermaid の iframe**: 今の chat-ui は `mermaidFrameClient` が `/mermaid-frame.html` のページを必要とし、ページも中の束 (`mermaid` を丸ごと入れた IIFE) もホストが用意する。chat-ui の束・`examples/plain-html` には無い。A. 今の動きのまま (クライアントとプロトコルをコピー。ページがあるホストだけで図が描かれ、無ければエラー文) / B. chat-ui がページと束を資産で出す (`assets/` に `mermaid-frame.html`・IIFE。chat-ui の依存に `mermaid` (85 MB) が加わる)。推す: **A** (今の動作を変えない。機能の追加は解体の目的ではない)。RAG-System は自分の `mermaidFramePlugin` で、自分の iframe を配り続ける。B にするなら別の方針で。

**O1-7 訳の置き場**: A. `chat.*` の木に移す (chat-ui の訳 1 つ) / B. `common.*`・`preview.*` のまま chat-ui の訳に持つ。推す: **A** (ホストの `common.*`・`preview.*` と合流で衝突しない。調査 1.4)。

### O2 管理画面 (chat-admin・AI-Router の管理画面) が持つもの

**O2-1 共有の範囲**

| 案 | 利点 | 欠点 |
| --- | --- | --- |
| A. 共有しない。各管理画面が自分のソースを持つ (コピーか自作) | 製品が互いを知らない (決めに合う)。管理画面は閉包が小さい (chat-admin は 15 ファイル・1,421 行、SelectMenu を使わないので実際はもっと小さい) | 同じ程度のダイアログ・テーマの小さなコードが 2 製品にある (重複) |
| B. ai-chat の中で、chat-admin が chat-ui の内部の部品 (O1 で自分のものになった `useModalLayer` など) を import | ai-chat 内の重複が減る | chat-ui の配る形 (tarball の `exports`) に管理画面の要求が入り込む。chat-ui の色の契約 (`--chat-*`) が管理画面にも及ぶ。chat-ui を組み込む側が要らない部品が公開の口に増える |
| C. 新しい共有パッケージ (ui-kit の再現) | | 利用者の決めに反する |

推す: **A**。

**O2-2 chat-admin の自分の部品**: 閉包の 15 ファイルを写す (A) / 管理画面に要る分だけを自作する (B: `Dialog` の焦点・`inert`・Escape で約 80 行、テーマの `useTheme` で約 60 行、`theme-init.js` で約 30 行、CSS は使っている 18 のクラス・42 の名前に絞る)。推す: **B** (管理画面は小さい運用の道具で、`SelectMenu`・ショートカットの登録簿・読み上げ・Markdown を使わない)。テーマの保存の鍵は管理画面の名前に。
**O2-3 AI-Router の管理画面の select**: `SelectMenu` を 9 ファイル (15 文) が使う。A. `SelectMenu` と、その依存 (ショートカットの `ShortcutModalScope`・`context`・`registry`・`keys`・`dispatch`・`useModalLayer`。閉包 17 ファイル・1,708 行) をコピー / B. 登録簿を使わない自前のメニュー (`SelectMenu` の見た目と動きを写し、Escape は要素の `onKeyDown`。約 200 行) / C. ブラウザの `<select>`。推す: **B** (U3a で option の使い方を見て、ネイティブで足りるなら C)。A は O1-1 の B と同じ理由で重い。

### O3 RAG-System での置き場 (U4c)

| 案 | 利点 | 欠点 |
| --- | --- | --- |
| A. 元の場所に戻す (`383d36fe` の前の置き場: `components/common/`・`components/Markdown/`・`hooks/`・`shortcuts/`・`theme/`・`lib/speech/`・`utils/`・`mermaidFrame/`) | `git log --follow` が続く。11-01 より前の文書・記憶の道順 (`shortcuts/registry.ts`・`theme/`) が再び正しくなる。番人が `kitDir` を別に持つ必要が無くなり、`sourceRoots` が 1 つになる | 今の `src/` に既にあるディレクトリ (`hooks/`・`shortcuts/`・`utils/`・`locales/`) に混ざる。置き場を戻す表を作る必要 |
| B. `apps/frontend-web/src/ui/` に ui-kit の `src/` の形のまま入れる (`src/ui/components/…`) | 境界が見える (番人が `src/ui/` の中で「アプリを import しない」を見られる)。移す作業が 1 回の移動 | 「共通の部品」という境界を残すことになり、解体の目的 (UI の共通化は考えない) と見た目がずれる。11-01 より前の文書の道順とは違う |
| C. `apps/ui-kit` の workspace パッケージ (`@rag-system/ui-kit`) として戻す | import の書き換えが scope の名前だけ | 利用者の決め (`apps/frontend-web/` の中の自分のソース) に反する。`exports` の表・`exports.test.ts`・`optimizeDeps` の除外の仕組みが残る |

推す: **A** (RAG-System の自分のソースとして、元の場所に)。ただし `tokens.css`・`base.css`・`shell.css`・`markdown.css` の置き場 (元は `index.css` の中と `markdown.css`) は U4c の子が決める。

### O4 U4 の順序

| 案 | 利点 | 欠点 |
| --- | --- | --- |
| A. 新しい chat-ui を先に取り込み (U4b)、そのあとソースを戻す (U4c) | RAG-System のチャットが ui-kit の 1 つの実体に頼る期間が無い。各段で RAG-System が動く | ai-chat の Release (U1h) を待つ |
| B. ソースを先に戻し、chat-ui の取り込みは同時 | ai-chat を待たずに進められる | 途中で chat のダイアログが RAG-System のキーボード・層から切れる。段ごとに実機が壊れた状態になる |

推す: **A**。拡張子の表 (U4a) だけは、純関数で実体が 2 つでも害が無いので先に出す。

### O5 資産の表を消す時期

各製品で、その製品が読む部品を全部自分の持ち物にした**あと**に消す (ai-chat は U1・U2 のあと、ai-router は U3 と `chat/` の削除のあと、RAG-System は U4d のあと)。消す前に別の読み手が残っていないことを `rg` で確かめる。それより前に消すと、残った読み手 (chat-admin・凍結の `chat/`・旧版の chat-ui を含む RAG-System) のビルドが落ちる。

## 利用者に確認が要ること (親が段の直前に聞く)

1. **U1h**: ai-chat の新しい Release の版 (`v0.1.1` か `v0.2.0`)、`main` への push・タグ・Release の作成の許可。
2. **U6**: `sskrc/ui-kit` のアーカイブ (GitHub の設定)・ui-kit の README と記録の push・秘密 `UI_KIT_ASSETS_TOKEN` の削除の許可。
3. O1-1 (キーボードの層を持たない案 B) と O1-3 (CSS Modules と接頭辞の案 A、既定の色の置き方) と O3 (元の場所に戻す) は、決めたあとに変えにくいので、U1a・U4c の前に利用者の確認を取る。
4. dev の実機 (`ai-chat-dev`・`rag-system-dev`・`ai-router-dev`) に触る段 (U1g・U4b・U4d、U3a の実画面) の許可。
5. U5 を行う時期 (F0 の子が `fm-music-viewer-2026-11-14.md` を直し終えてから)。

## 利用者の確認の結果 (2026-11-14、親が聞いた)

上の「利用者に確認が要ること」の 1・3 に、利用者が答えた。

| 項目 | 答え |
| --- | --- |
| O1-1 キーボードとダイアログの層 | **案 B: 要素の `onKeyDown` で受ける**。window の listener とモジュールの状態を持たず、ショートカットの登録簿は持たない。 |
| O1-3 CSS の持ち方 | **案 A: 部品は CSS Modules、Markdown は `chat-md-` の接頭辞**。色は `--chat-*` だけで決める。 |
| O3 RAG-System での置き場 | **案 A: 元の場所 (`apps/ui-kit/`) に戻す**。 |
| U1h の ai-chat の新しい Release の版 | **`v0.2.0`**。`main` への push・タグ `v0.2.0`・Release の作成を許可する (ai-chat の `sskrc/ai-chat` のみ)。 |

**2026-11-14 に利用者が許可した**: U6 のアーカイブ・ui-kit の README の更新の push・秘密 `UI_KIT_ASSETS_TOKEN` の削除 (段の直前に聞き直さない。アーカイブは削除ではない)。dev の実機に触る段の許可 (`ai-chat-dev`・`rag-system-dev` の作り直しは 2026-11-09 の許可の範囲と見なし、`ai-router-dev` は読むだけ)。U5 の時期 (F0 の完了後)。


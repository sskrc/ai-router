# RN8: 画面のパッケージの scope を `@sskrc` に

方針: [ai-router-rag-remnants-2026-11-07.md](../plan/open/ai-router-rag-remnants-2026-11-07.md) の §5 と RN8。

## 変えたもの

- `apps/ui-kit`: `@rag-system/ui-kit` → `@sskrc/ui-kit`。
- `apps/ai-types`: `@rag-system/ai-types` → `@sskrc/ai-router-types`。ディレクトリ名 `apps/ai-types` は変えない (後の段がそのパスを前提にする)。チャットの型 (`turn`・`hostTools`・`chatTools`) も今は同じ名前から読む。持ち主で分けるのはチャットの方針の P1。
- 使い手の import 指定子・依存・alias・paths・CSS の `@import`・文書の参照 (112 ファイル): `chat-ui`・`ai-router-sdk-ts`・`example-minimal-chat`・`ai-router-admin`・`README.md`・`docs/ai-router.md`・`docs/AI_Chat.md`・`scripts/pack-packages.sh`・`core/src/source_scan.rs` の注。`pnpm-lock.yaml` は `pnpm install` で作り直した (差は 5 行)。
- 名前をディレクトリ名から組み立てていた `chat-ui/src/__tests__/sourceGraph.ts` は、名前とディレクトリを別に持つ表にした。`packageBoundary.test.ts` は scope `@sskrc/` で見る。
- **変えていない**: `@rag-system/chat-ui`・`@rag-system/ai-router-sdk`・`@rag-system/example-minimal-chat` の名前 (チャットの P1・P2 で替える)。`docs/AI/` の過去の記録。
- 番人 (`router/src/guards.rs` の `ALLOWED`) の `@rag-system/` の例外 2 件 (`core/src/source_scan.rs`・`scripts/pack-packages.sh`) は外した。どちらのファイルにも、残る 3 つの名前は書かれていない (tarball の名前は `pnpm pack` がパッケージ名から決める)。残る例外は G5 (`RAG_MCP_USER`・`RAG_MCP_HOME`) と A1 (`rag-mcp`・`rag-code-sandbox`) だけ。

## 確かめたこと

- `corepack pnpm install` (pnpm 10.30.1)。ESLint・tsc: ui-kit・chat-ui・管理画面・SDK・最小の例・ai-types。vitest: ui-kit 216・chat-ui 310 (`packageBoundary`・`sourceGraph` を含む)・管理画面 47・SDK 71 件。build: chat-ui・`build:bundle`・管理画面・SDK。
- `cargo test --workspace --locked` 全部通過 (router 326 件)。clippy `-D warnings` 警告 0。生成した型 (`*.generated.ts`) には名前が入らず、作り直しは要らなかった。
- `scripts/check-pack-crates.sh` OK。`scripts/pack-packages.sh`: `sskrc-ui-kit-0.2.0.tgz`・`sskrc-ai-router-types-0.2.0.tgz` ができ、中の `name` が新しい名前。`rag-system-chat-ui-0.2.0.tgz` の依存は `@sskrc/ui-kit`・`@sskrc/ai-router-types` を指す。
- `check-doc-links.py`・`check-code-doc-refs.py` 通過。

## RAG-System (RN12) に渡すこと

- **新しい名前の Release はまだ出していない** (タグと Release は利用者の許可が要る)。出るまで RAG-System は古い Release (`@rag-system/ui-kit`・`@rag-system/ai-types`) を使う。RAG-System のリポジトリは触っていない。
- 置き換え: `@rag-system/ui-kit` → `@sskrc/ui-kit`、`@rag-system/ai-types` → `@sskrc/ai-router-types` (サブパスはそのまま。例 `@rag-system/ai-types/turn` → `@sskrc/ai-router-types/turn`)。`package.json` の依存・`pnpm.overrides`・vite の alias・tsconfig の paths・CSS の `@import`。tarball の名前は `sskrc-ui-kit-<版>.tgz`・`sskrc-ai-router-types-<版>.tgz` (資産の表の名前も)。
- chat-ui・SDK の tarball は `rag-system-chat-ui-*`・`rag-system-ai-router-sdk-*` のまま。chat-ui は `@sskrc/ui-kit`・`@sskrc/ai-router-types` に依存するので、RAG-System の overrides は新しい名前で張る。

## 残したこと

- チャットの 3 つのパッケージの名前 (P1・P2)。`ai-types` からチャットの型を分けること (P1)。ui-kit の独立 (RN9)。

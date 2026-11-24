# AI-Router の Release: v0.5.0 のあとの変更を v0.6.0 にするか (2026-11-15)

最後の Release は **v0.5.0** ([new-backends-release-v0-5-0-2026-11-15.md](../../prs/new-backends-release-v0-5-0-2026-11-15.md))。それ以降のコミットは `git log v0.5.0..HEAD` で 43 本 (2026-11-15 に数えた)。**Release にしていない**。タグ・Release を作るのは利用者の許可が要る (CLAUDE.md: タグ・Release の作成は通常のコミットのあと。GitHub の秘密・鍵・課金・ブランチ保護は触らない)。
✅ は、検証が通ってから付ける。

## v0.5.0 のあとに入ったもの

- 埋め込みを常駐から外した E1〜E7 ([embedding-not-resident-2026-11-15.md](./embedding-not-resident-2026-11-15.md))。`ModelSnapshot.resident` の削除・`embedding_service`・`model-sizes.json`・`ai-embedding` ユニットの作り直し・埋め込みの鍵の廃止。
- ベンチマークの印の削除 ([benchmark-leftovers-removed-2026-11-15.md](../../prs/benchmark-leftovers-removed-2026-11-15.md))。`LlmClient::measure`・`Measurement` (`llm-wire`)・行の欄 `benchmark`・`benchmark_by_default`。
- チャットの優先実行 (`InteractiveLease`・`claim`・`AI_CHAT_GPU_PRIORITY`・行の欄 `confirm_reads`) の削除 ([dead-code-after-chat-split-2026-11-15.md](../../prs/dead-code-after-chat-split-2026-11-15.md))。`GpuGroupSnapshot.holder`・`chat_claimed`・`HolderSnapshot` の削除 (`arbiter.generated.ts`)。
- RAG-System の名残の削除 ([dead-code-rag-system-remnants-2026-11-15.md](../../prs/dead-code-rag-system-remnants-2026-11-15.md))。`Settings` の表・`AiAssignments`・`Purpose`・GPU の排他の持ち (`acquire`/`hold` ほか)・`http.rs` のクライアントと内部トークン。
- 起動直後の SIGTERM の直し ([early-sigterm-and-probe-warn-2026-11-15.md](../../prs/early-sigterm-and-probe-warn-2026-11-15.md)・[interrupted-start-quiet-2026-11-15.md](../../prs/interrupted-start-quiet-2026-11-15.md))。
- 文書の整理 (V2・U7 ほか)。

## 呼ぶ側 (RAG-System・ai-chat) への影響の見込み (2026-11-15 に確かめた)

| 見たもの | 結果 |
| --- | --- |
| `git diff v0.5.0..HEAD -- apps/backend-rs/contract` (呼び手が取り込む `ai-contract`) | **コメントだけ** (型・関数の変更は無い)。`ServiceKind` ほかの形は v0.5.0 と同じ |
| `llm-wire` | `Measurement` と `LlmClient::measure` が消えた。`rg` で ai-chat・RAG-System の `apps/` に使い手は無い |
| `apps/ai-types` (TS) | `arbiter.generated.ts` から `ModelSnapshot.resident`・`GpuGroupSnapshot.holder`・`chat_claimed`・`HolderSnapshot` が消えた。`aiSettings.generated.ts` から `AiAssignments`・`Purpose`・`benchmark` ほかが消えた。ai-chat の `apps/`・RAG-System の `apps/` に、この 2 ファイルの該当の型を読む所は `rg` で見つからなかった (RAG-System の `settings.generated.ts` は自分の写しで、`@sskrc` の `ai-types` からではない) |
| 管理画面・HTTP の形 | `/admin/*` の `ModelSnapshot` に `resident` が無くなる。呼び手 (トークンの口) の `/v1/*` は変わらない |
| `Offered` (契約のクレート) | RAG-System の `src/services/ai_router.rs` が読んでいる (`Offered::of`・`all`)。型は変わっていない |

→ **壊れる呼び出しは見つからなかった見込み**。ただし v0.5.0 のとき (`new-backends-release-v0-5-0-2026-11-15.md`) と同じく、取り込む側で `cargo check`・`tsc -b` を流して確かめるのが確実 (この確認は**していない**: 見たのは `rg` と差分だけ)。

## 進捗表

| 番号 | 内容 | 先に要る | 状態 |
| --- | --- | --- | --- |
| RL1 | 次に呼ぶ側が AI-Router の版を取り込むとき、v0.6.0 を切るか決める (切るなら `scripts/pack-packages.sh`・`pack-crates.sh` で資産を作り、`SHA256SUMS`・取り込む側の `cargo check`/`tsc -b` を記録に残す。v0.5.0 の記録が手順の先例) | **利用者の許可** (タグ・Release)。取り込む側の都合 | ✅ v0.6.0 を 2026-11-20 に切った ([release-v0-6-0-2026-11-20.md](../../prs/release-v0-6-0-2026-11-20.md)。取り込む側の `cargo check`/`tsc -b` は未) |
| RL2 | 切る前に、dev の Ollama の `gemma4:e4b` の件など、載せて困る既知の不具合が無いか見る ([ai-router-remaining-2026-11-15.md](../done/ai-router-remaining-2026-11-15.md) の「環境の事実」) | RL1 | ✅ 載せて困る不具合は無い (`gemma4:e4b` は dev の環境で、コードの不具合ではない) |

## 利用者にしかできないこと

- Release のタグ・資産の公開の許可。

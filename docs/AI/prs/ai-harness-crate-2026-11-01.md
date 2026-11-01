# クレート `ai-harness`: ハーネスを `fs` から分ける (段 B5、2026-11-01、途中)

方針は [ai-router-2026-11-01.md](../plan/open/ai-router-2026-11-01.md) の B5 (設計は §10 のリポジトリ)。
前の段は [turn-loop-and-driver-2026-11-01.md](turn-loop-and-driver-2026-11-01.md) (B4、ループから保存を外す)・
[files-as-host-2026-11-01.md](files-as-host-2026-11-01.md) (B3b、ファイルのツールを `FsHost` に)・
[host-tools-contract-2026-11-01.md](host-tools-contract-2026-11-01.md) (B3a、呼び手のツールの取り決め)。

B5 は大きい。この文書は、済んだ所までの記録で、段階ごとに足す。**B5 はまだ ✅ ではない。**

## 段階 1: クレートと、頼る先を持たない型

`apps/backend-rs/harness/` にクレート `ai-harness` (ライブラリ `ai_harness`) を作り、workspace に足した。頼るのは `rag-core` だけで、`fs` は `ai-harness` に頼る。向きは Cargo が守る。

| 何 | どこ |
| --- | --- |
| 呼び手との取り決め (`HostToolSpec`・`HostToolCall`・`HostToolOutcome`・`ApprovalCard`・trait `HostTools`)。`fs` の `host_tools.rs` の `mod contract` をそのまま移した。ts-rs の派生は feature `ts` の下 (画面の型を書く試験は `fs` の `host_tools.rs` に残り、`fs` の dev-dependencies が feature を付ける。`hostTools.generated.ts` の先頭の「どの試験が作ったか」は変わらない) | `harness/src/contract.rs` |
| ループが頼む口 3 つ (`CurrentSettings`・`PendingStore`・`ChatFiles`) と、その型。B4 の `ports.rs` を移した | `harness/src/ports.rs` |
| 答える言葉・行の切り方 | `harness/src/language.rs`・`lines.rs` |
| 文字を揃える 2 つの関数 (`normalize_whitespace`・`trim_text`)。`fs` の `common::text` はここから再エクスポートする (1 か所に保つため) | `harness/src/text.rs` |
| 番人: 依存に `fs` が無い・`fs` の型の名前 (`AppContext`・`TreeStore`・`FileOps`・`ai_chat_store`・`crate::stores` など) をソースが名指さない・環境変数を自分で読まない | `harness/src/guards.rs` |

## 判断

- **`rag-core` の `source_scan` は `src/` と `core/src/` だけを読む。** `harness/src/` のソースは、`rag-core` にある番人 (`http.rs` の AI クライアントの一覧・`converter.rs` の外部プログラムの一覧・`logging.rs` の `println!` の数) には見えなくなる。`rag-core` は変えない (B5 は ● ではない) ので、`harness/src/guards.rs` に同じ趣旨の検査を足していく (段階が進んで該当のファイルが移ったとき)。

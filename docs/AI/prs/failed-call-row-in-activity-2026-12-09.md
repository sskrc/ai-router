# 失敗したチャットの呼び出しも、ログに行とモデルを残す (2026-12-09)

RAG-System の利用者の報告 (12-09): チャットのやり直しの最中、管理画面の「ログ」でモデルの欄が「—」になっていた。
「やり直すときにモデルの ID を送っていないのでは」と疑われた。RAG-System の側の記録は、向こうのリポジトリの
`chat-retry-not-triggered-2026-12-09.md` (research)・`chat-retry-all-errors-2026-12-09.md` (prs)。

## 原因

- 要求はモデルの ID を送っていた。`completion` の警告 (`a row failed a chat request row=qwen3.8-flash-next-sync-xs`) に行の名前が出ていて、
  行は要求の `model` からしか選べない。
- 呼び出しの記録 (`activity::Entry`) の `row_id`・`model` は、応答に付いた `activity::Served` から取る。
  チャットでこれを付けるのは、答えた応答の `served_by` だけだった。行で失敗した呼び出し (`upstream_refused` ほか) は `ApiError` として返り、
  `Served` が付かないので、ログは行もモデルも無い (`—`) と見せていた。
- `admin-api.md` は「行を選んだ呼び出しだけ `row_id`・`model` が付く」と書いていて、行で失敗したチャットはこれに反していた。

## 変えたもの

- `ApiError::served` (`api.rs`): 失敗した呼び出しの行 (またはモデル名) を記録のために持たせる。応答には出さず、`Served` として応答の拡張に付ける。
- `completion::serve` (`completion.rs`): 中身を `serve_noted` に移し、進むにつれて覚え書きを埋める。
  - 要求を読んだら、呼び手が名指したモデル (行か束の名) を入れる。
  - 行を選んだら、その行の id と行のモデルを入れる。
  - 失敗はこの覚え書きを付けて返る。
- `docs/api/admin-api.md` §5.1 に、行で失敗した呼び出しと、行に着く前に断られたチャットの `model` を書いた。

## 確かめたこと

- 新しい試験 `a_failed_call_is_recorded_with_its_row`:
  - 行が断った呼び出しは、流れでも流れなしでも `row_id`・`model` が付く。
  - 無い名前を頼んだ呼び出しは、`row_id` が `null` で `model` が頼んだ名前になる。
- workspace の試験が全部通り、clippy (`-D warnings`) もきれい。
- 取る側 (RAG-System) の資産は変わらない (サーバーだけの変更) ので、Release は作らない。
- ai-router-dev: コンテナの中で release をビルドし (1 分 21 秒)、dev・demo・lan の走っているチャットのターンが 0 なのを見てから、
  16:57:41 に `ai-router` を再起動した (`/healthz` は `0.11.1`)。

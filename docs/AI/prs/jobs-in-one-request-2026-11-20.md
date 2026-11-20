# F1: ジョブを 1 本の要求に (2026-11-20)

方針: [router-holds-no-files-2026-11-20.md](../plan/done/router-holds-no-files-2026-11-20.md) 段 F1 (判断 J3・J4、取り決め「ジョブ `POST /v1/jobs`」)。
事実: [ai-router-file-holding-2026-11-20.md](../research/open/ai-router-file-holding-2026-11-20.md)。

## 変えたこと

- `POST /v1/jobs` は `multipart/form-data` を受ける。part `spec` (JSON: 今の本文から `input` を除いたもの。`kind`・`model`・`engine`・`params`・`priority`) と、入力ファイルの part **`input`** (どの種類でも名前は `input`。取り決めの例の `image`・`reference_audio` は使わない: 今 `file_id` を取る引数は種類を問わず `input` の 1 つだけ)。`spec` は 512 KiB まで (楽譜 6.4 万字を入れられる)。
- 応答は `200 multipart/mixed` で、ジョブが終わるまで流れ続ける (`job_api/stream.rs`)。part は `progress`・`heartbeat` (15 秒。`Jobs::with_heartbeat` で試験は縮める)・成果物 (本文・`Content-Disposition: attachment; name=…; filename=…; filename*=UTF-8''…`・`X-AI-Output-Meta`)・最後に `done` か `failed`。要求の前の検査で断るものは今のエラーの形の 4xx で、流れの前に返る。
- 呼び手が切れる、または成果物を 120 秒読まないと、ジョブの取り消し札を立て、`execute` が終わるまで待つ (エンジンのジョブを消す道は今までの取り消しと同じ)。作業ファイルは `Temp`/`Spooled` の Drop で消える。GPU の順番 (`_turn`) は成果物を流す前に手放す。
- `jobs` 表と `GET /v1/jobs`・`GET/DELETE /v1/jobs/:id`・`fail_unfinished`・期限の掃除を消した。`jobs.rs` は `Kind`・`Run` (進み具合を言う口)・`Jobs` (走行中の数) だけ。ルーターが途中で止まれば流れが切れる。
- ヘッダ・名前の扱い: 引用符つきの名前は ASCII (`"`・`\`・制御・非 ASCII は `_`)、本当の名前は `filename*` と `X-AI-Output-Meta` (非 ASCII は `\uXXXX`)。日本語の名前の試験あり。
- `ai-router-client`: `JobRequest` から `input_file_id` を除き、`create_job`・`job`・`jobs`・`delete_job`・`Job`・`JobOutput`・`JobError` を消した。代わりに `RouterClient::job(&JobRequest, Vec<JobInput>) -> impl Stream<Item = Result<JobEvent>>`。

## client の型 (RAG-System の取り込み側が使う)

```rust
pub struct JobInput { pub name: String, pub filename: String, pub content_type: String, pub body: reqwest::Body }
impl JobInput { pub fn input(filename: &str, content_type: &str, body: impl Into<reqwest::Body>) -> Self }
pub enum JobState { Queued, Loading, Running }
pub enum JobEvent {
    Progress { state: JobState, stage: Option<String>, progress: Option<f64>, ahead: Option<usize> },
    Heartbeat,
    Output { name: String, filename: String, content_type: String, meta: serde_json::Value, body: JobOutputBody },
    Warning { code: String },          // done の直前。truncated など
    Done,
    Failed { code: String, message: String },
}
pub struct JobOutputBody; // impl Stream<Item = Result<Bytes>>
```

- `Output` の本文は読み切ってから次の出来事を読む (本文を捨てる = `JobOutputBody` を落とすと、残りは捨てて次へ進む)。
- 要求の前に断られたもの (`input_missing` ほか) は最初の 1 件が `Err(Error::Status{..})` で、そのあと流れは終わる。
- 流れが `done`/`failed` なしで終わると `Failed { code: "router_restarted" }` を 1 回出す。60 秒何も届かないと `Err(Error::Unreachable)`。
- **取り決めに無かったこと**: 取り決めの `done` は `{"type":"done"}` だけだったが、今のジョブは `warnings` (`truncated` ・`partial_failed`) を持ち、RAG-System の `separation.rs` がそれを利用者に出している。落とせないので、`done` の part に任意の `warnings: [..]` を足し、client は `done` の直前に `JobEvent::Warning { code }` を出す (`Done` の形は変えない。列挙型に variant が 1 つ増える)。
- client の依存に `tokio` (rt・sync・time・macros) と `futures-util` (default-features なし) を足した。RAG-System の `Cargo.lock` にはどちらも既にある想定。

## 検証

- `cargo test -p ai-router -p ai-router-client`、`cargo clippy -p ai-router -p ai-router-client --all-targets` (結果は進捗表のとおり)。
- 試験は、`job_api/tests.rs` (分離・並走・切断で取り消し・heartbeat・断り方・音楽・カバー・画像)・`upscale_tests.rs`・`cancel_race_tests.rs`・`mesh_tests.rs`・`video_job/tests.rs`・`client_tests.rs` (流れの読み・途中で切れた流れ)・`job_api/stream.rs` と `client/src/{mixed,jobs}.rs` の単体を、新しい形に直した。「別のトークンの job が見えない」「ファイルの預かりの上限で失敗」「期限切れ」の試験は、その仕組みが無くなったので消した。

## 次の段へ

- 今は `files_bytes == 0` のトークンはジョブを頼めない (`files_not_allowed`)。F2 でこの門を `jobs: bool` に替える。
- 古い `router.db` は `jobs` 表を持つので、新しい版は `SchemaMismatch` で起動しない。ai-router-dev の入れ替え (R2) では `router.db` を作り直す (トークンの再発行を含む)。

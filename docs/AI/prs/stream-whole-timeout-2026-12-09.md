# 流れる推論を黙っている時間で区切り、行の失敗を種類で言う・Release `v0.11.1` (2026-12-09)

調査は [stream-whole-timeout-2026-12-09.md](../research/done/stream-whole-timeout-2026-12-09.md)、方針は
[stream-whole-timeout-2026-12-09.md](../plan/done/stream-whole-timeout-2026-12-09.md)。
RAG-System の側の記録は `chat-upstream-errors-2026-12-09.md` (prs)。

## 何が壊れていたか

行のモデルへの流れる呼び出しに、全体の時間の上限 (600 秒) が付いていた。トークンが流れ続けていても 600 秒で切れ、
`error decoding response body` から `502 upstream_error` になった。P40 の遅い行で、デザインの HTML を 1 つの道具の
呼び出しに書く段が、12-09 に 3 回切れた (604 秒・618 秒・最後の段)。行の失敗は全部 `upstream_error` で、呼び手は
繰り返してよいか分からなかった。

## 変えたもの

- **`llm-wire/src/http.rs`**: `INFERENCE_STREAM_IDLE` (600 秒) と `within_idle`。`INFERENCE_REQUEST_TIMEOUT` は流れない呼び出しだけのもの、と説明を直した。
- **`llm-wire/src/llm.rs`**:
  - OpenAI 互換の流れ (`stream_openai_reply`)・Anthropic (`MessageCall` の `idle`)・Ollama (`chat_stream` と `read_ollama_reply`) を、答えの頭の前と各片の間の黙っている時間で区切る。全体の時間は付けない。
  - `LlmClient::with_stream_idle` で変えられる (試験は 300 ms)。
  - `LlmClient::chat` は `ChatError` を返す。
- **`llm-wire/src/chat_error.rs`** (新): `ChatError { said, failure }`・`ChatFailure::{Refused, Silent, Broken}`・`failure_of_status` (408・429 を除く 4xx が `Refused`)。
  - `Deref<Target = str>`・`Display`・`String::from`・`From<String>` (`Broken`) で、行の言葉として読んできた呼び手はそのまま動く。
- **`llm-wire/src/ollama.rs`**: `OllamaError::Refused(status, message)`。`chat_stream` の時間は `Option<Duration>`。
- **`llm-wire/src/openai_compat.rs`**: `chat_completion` も `ChatError` を返す。
- **`router/src/completion.rs`**: `upstream_said` が種類からコードを決める。`upstream_refused`・`upstream_silent`・`upstream_error`。
  答えの頭の `502` と、流れの中のエラーの出来事 (`Piece::Failed(code)`) の両方。中身はログにだけ出す (今まで通り)。
- 文書: `docs/api/reference.md` (エラーの表・`/healthz` の版)・`docs/api/quickstart-for-agents.md`・`docs/ai-router.md`・README の「v0.11.1 の変更」。

ルーターの中では繰り返さない。繰り返すのは呼び手の 1 か所 (RAG-System のチャットの段、10 回まで) にした。

## 確かめたこと

- 試験 `a_stream_is_given_up_by_its_silence_not_by_its_length` (OpenAI 互換・Ollama・Anthropic):
  - 100 ms おきに 1.2 秒流れる答えが、300 ms の上限で切れずに全部届く。
  - 1 片のあと黙る答えは `Silent` (`nothing came for 300 ms`)。
  - `400` は `Refused`、`500`・`429` は `Broken`。
- 試験 `a_refused_request_is_upstream_refused_whole_and_streamed`: 3 系統の行 × 2 つの API の形 × 流す・流さない、で `502 upstream_refused`。行の言葉は答えに出ない。
- `cargo test --workspace --locked`: 通った (llm-wire 118・ルーター 551 ほか)。`cargo clippy --workspace --all-targets -- -D warnings`: 警告なし。
- `scripts/check-code-doc-refs.py`・`scripts/check-doc-links.py`: 通った。

## Release `v0.11.1`

| 項目 | 値 |
| --- | --- |
| URL | <https://github.com/sskrc/ai-router/releases/tag/v0.11.1> |
| タグ | `v0.11.1` (注釈つき) |
| コミット | `c664eaf` (版を 0.11.1 にするコミット)。機能は `5d2de1b` |

| 資産 | 大きさ | sha256 |
| --- | --- | --- |
| `ai-router-crates-v0.11.1.tar.gz` | 205,714 バイト | `1c6d1b6482f43e2d1ef2d13fdbde8a938e52fea1c4222f4c2d00076366208a48` |
| `sskrc-ai-router-types-0.11.1.tgz` | 6,650 バイト | `3f93424e1e3e83a1271ade6281716bc323e310d05aa66d7f533fe44131d2ea18` |
| `SHA256SUMS` | 197 バイト | |

タグの `git archive` を空のディレクトリに 2 回出し、それぞれで `scripts/pack-packages.sh` を流した。2 回の `SHA256SUMS` は同じだった。
crate の束に `llm-wire/src/chat_error.rs` が入っていることを見た。

取り込む側の注意:

- `LlmClient::chat` の `Err` の型が変わった。`?` で `String` に入れている所はそのまま通る。
- `OllamaError` を `_` 無しで全部挙げる `match` は止まる。
- 新しいコードを知らない古い呼び手には、`upstream_refused`・`upstream_silent` はただの知らないコードとして届く。

## 動いているものに入れたこと

- `ai-router-dev`: 12-09 14:20 ごろに入れた。中で、インストーラと同じく `ai-dev-build` の利用者で `ai_router`・`ai_router_image` を作り直し (`cargo build --release --locked`)、`ai-router` を再起動した。
  - その前に、dev・demo・lan のチャットで走っているターンが 0 なのを見た。
  - `/healthz` は `{"status":"ok","version":"0.11.1"}`。

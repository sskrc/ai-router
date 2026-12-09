# 流れる推論が 10 分で切れる・行の失敗が全部 `upstream_error` (2026-12-09)

RAG-System のチャットで `upstream_error` が続いた (利用者の報告、12-09)。向こうの調査は RAG-System の
`chat-upstream-errors-2026-12-09.md` (research)。直し方はここの plan `stream-whole-timeout-2026-12-09.md`。

## 1. 流れる呼び出しに、全体の時間の上限が付いている

`llm-wire` は、行のモデルへのチャットの呼び出しに `INFERENCE_REQUEST_TIMEOUT` (600 秒) を付けている。
定数の説明は「流れない推論の上限」だが、流れる (stream) 呼び出しにも**全体の上限**として付いている。

| 系統 | 場所 (`llm-wire/src/llm.rs`) | 付け方 |
| --- | --- | --- |
| OpenAI 互換 | `stream_openai_reply` | `.timeout(INFERENCE_REQUEST_TIMEOUT)` |
| Anthropic | `send_chat` の `MessageCall` | `timeout: Some(INFERENCE_REQUEST_TIMEOUT)` (`idle` は無し) |
| Ollama | `send_chat` の `chat_stream` | `post_chat` の `.timeout(...)` |

reqwest の `.timeout` は本文を読み終えるまでを数える。トークンが流れ続けていても 600 秒で切れ、
読み手は `error decoding response body` で止まる。ルーターはそれを `502 upstream_error` (流れの中ならエラーの出来事) で返す。

ai-router-dev のログ (12-09):

| 時刻 | 行 | ログ | RAG-System の会話 |
| --- | --- | --- | --- |
| 10:31:10 | `qwen4-35b-a3b` | `error decoding response body` | 10:21:06 に始まった段 (604 秒)。デザインの HTML を道具の引数に書いている途中 |
| 12:06:02 | `qwen4-35b-a3b-fast-P40` | 同じ | 11:55:44 に始まった段 (618 秒)。同じ |
| 13:02:48 | `Qwen3.8FlashNext-IQ3` | `anthropic chat failed …: error decoding response body` | ファイルの中身を `write_file` に書く段 |

12-08 15:33〜18:49 の `gemma-4-e4b-p40` の `error decoding response body` は、ほぼ 10 分おきに並ぶ
(15:33:54・15:43:56・15:55:35・16:05:37 …)。RAG-System の会話には無い時間で、別の呼び手の長い生成と読める。

取る側の RAG-System のハーネスは、AI-Router への流れる段を**黙っている時間** (900 秒、1 バイトごとに数え直す)
で区切っていて、全体の時間では切らない。`llm-wire` の Anthropic の線 (`MessageCall::idle`) にも、その仕組みはある。

## 2. 行の失敗が全部同じコードになる

`completion.rs` の `upstream_failed` (答えの頭) と `Piece::Failed` (流れの中) は、行の失敗を全部
`upstream_error` で言う。中身はログにだけ残る (要求の中身を答えに出さないため。これは正しい)。
ところが、繰り返してよいかどうかも呼び手に分からない。12-02 から 12-09 のログの行の失敗:

| ログ | 数 | 繰り返すと |
| --- | --- | --- |
| `HTTP 400 Bad Request: Failed to load image or audio file` (`gemma4-e4b` ほか) | 20 | 同じに断られる |
| `error decoding response body` (上の 600 秒) | 約 20 | 同じ長さなら、また切れる |
| `proxy error: Could not establish connection` / `Failed to read connection` (HTTP 500) | 9 | 通りうる |
| `error sending request for url (…)` | 4 | 通りうる |
| `failed to process mtmd chunk`・`decode() failed: speculative batch` | 11 | サーバーの状態しだい |

`llm-wire` の `LlmClient::chat` は失敗を `String` で返すので、ルーターは種類を知らない。

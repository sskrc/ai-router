# LLM を呼ぶときの欄 `CallOptions` と返事の終わり方 (段 B2b、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/open/ai-router-2026-11-01.md) の B2b。理由は §6 の「互換 API が読む欄」。前の段は [ai-router-compat-api-2026-11-01.md](ai-router-compat-api-2026-11-01.md) (R2) と [llm-bundles-2026-11-01.md](llm-bundles-2026-11-01.md) (B2)。利用者向けの文書は [docs/ai-router.md](../../ai-router.md)。

## 何を変えたか

R2 の互換 API は、標準の SDK が付ける `max_tokens`・`temperature`・`top_p`・`stop`・`response_format`・`tool_choice` を、受けて捨てていた。`LlmClient::chat` に入れる口がなく、Anthropic の行は `max_tokens` が 16384 固定だったため。これを通す。あわせて、返事の終わり方 (長さで切れたこと) も区別する。

| 何 | どこ |
| --- | --- |
| 呼び出しの欄 `CallOptions` (`max_tokens`・`temperature`・`top_p`・`stop`・`response_format`・`tool_choice`)。空の欄は送らない。`CallOptions::default()` は今のチャットの呼び出しと同じ本文になる | `core/src/llm_call.rs` |
| **各系統の名前の対応表を 1 か所に**。`apply_openai`・`apply_ollama`・`apply_anthropic` が欄を本文の自分の場所に書く (表はファイルの先頭の注釈にも) | 同上 |
| 返事の終わり方 `FinishReason` (`Stop`・`StopSequence`・`ToolCalls`・`Length`・`Refusal`)。系統の言葉 (`length`・`max_tokens`・`done_reason: length` など) を読む・書く 1 組の表 | 同上 |
| `LlmClient::with_options(CallOptions)`。`with_thinking` と同じ作りで、`chat` だけが読む。チャットのループは呼ばないので本文は変わらない | `core/src/llm.rs` |
| `LlmProvider::check_call(&CallOptions) -> CallCheck`: 系統が取れない形の欄 (`unsupported`、呼び出しを断る) と、モデルが断るので送らない欄 (`ignored`)。系統を見分けるのは `llm.rs` だけ、という番人 (`families_are_told_apart_here_only`) を保つため、ここに置いた | 同上 |
| `AssistantReply.finish` (行が言った終わり方) と `finish_reason()` (長さ・断り・止め文字は行の言うまま、そうでなければ道具の呼び出しの有無)。Ollama は `done_reason`、OpenAI 互換は `finish_reason`、Anthropic は `stop_reason` から | 同上 |
| 互換 API が欄を `ChatRequest.options` に読み、`LlmClient::with_options` で通す。OpenAI は `max_completion_tokens` も読む。Anthropic の形は `stop_sequences`・`output_config.format`・`tool_choice` の `any`/`tool` | `router/src/chat_request.rs`・`openai_wire.rs`・`anthropic_wire.rs`・`completion.rs` |
| 返事の `finish_reason`・`stop_reason` は `FinishReason` から書く (`length`・`max_tokens` が出る) | `openai_wire.rs`・`anthropic_wire.rs` |
| `docs/ai-router.md` に、欄の表・エラーのコード・終わり方を書いた | `docs/` |

## 判断

- **欄は `chat` の引数でなく `with_options`。** `chat` の呼び手はチャットのループ・サブエージェントなど数十か所と試験で、どれも欄を持たない。`with_thinking`・`with_thinking_level` と同じ作りなら、呼び手を変えずに済み、「欄を渡さない呼び出しの本文は変わらない」が型で保たれる。`describe_image` と `measure` は読まない (注釈に書いた)。
- **取れない形は断り、モデルが断る欄だけ送らずに知らせる。**
  - Ollama は `tool_choice` で道具を強いられない。Anthropic は「何かの JSON オブジェクト」(`json_object`) の形を持たない (`json_schema` なら `output_config.format`)。この 2 つは答え方を変えて通すと呼び手の期待と違う答えになるので、400 のコード (`tool_choice_not_supported`・`response_format_not_supported`) で断る。
  - Anthropic の現在のモデルは `temperature`・`top_p` を 400 で断る (チャットの設計の決定 9、行の欄にも `temperature` が無い)。標準の OpenAI SDK が既定で付けがちな欄で毎回失敗するより、送らずに応答のヘッダ `X-AI-Ignored` で知らせる方を選んだ。
- **要求の `temperature` は行の `temperature` より先。** 行の値は管理者の既定、要求の値は呼び手の明示。
- **`tool_choice: none` と `auto` は欄にしない。** `none` は R2 のとおり道具を渡さない。道具を強める `required`・名指しは、道具が無い・名指しの道具が無いときに `tool_choice_needs_tools`・`unknown_tool_choice` で断る (OpenAI も道具の無い `tool_choice` を 400 にする)。
- **`null` は無いのと同じ。** クライアントによっては、設定しない欄を `null` で送る。
- **OpenAI 互換の `max_tokens`。** 本物の OpenAI の推論モデルの一部は `max_tokens` を断り `max_completion_tokens` を求める。llama-server・Ollama の互換口・古いモデルは `max_tokens` が通る。行からは系統しか分からないので `max_tokens` で送り、docs に書いた (残したことを参照)。

## 道具の呼び出しの途中を流すこと (見送った)

R2 の報告にあった「道具の呼び出しがストリームの最後にまとめて出る」は、直さなかった。

- **Ollama の行は、呼び出しを丸ごと 1 回で渡す。** 引数の途中というものが無いので、流しようがない。ローカルの行の主力がこれ。
- **Anthropic のサーバーは、`eager_input_streaming` を付けない道具の引数を、完成するまで溜めて渡す。** 付けると API が引数を検査しなくなり、不完全な JSON が流れる。今は書き込みの道具 (カードを描くもの) だけに付けている (`convert_tools`)。互換 API の呼び手の道具に付けると、呼び手の SDK が壊れた JSON を受ける可能性が出る。
- OpenAI 互換の側 (llama-server など) は断片を送るが、`LlmClient` は `ReplySink` に本文と思考と書き込みの下書きしか渡さず、道具の引数の断片の口が無い。足すなら、`StreamEvent`・`ReplySink`・3 つの蓄積器・2 つの書き手 (OpenAI のチャンクの `index`、Anthropic の `content_block` の開閉と署名待ちの本文の保留) をそろえて変えることになる。得るのは一部の行の見え方だけで、行のサーバーの都合で大半の行は変わらない。
- 以上から、今は見送り、`docs/ai-router.md` に「引数の途中は流れない」と理由を書いた。呼び手の SDK は、呼び出しが済んでから (OpenAI の `finish_reason` か Anthropic の `content_block_stop` のとき) 引数を読めばよく、読み方としては同じ。

## 試験

- `cargo test -p rag-core --lib llm`: 49 件通過。新規:
  - `llm_call` の 4 件 (各系統の場所の対応・欄が空なら本文が変わらない・道具が無いと強める欄は送らない・終わり方の言葉の往復)。
  - `a_call_without_options_sends_none_of_them` (3 系統とも、欄を渡さない呼び出しの本文に `top_p`・`stop`・`response_format`・`tool_choice` が無く、Anthropic は `max_tokens` が既定のまま、Ollama の `options` は行の温度と窓だけ)。
  - `the_call_options_reach_each_family_in_its_own_fields` (本文に欄が入る・行の温度より先・Anthropic の `output_config` に effort と format が並ぶ・Ollama の強める `tool_choice` と Anthropic の `json_object` は何も送らず断る)。
  - `a_reply_cut_at_its_length_says_so` (3 系統 × 非ストリーム・ストリームで `Length`、道具の呼び出しは長さに負ける)。
- `cargo test -p ai-router`: 76 件通過 (前は 72 件)。新規 4 件:
  - `the_options_of_a_request_reach_each_row_in_its_own_form`: OpenAI・Anthropic で受けて 3 系統の行へ、非ストリーム・ストリームの 12 通り。偽の上流が受けた本文に欄が入っていること、Anthropic の行へは `temperature`・`top_p` が行かず `X-AI-Ignored: temperature,top_p`、Ollama の行へ強める `tool_choice` は 400 で何も送られないこと。
  - `a_request_without_options_sends_none`: 欄の無い要求は、どの行の本文にも欄を足さない (最初に書いたとき、Anthropic の形の要求の `max_tokens` が Ollama の `num_predict` に出て、試験が落ちた。形が持つ必須欄なので、試験の方で外した)。
  - `options_that_cannot_be_taken_are_refused_by_code`: 11 通りのコード・`null` と `auto` は欄でない・`max_completion_tokens` は `max_tokens`。
  - `a_reply_cut_at_its_length_ends_as_length`: 3 系統の行の「長さで切れた」が、OpenAI の形で `length`、Anthropic の形で `max_tokens`。非ストリーム・ストリーム。
- `cargo test -p fs --lib`: 1625 件通過、4 件落ち。`a_child_cannot_read_the_workers_environment`・`pdftotext_and_soffice_give_the_text_through_the_converter` は前から落ちる 3 件のうち 2 つ。`ai_chat::voice::tests::a_short_recording_comes_back_as_words_and_is_not_kept` は並行実行の揺れで、単独で流すと通る。`services::user_jobs::tests::a_job_reserves_the_disk_until_its_work_is_over` は単独でも `OutputQuota` で落ちる (空きが 116G あると、試験が空きの 1/4 の大きさの元ファイルを作り、利用者ごとの出力の上限を超えるため。`user_jobs` も試験も、この段では触っていない)。
- `cargo clippy --workspace --all-targets -- -D warnings`: 0 件 (前からの `subtitle_translate.rs` の `await_holding_lock` 1 件を除く)。

## 残したこと

- 道具の呼び出しの途中を流すこと (上の理由)。
- 本物の OpenAI の推論モデルの `max_completion_tokens`。行が「本物の OpenAI か」を知らないので、`max_tokens` で送る。必要になったら、400 の文に `max_completion_tokens` が出たときに送り直す仕組み (今の思考の欄の `refuse_thinking` と同じ形) を足す。
- Anthropic の `stop_reason: "stop_sequence"` のとき、どの止め文字かを示す `stop_sequence` 欄は `null` のまま (`FinishReason::StopSequence` は系統を越えて 1 つの値で、止め文字の文字列を持たない)。
- Anthropic の `top_k`・`disable_parallel_tool_use`、OpenAI の `seed`・`frequency_penalty`・`presence_penalty`・`logit_bias`・`n` (2 以上)・`logprobs`・`parallel_tool_calls` は、この段の範囲 (6 つの欄) の外なので読まない。
- 実機の SDK (Claude Code・OpenAI SDK) での通しは、R2 と同じく未。AI-Router は R7 まで dev に入れない。

## コミットと dev

- コミット `7ae91509` (main に push 済み)。作業ツリーに別列の書きかけ (A5 の `src/`・F3 の画面) があるので、`git commit -- <自分のパス>` で入れた。方針の文書は A5 の行が同じファイルにあったので、その行だけを一時的に HEAD の形に戻してからコミットし、すぐ戻した (A5 の行は A5 のコミットに入る)。
- dev (`rag-system-dev`): `7ae91509` の `fs` と `rag_index_worker` を release で作り直し (HEAD を `git archive` して `clean-src` に展開)、`rag-backend` と `rag-index-worker` を入れ直した。バイナリに `7ae91509` が入っていること、サービスが起動することは確かめた。スキーマは変えていない。同じ時刻に別のセッションも `clean-src` を作り直していて、こちらの最初のビルドは展開し直された `clean-src` を読めず落ちた。そのセッションのビルド (同じコミット) が済むのを待って使った。
- AI-Router は R7 まで dev に入れない。

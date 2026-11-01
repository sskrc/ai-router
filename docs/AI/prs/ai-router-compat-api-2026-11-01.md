# AI-Router の互換 API (段 R2、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/done/ai-router-2026-11-01.md) の R2。設計は §2・§6。前の段は [ai-router-skeleton-2026-11-01.md](ai-router-skeleton-2026-11-01.md) (R1)。束と行の枠は [llm-bundles-2026-11-01.md](llm-bundles-2026-11-01.md) (B2) と [chat-turn-limits-and-fair-slots-2026-11-01.md](chat-turn-limits-and-fair-slots-2026-11-01.md) (A3) で `rag-core` に入っている。利用者向けの文書は [docs/ai-router.md](../../ai-router.md)。

## 何を変えたか

AI-Router が、標準の SDK から呼べるチャットの API を出す。`rag-core` は変えていない。

| 何 | どこ |
| --- | --- |
| `GET /v1/models`・`GET /v1/models/{id}`。トークンが使える行と束。OpenAI の一覧と Anthropic の一覧の欄を 1 つにして、どちらの SDK でも読める。束の能力は中の行の最小 (`Capabilities::least`) | `router/src/models.rs`・`completion.rs` |
| `POST /v1/chat/completions` (OpenAI) と `POST /v1/messages` (Anthropic)。ストリームあり・なし。受けた形を、`LlmClient` が取る形 (Ollama 形のメッセージ・OpenAI 形のツール) に読み、選んだ行の API で送り、返事を受けた形に書き直す。3 つの形 × 3 つの形の全部の組が通る | `chat_request.rs`・`openai_wire.rs`・`anthropic_wire.rs`・`completion.rs` |
| ツールは定義も呼び出しもそのまま通す。ルーターは動かさない。ツールの結果は呼び手が次の要求で返す | 同上 |
| 束の選び方は `llm_bundles::choose_member`。前にそのトークンが同じ束で使った行 (ルーターが覚える) の枠が空いていればそれ、空いていなければ `row_choice` の順。落ちている行は避ける | `completion.rs` |
| 行の枠は `llm_slots`。**トークンの id を利用者として渡す**ので、トークンごとに公平に配る。待ちが 32 件を超えると `429 queue_full`、600 秒待っても取れなければ `503 rows_busy`。`SlotTimeout` は後者のコード | 同上 |
| クラス (§2): `X-AI-Priority`・`service_tier: "flex"`(`batch`)・`"priority"`(`interactive`) を読み、トークンの `max_class` に下げる。トークンごと・クラスごとの同時実行数を超えると `429 too_many_running`。`rate_per_minute` を超えると `429 rate_limited`。どちらも `Retry-After` つき | `limits.rs` |
| Anthropic で受けて Anthropic の行へ送るとき、思考を署名ごと返し、呼び手が返してきた思考を署名ごと同じ行に届ける (`bind_blocks` の印を、行とツールから、公開の `anthropic_compat::bind_blocks` で付け直す)。形が替わるとき、束が前と別の行に替えたとき、署名のない思考は外す | `completion.rs` の `attach_thinking`・`anthropic_wire.rs` |
| 答えた行とクラスを、応答のヘッダ `X-AI-Row`・`X-AI-Class` に | `completion.rs` |
| エラーの形を、OpenAI の SDK と Anthropic の SDK のどちらも読める 1 つの形にした (`{"type": "error", "error": {"type", "code", "message"}}`。`message` は `code`)。`retry_after` を持てる | `api.rs` |
| R1 の束 (`{name, rows}`) を、B2 の `rag_core::llm_bundles::ModelBundle` (`{id, label, members}`) に読み替えた。検査は `check_model_bundles` (RAG-System の設定と同じ)。DB の `bundles` の表と `ai_router bundles set` の JSON も替わった。`capabilities` の束に `label` と能力を足した | `bundles.rs`・`schema.sql`・`cli.rs`・`capabilities.rs` |
| 死活の登録簿を `RowLiveness` として渡した (落ちたと見つけた行だけ「答えない」。まだ聞いていない行は答える) | `liveness.rs` |
| `docs/ai-router.md` に API・クラスと上限・エラーのコードを書いた | `docs/` |

## 判断

- **内部の形は `LlmClient` が取る形。** 新しい中間の型は作らず、メッセージは Ollama 形 (`images` は base64、`tool_calls` の `arguments` は object、`tool` は `tool_call_id` と `tool_name`)、ツールは OpenAI の `function` 形。OpenAI 形のコンバーターも Anthropic 形のコンバーターも `rag-core` にあり、Ollama だけは引数が object でないと断られるので、読むときに object にした。
- **ストリームの最初の 1 つで状態を決める。** 行が最初に失敗したとき (鍵が違う・サーバーが落ちた) は、200 を出してから event で言うのでなく、HTTP の 502 で返す。流れ始めてからの失敗は、各形の error event。
- **思考の署名は、全体が終わってから分かる。** モデルを呼ぶ口 (`ReplySink`) は思考と本文の文字だけを渡し、署名は最後の `AssistantReply::wire_blocks` に入る。Anthropic の行の思考は、思考の文字を流しながら、そのあとの本文を署名が分かるまで持ち、署名で思考を閉じてから本文を出す。署名しない行は本文も流す。
- **前の行の覚えは、トークンと束ごとにメモリの中。** 覚えている行と今の行が違うときだけ、思考を外す。覚えがないとき (最初・再起動のあと) は外さずに送る。再起動の直後に、前の行と違う行が選ばれると、署名を受け付けない行に送ることが 1 回だけ起こりうる。
- **同時実行の数は、枠を待っている間も数える。** 枠を待つ要求を数えないと、同時実行の上限が待ち行列の長さを守らない。
- **`batch` は窓の外で断らない。** 方針 §4 は窓 (R3) と一緒に入れる。いまの `batch` は、同時実行の上限だけを受ける。
- **名前は行の id か束の名前だけ。** モデルの名前 (`gemma4` のような上流の名前) では呼べない。同じ名前の行が複数あると、どれか決められないため。
- **行の API キーはログにも答えにも出さない。** 失敗は行の id と 200 字までの理由だけをログに出す (要求の中身は出さない)。応答は `upstream_error` というコードだけ。

## 方針と違うところ・できないこと

- **`max_tokens`・`temperature`・`top_p`・`stop`・`response_format`・`tool_choice` (`none` 以外) は、受けて捨てる。** モデルを呼ぶ口 `LlmClient::chat` にその入力がなく (Anthropic の行は `max_tokens` を 16384 に固定している)、`rag-core` は読むだけの段なので足せなかった。`tool_choice: "none"` は道具を渡さないことにした。これらを通すには、`rag-core` に呼び出しの欄 (`CallOptions` のようなもの) を足す段が要る。**決めて、列「後」に頼む必要がある。**
- **終わり方は 2 通りだけ。** `AssistantReply` が理由を持たないので、`stop`・`end_turn` と `tool_calls`・`tool_use` だけ。長さの打ち切りは区別しない。
- **Anthropic の `redacted_thinking` は、ストリームでは出さない。** 非ストリームは行の返事のブロックをそのまま返すので出る。ストリームでは思考の文字と署名だけを組み立てる。
- **道具の呼び出しはストリームの最後にまとめて出る。** 行のサーバーが呼び出しを返事の最後に渡すため (`AssistantReply` が持つのは全部そろった呼び出し)。引数の途中は流れない。
- **画像は `data:` の URL と base64 だけ。** 別の URL は取りに行かない。音声・文書のブロックは断る。
- **Ollama の行にまだ無いモデルは取りに行かない** (`NoPull`)。502 になる。
- **`X-AI-Priority` を持たない OpenAI 互換の呼び手の `batch`** は、いまは同時実行の数だけで受ける (窓は R3)。

## 試験

- `cargo test -p ai-router`: 72 件通過 (R1 の 35 件 + 新規 37 件)。`completion` の 18 件は 5 回続けて通り、ゆらぎなし。
  - 形の組み合わせ (`every_family_in_reaches_every_family_out`): OpenAI・Anthropic で受けて、OpenAI・Ollama・Anthropic の行へ、ストリームあり・なしの 12 通り。本文・道具の呼び出し・`X-AI-Row`・`X-AI-Class`・行のサーバーが受けた形。
  - `usage_and_the_end_of_the_reply_are_reported`・`a_tool_result_goes_to_each_family_in_its_own_form` (引数は OpenAI へ文字列、Ollama へ object、Anthropic へ `tool_use`・`tool_result`)・`an_image_goes_to_each_family_as_it_takes_one`。
  - 思考: `an_anthropic_rows_signed_thoughts_come_back_to_it` (署名が本文より先に閉じる・呼び手が返した署名がそのまま行に届く・署名のない思考は送らない・別の形の行には届かない)・`a_bundles_thoughts_do_not_move_to_another_row` (束が別の行に替えると外れる)。
  - 束: `a_bundle_keeps_its_row_and_goes_round_a_full_one`・`a_bundle_goes_round_a_row_that_is_down` (全部落ちると 503)。
  - クラスと上限: `the_class_is_read_and_lowered_to_what_the_token_may_have`・`a_token_over_its_running_requests_gets_a_429_with_retry_after`・`a_token_over_its_requests_a_minute_gets_a_429`・`limits` の 3 件。
  - 枠: `a_full_row_makes_a_request_wait_then_gives_up` (待って 503・待ち 32 件で 429)・`the_slots_of_a_row_are_given_round_the_tokens` (a1・a2・a3・b1 の順に並べて、走る順が a1・b1・a2・a3。利用者を固定の文字列にすると落ちることも確かめた)。
  - 後始末: `a_caller_that_goes_away_gives_the_request_back` (ストリームの途中で呼び手が切ると、枠と同時実行の数が返る)・`a_failing_row_is_a_502_whole_and_streamed` (3 つの形の行が落ちる。行の返事の中身は答えに出ない)。
  - 一覧と方針: `the_models_are_what_the_policy_gives`・`a_token_without_the_llm_service_is_refused_and_a_bad_body_is_named`。
- `cargo clippy -p ai-router --all-targets -- -D warnings`: 0 件。
- 実機 (ホストの Ollama の gemma4:e4b、ビルドした `ai_router serve`): `GET /v1/models` が行と束を返し、OpenAI の `/v1/chat/completions` (非ストリーム・ストリーム + ツール) と Anthropic の `/v1/messages` (ストリーム) が答えること、ツールの呼び出しが OpenAI の形で出ること、`X-AI-Row`・`X-AI-Class` が付くことを確かめた。

## 残したこと

- 上の「できないこと」。特に、サンプリングの欄 (`max_tokens` など) を通すための `rag-core` の変更。
- 窓の外の `batch` を断ること・`use_model` で GPU を借りること (R3)。互換 API の LLM の呼び出しを `use_model` に通すのは R3 の項目 5。
- 外から `/v1/models` を使うクライアント (Claude Code など) を実機の SDK で通すこと。形は SDK の読む欄に合わせたが、実際の SDK では試していない。
- AI-Router は R7 まで dev に入れない。

## コミットと dev

- コミット `faa63d82` (main に push 済み)。dev には入れていない (AI-Router は R7 まで dev に入れない。RAG-System のバックエンドも変えていない)。
- 作業ツリーに別列の書きかけ (`core/src/settings.rs`・`src/ai_chat/*`・画面) があるので、`git commit -- <router と文書のパス>` で自分のものだけを入れた。

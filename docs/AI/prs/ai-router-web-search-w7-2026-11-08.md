# 互換 API が `messages` の途中の `role: "system"` を受ける (段 W7、2026-11-08)

方針は [ai-router-web-search-2026-11-07.md](../plan/done/ai-router-web-search-2026-11-07.md) の W7。W5 の残り (4: Claude Code) を閉じる段で、W5 の記録は [ai-router-web-search-w5-2026-11-08.md](ai-router-web-search-w5-2026-11-08.md)。サーバー側の `web_search` は [W2](ai-router-web-search-w2-2026-11-07.md)、思考の署名は [anthropic-thinking-signature-tool-search-2026-10-28.md](anthropic-thinking-signature-tool-search-2026-10-28.md)。利用者向けは [docs/ai-router.md](../../ai-router.md) の「途中の `system`」と「エージェントの CLI を向ける」。

**結論**: AI-Router の Anthropic 互換 API (`POST /v1/messages`) が、`messages` の途中の `role: "system"` を、Anthropic の取り決め (Mid-conversation system messages) に沿って受ける。OpenAI 互換・Ollama の行には同じ位置に、Anthropic の行には最上位の `system` に写し、写したことで署名が合わなくなる思考は送らない。dev で、Claude Code 2.1.319 が中継なしで最初の要求から答えまで通り、WebSearch も動いた。

読むだけの子のレビュー (公式の文書の読み直し・無作為の会話 3,000 本で署名の性質・壊し方 3 つ・実機の `claude -p hello`) の指摘を直してからコミットした。直したのは次の 7 つ:

- `docs/connect-apps.md` の「Claude Code は 400 で落ちる」を、確かめた事実に直した。
- サーバー側の呼び出しが結果を待つ間の `system` を断るようにした。送り返すと、呼び出しと結果の間に `system` が入るため (下の「置ける場所」)。
- 送り返されたブロックの順の検査 (`History`) を、ブロックごとに一定の手間にした。W2 からあった 2 乗の手間を除いた (下の「大きさ」)。
- 何も言わない `system` が 1 つの位置 (呼び手のツールの結果の前) で `invalid_web_search_block` になっていたのを直した。
- turn-scoped の差を文書に書いた。
- 画像を「確かめたこと」に移した。
- 方針に W8 (Anthropic の行に位置のまま送る) を足した。

## 公式の取り決め (2026-11-08 に読んだ)

出典: [Mid-conversation system messages and tool changes](https://platform.claude.com/docs/en/build-with-claude/mid-conversation-system-messages)・[Effort](https://platform.claude.com/docs/en/build-with-claude/effort) の「Change effort mid-conversation」・[Messages API の参照](https://platform.claude.com/docs/en/api/messages) (`SystemMessageParam`)。

### 確かめたこと

- **ある**: Messages API の `messages` の役割に `system` がある (`SystemMessageParam`)。beta の見出しは要らない。使えるモデルは Fable 5.1・Mythos 5.1・Fable 5・Mythos 5・Mythos Preview・Opus 5.5・Opus 5・Sonnet 5.5・Haiku 5.5・Opus 4.8。**Sonnet 5 には無い** (「最上位の `system` を使う」)。
- **中身**: 文字列か、ブロックの並び (`text`。beta で `tool_addition`・`tool_removal`)。`text` のブロックに `cache_control` を付けてよい (turn-scoped のものを除く)。Messages API の参照の `SystemMessageParam` の `content` は `string | TextBlockParam[]` だけで、**画像は持てない** (実装の `400 unsupported_content` は合っている)。
- **意味**: そこから先に効く運用者の指示で、最上位の `system` と同じ重み。食い違えば、後の `system` のメッセージが先のものと最上位の `system` より勝つ。ツールの結果や取ってきた文書など第三者の文を入れてはいけない (運用者の重みを持つため)。
- **置ける場所**: 何かを言うメッセージは、`user` の直後 (ツールの結果だけの `user` も)、またはサーバー側のツールの結果で終わる `assistant` の直後で、`assistant` の前か末尾。先頭は不可。`tool_use` とその `tool_result` の間は 400。続く `system` のメッセージはまとめて 1 つとして判じる。中身が空で `output_config.effort` だけのものはどこでもよい。
- **`clear_at`** (beta `mid-conversation-system-clear-at-2026-08-21`): `"never"` (既定) と `"next_user_message"`。後者は、後ろに `user` のメッセージが来たら何も言わなくなる (配列には残し、そのまま送り返す)。`assistant` の続き・サーバー側のツールのループでは消えない。
- **`output_config.effort`** (beta `mid-conversation-output-config-2026-07-01`): 中身が空のメッセージで深さを変える。新しい入力のある `user` の直後なら、その返事から。ほかの位置なら、次の新しい入力のある `user` から。ツールの結果だけの `user` は新しい入力ではない。次に変えるまで続く。
- **思考**: Claude 5.1 以降は、思考のブロックより前の会話が変わると、その思考は前の部分の検査 (prefix check) に落ちる。送った `system` のメッセージを書き換える・消すと、それより後の思考がすべて落ちる。最上位の `system` を書き換えると、全体のキャッシュが外れる。

### 確かめられなかったこと

- 結果の無い `server_tool_use` で止まった (`pause_turn`) `assistant` の直後に置けるか。文書の「止まった」は「サーバー側のツールの結果で終わる」と書かれている。→ 断る (`400 invalid_message`。下の「置ける場所」)。止まった発言は、結果ではなく呼び出しで終わる。
- `output_config` の無い空のメッセージの扱い。→ 受けて、何も送らない。
- Sonnet 5 に送るとどのエラーになるか、思考の検査が最上位の `system` の文字そのものを見るか (10-28 の実物のエラーは `tools` の違いを名指した)。→ 最上位の `system` が変われば合わないものとして扱う (下の「署名との関係」)。

## Claude Code が送る形 (中身は書かない)

dev に、要求の形だけを書く通り抜けの中継を置いて見た (scratchpad。リポジトリに入れていない)。

- 1 回目: `messages` は `[user (text 2 つ), system]`。`system` の中身は、既定の betas では `cache_control` つきの `text` のブロック 1 つ、`CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS=1` では文字列。メッセージに `clear_at`・`output_config` は無い。
- 道具の結果を返す要求: `[user, system, assistant (thinking・tool_use), user (tool_result)]`。会話が進んでも `system` は 2 番目のままで、後ろに積まれる。2 回目からは、同じ文が文字列になる (`cache_control` が後ろへ移る)。
- WebSearch の要求: `tools` は `web_search_20250305` 1 つ、`messages` は `user` 1 つで、`system` のメッセージは無い。

## 決めたこと (取り決め)

- **読み方** (`anthropic_wire::Notes`・`Note`): 中身は最上位の `system` と同じ関数 (`read_blocks`) で読む。文字列と `text` のブロックの並びが同じ文になる (Claude Code の 1 回目と 2 回目が同じに写る)。画像・`tool_addition`・`tool_removal`・ほかのブロック・文字列でも並びでもない値は `400 unsupported_content` (今までの `user`・最上位の `system` と同じ)。空 (空白だけ・空の並び・`null`) は何も言わない。
- **置ける場所** (何かを言うメッセージについて):
  - 呼び手のツールを呼んだ `assistant` の直後 (結果の前) にあれば `400 invalid_message`。Anthropic も断る。OpenAI の形の行は、呼び出しのすぐ後に結果を要るので、その順で送れない。
  - **サーバー側の呼び出しが結果を待つ間** (`pause_turn` で止まった返事の後、呼び手のツールと同時の返事の後。呼び手のツールの結果の後も) にあれば `400 invalid_message` (`Notes::system` が `History::waits_for_results` を見る)。その呼び出しの結果は次の返事の最初に来る。受けると、その返事を送り返す次の要求で `system` が呼び出しと結果の間に入る。レビューの実測では、中の並びが `[user, assistant, system, tool, assistant, user]` (呼び手のツールと同時の形は `[user, assistant, tool, system, tool, assistant, user]`) になり、OpenAI の形の行の厳しいものは上流の 400 (→ `502 upstream_error`) を返す。その返事を作った要求の中の並び (`[assistant, tool, system]`) とも違う。呼び手のツールの結果の後は、Anthropic の置き場所の決まりでは受ける位置だが、送り返す次の要求は Anthropic の決まり (呼び出しと結果の間は 400) にも触れるので、ここで断る。Claude Code の形 (呼び出しと結果の間に `system` が無い) は通る。
  - **Anthropic が断る残りの場所 (先頭・`assistant` の直後・`user` の直前) は受ける**: 行にとって同じ意味になり、OpenAI の形 (`/v1/chat/completions`) は前から `system` をどこでも受けるため。方針の試験の並び (`[system, user]`・`[user, assistant, system, user]`) もこれに合う。
  - 何も言わないメッセージは、どこにあっても受ける (行に送らない)。
  - `system` のメッセージしかない `messages` は `400 messages_missing`。
- **`clear_at`**: `"next_user_message"` は、後ろに `user` のメッセージがあれば送らない。`"never"`・無しはいつも送る。ほかは `400 invalid_message`。beta の見出しは見ない (互換 API はほかの beta も見ない)。Anthropic が 400 にする 3 つ (turn-scoped に `output_config` を付けたもの・`cache_control` を付けたもの・直後が `user` のもの) は受ける (行にとって同じ意味になるため。`output_config.effort` も読む)。`docs/ai-router.md` の「Anthropic と違うところ」に書いた。
- **`output_config.effort`**: 文書の決まりで、この要求の返事の深さ (`ChatRequest::level`) を決める。要求の `output_config.effort` より先。知らない深さは、要求の `output_config.effort` と同じく読み飛ばす。
- **OpenAI 互換・Ollama の行**: `{"role": "system", "content": 文}` を会話の同じ位置に入れる (`llm_wire::openai_compat` も Ollama もそのまま送る)。
- **Anthropic の行**: `llm_wire::anthropic_compat::convert_messages` が、`system` のメッセージを順に最上位の `system` に足す (`\n\n`)。位置は伝わらない。これを選んだのは、途中の `system` を受けないモデル (Sonnet 5) と、Anthropic の形の互換のサーバーにも通る形だから。`llm-wire` は変えていない。

### 署名との関係

- Anthropic の行の思考は、行に送った最上位の `system` と前のメッセージに結び付く。途中の `system` を最上位に足すので、**思考より後に `system` のメッセージが言われると、その思考が作られたときの `system` と今の `system` が違う**。turn-scoped のものが、思考のときは言われていて今は消えている場合も同じ。
- そこで、`assistant` の発言ごとに、作られたときと今とで行に送る `system` が同じかを見て (`Notes::keeps_thoughts`。後ろに言われる `system` があるか・思考のときに言われていた turn-scoped のものが今は消えているか)、違えば思考を外して送る (本文と `tool_use` は送る)。`bind_blocks` が `tools` の違いで外すのと同じ考え。外すのは前から続く並びの思考なので、API は受ける (10-28 の `tools` の外しと同じ)。
- Claude Code の形 (`system` は 2 番目のまま動かない) では、思考は外れない。W2 のループの歩の間は、ルーターが `system` を足さないので外れない。行が替わったとき (R2) は、今までどおり全部外れる。
- 別の形として、Anthropic の行に `role: "system"` をそのまま送れば思考は外れない。ただし `llm-wire` の変更と、行がそれを受けるか (モデル・互換のサーバー) の印が要る。この段ではしていない。方針に **W8** として記録した (最上位に寄せる形は 400 の道が無くどの行も受けるが、Anthropic が勧める「ツールの結果ごとに turn-scoped の念押しを足す」形では、要求のたびに最上位の `system` が変わり、ループの途中のものも含めて全部の思考が毎回外れ、キャッシュも `system` から先が毎回外れる。400 にはならない)。

### W2 との関係

- 送り返されたブロックの順の検査 (`History`) は、位置を `system` でないメッセージの番号で数える (`parse` の `turn`)。だから何も言わない `system` は、呼び出しと呼び手の結果の間 (`[…, assistant (server_tool_use・tool_use), system (空), user (結果)]`) にあっても `invalid_web_search_block` にならない。要求の終わりも、`system` でない最後のメッセージ。
- 言う `system` は、サーバー側の呼び出しが結果を待つ間は断るので、残った検索の結果は今までどおり要求のメッセージの末尾に足せば、その呼び出しのすぐ後になる (`run_pending` は W2 のまま。一度入れた「後ろの `system` より前に挿す」処理は要らなくなったので戻した。挿す処理は残った検索ごとに後ろを動かし、件数の積の手間だった)。
- `encrypted_content` の読み戻しの位置 (`open`)・思考の位置 (`thinking_blocks`) は、`ChatRequest::messages` の位置で持つので、`system` を同じ位置に入れても合う。

### 悪意のある呼び手

- 呼び手は最上位の `system` を元から書けるので、途中の `system` で行に渡せる指示は増えない。ルーターが作る文 (検索の結果) は `tool` のメッセージで、`system` には入らない。
- 署名: 途中の `system` で思考が外れるのは、その呼び手の会話だけ。合わない署名を行に送る道は作らない。
- 大きさ: `system` のメッセージは本文の上限 (`MAX_BODY_BYTES`) に入る。`system` のメッセージの読みは素通し 2 回 (`Notes::read` で中身を読み、本体の読みで順に取り出す)。文は `read_blocks` で 1 回写し、そのあとは動かすだけ。
- 送り返されたブロックの順の検査 (`History`) は、W2 から、結果を待つ呼び出しの数 P に比例する手間をブロックごとにかけていた (`block` の `pending.iter().any`・`ended` の `trailing.contains`・`answered` の `position` と `remove`)。レビューの実測では `parse` だけで P=8k が 1.07 秒・16k が 3.9 秒・32k が 14.0 秒。結果を待つ呼び出しは、いつも 1 つの発言のもの (後の発言は、その結果で始まるしかない) なので、その発言の番号・呼び出しの id から位置への表 (`HashMap`)・末尾の呼び出しの数だけを持ち、どの検査もブロックごとに一定の手間にした。順序の決まりは変えていない (W2 の試験がそのまま通る)。直した後の debug ビルドの `parse`: 答えた呼び出し 32,000 (結果 32,000)・`system` 32,000・結果を待つ呼び出し 32,000 の会話で 0.94 秒、その 8 分の 1 で 0.097 秒 (比 9.8。2 乗なら 64)。試験 `a_long_conversation_is_read_in_its_length` が、この比が 24 より小さいことを見る (3 回の速い方で比べる)。
- `/v1/chat/completions` は変えていない。

## 何を変えたか

| 何 | どこ |
| --- | --- |
| `role: "system"` を読む (`Note`・`Notes`: 中身・`clear_at`・`output_config.effort`・置ける場所 (結果を待つ間を含む)・思考を送るか)。`History` に渡す位置を `system` でないメッセージの番号にする (`turn`)。`system` だけの `messages` は `messages_missing`。`read_assistant`・`Said::push_to` が思考を送るかを受ける | `router/src/anthropic_wire.rs` |
| `History` を、結果を待つ呼び出しの表 (`HashMap`)・その発言の番号・末尾の呼び出しの数で持つ (ブロックごとに一定の手間)。`waits_for_results`・`take_pending`。`Pending` から発言の番号を外した。`run_pending` の説明 | `router/src/web_search.rs` |
| `request.searches.take_pending()` | `router/src/completion.rs` (1 行) |
| 試験 | `anthropic_wire::tests` (6 件を足し、`role: system` を 400 とした期待を替えた)・`completion::tests` (2 件)・`web_search::tests` (2 件) |
| 利用者向け | `docs/ai-router.md` (いま動くもの・エラーの表・「途中の `system`」・「エージェントの CLI を向ける」)・`docs/connect-apps.md` (「エージェントの CLI をつなぐ」の確かめた範囲) |

前の試験 `what_the_router_cannot_take_is_refused_by_code` は `[{"role": "system", …}]` を `invalid_message` と決めていた。Anthropic の API が `system` の役割を持つので、その期待を「Anthropic に無い役割 (`developer`・`tool`・無し) が `invalid_message`」に替え、`system` だけの `messages` は新しい試験で `messages_missing` と決めた。

## どう確かめたか

- 試験 (足したもの):
  - `system_messages_are_said_at_their_place` (`[user, system]`・`[user, assistant, system, user]`・`[system, user]`・続く複数・文字列とブロックが同じ・空・`clear_at`)
  - `a_system_message_that_cannot_be_said_is_refused` (数・並びでないブロック・画像・`tool_addition`・文書・`clear_at` の値・呼び出しと結果の間・結果の無い呼び出しの後・`system` だけ)
  - `a_system_message_waits_for_the_results_of_the_server_tool` (レビューの 2 つの形と、`pause_turn` の後・呼び手の結果の後の `system` が `invalid_message`。何も言わない `system` は、呼び出しと呼び手の結果の間でも通る)
  - `a_long_conversation_is_read_in_its_length` (上の「大きさ」)
  - `a_system_messages_effort_holds_from_its_turn`
  - `a_thought_goes_back_only_under_the_system_messages_it_was_made_with`
  - `a_system_message_amid_the_conversation_reaches_each_family` (3 系統の行・ストリームあり・なし: 行に届いた並び)
  - `a_system_message_said_after_a_thought_leaves_it_out` (署名の行・`X-AI-Prefer-Row`・行の替わり)
  - `system_messages_keep_their_place_through_the_searches` (ループの歩・送り返しを 2 回続けて、前の並びが変わらない。`pause_turn` の後と呼び手のツールと同時の後の `system` が 400 でモデルを呼ばない。何も言わない `system` を挟んだ続きと、その返事を送り返す次の要求で、どの結果も呼び出しのすぐ後)
  - `an_anthropic_rows_thoughts_and_the_system_messages`
- 試験が効くか: 思考をいつも送る・要求の終わりに後ろの `system` を数える・置き場所の検査を外す・結果を末尾に足す、の 4 つの壊し方で、それぞれ足した試験が落ちることを見た (レビューの前、scratchpad の木で。レビューも別の 3 つの壊し方で見た)。
- 全体 (作業ツリー = HEAD 6ce8063 にこの段の変更だけ。途中は別の段の書きかけで `llm-wire` が組めなかったので、HEAD b992935 に `router/src` の 4 ファイルだけを重ねた scratchpad の木 (別の `CARGO_TARGET_DIR`) でも同じものを流した。レビューの直しの後は作業ツリーで流し直した):
  - `cargo test --workspace --locked`: 全部通過。router 395 (この段で +10。レビューの前は 393)・core 307・contract 13・凍結の写し 186+3・`llm-wire` 99・client 11・image 7+7。RN7 の番人 (`router/src/guards.rs`)・`llm-wire` の番人も中で通った。
  - `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0。
  - `scripts/check-pack-crates.sh`: 通過。`chat/apps/backend-rs` の `cargo check --workspace --locked --all-features --all-targets`: 通過 (`chat/` は変えていない)。
  - `python3 -P scripts/check-doc-links.py`・`check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests` (24 件): 通過。
- **標準の SDK**: W2 の確かめ (scratchpad の `w2/sdk`: 本物の `ai_router serve` を模擬の SearXNG と模擬の行に向ける) を、作業ツリーの `ai_router` で流し直して 29 件通過。同じ口に、途中の `system` の確かめ (scratchpad の `w7/tools/sdk_system.py`) を足して通過: `[user, system]` のブロックと文字列・ストリーム・`[system, user]`・`system` の後の検索・送り返しの後ろの `system`・`pause_turn` の後と呼び手の結果の後の `system` の `BadRequestError` (`invalid_message`)・何も言わない `system` を挟んだ続き・呼び手の結果への返事を送り返して後ろに `system`・呼び出しと結果の間の `BadRequestError` (`invalid_message`)・画像の `BadRequestError` (`unsupported_content`)。`anthropic` 0.125.0 と 2.6.0 の両方。ルーターのログに語と結果は出ない (W2 の確かめのまま)。

### 実機 (dev、`ai-router-dev`)

- HEAD にこの段の `router/src` のファイルだけを重ねた木 (scratchpad で作った。`~/ai-router-w5-clean` は触っていない) をコンテナの `/var/lib/ai-router-state/dev/w7-src` に置き、ユニットが動かす `rust-target` に `ai-dev-build` で release ビルド (1 分 12 秒) して、`ai-router` を再起動した。はじめは HEAD b992935 で、作業の途中で HEAD が 6ce8063 (`llm-wire` の段) に進んだので、6ce8063 で組み直して下の Claude Code の 3 つを流し直した (どちらも同じに通った)。前のバイナリは `/root/ai_router.before-w7` に写してある。作業ツリーの書きかけは入れていない。
- W5 の再現の要求 (`[user, system (cache_control つきのブロック)]`) が 200。呼び出しと結果の間の `system` は `400 invalid_message`。
- **Claude Code 2.1.319 を中継なしで** (`env -i`、`HOME`・`CLAUDE_CONFIG_DIR` は scratchpad の新しいディレクトリ、`ANTHROPIC_BASE_URL=http://10.172.186.1:28190`、`ANTHROPIC_AUTH_TOKEN` は W5 のアプリのトークン、モデルは `w5-qwen3`)。`--output-format stream-json` の出来事の形だけを数えた:
  - `-p "hello"`: 1 回の行き来で `success`。
  - ファイルを読む道具を許した会話: `Read` を呼び、結果を受け、2〜3 回の行き来で `success`。`API Error` は 0。
  - WebSearch を許した会話 (`CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS=1`): `WebSearch` が 2 回動き、どちらの結果もリンクつきで誤りでなく、3 回の行き来で `success` (b992935 と 6ce8063 の両方で)。
- 要求ごとの状態は、中身を直さない通り抜けの中継 (形だけを書く) を 1 回だけ挟んで見た: 10 の要求がすべて 200。本体の要求 (`tools` 21 個) の `messages` は `[user, system, assistant, user (結果), …]` と伸び、WebSearch の要求 (`web_search_20250305` 1 つ) の 5 回とも応答に `server_tool_use` があった。会話は 6 回の行き来で `success`。
- 既定の betas のまま WebSearch を頼むと、要求は通る (`API Error` 0、`success`) が、モデルは WebSearch を呼ばず、許していない道具を呼ぼうとした (W5 と同じ。モデルの力か道具の出し方かは切り分けていない)。
- **レビューの直しの後**: HEAD 6ce8063 に、この段の `router/src` の 5 ファイル (`completion.rs` を含む) だけを重ねた木で組み直し (1 分)、再起動した。W5 の再現の要求が 200、止まった返事の後の `system` が `400 invalid_message`、隔離した `claude -p "hello"` が `success`、WebSearch を許した会話 (`CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS=1`) が WebSearch 1 回 (結果はリンクつき) で `success`。どれも `API Error` は 0。

## できなかったこと・残したこと

- Anthropic の行 (本物の API) で、途中の `system` を足した会話の署名の往復は、実物で見ていない (dev に Anthropic の行が無い)。試験は模擬の署名の行で見た。
- Sonnet 5 に途中の `system` を送らないことは、最上位に足す形で満たしているが、実物では見ていない。
- **Anthropic の行に `role: "system"` を位置のまま送ること**は、方針の W8 (空) に記録した。`llm-wire` の変更・行が受けるかの印 (本家の API で対応モデルのとき。Sonnet 5 と互換のサーバーは不可)・その行では `keeps_thoughts` の外しを止めること、が要る。
- Anthropic が断る場所 (先頭・`assistant` の直後・`user` の直前) と turn-scoped の 3 つの形は、寛く受けたまま (文書の「Anthropic と違うところ」)。

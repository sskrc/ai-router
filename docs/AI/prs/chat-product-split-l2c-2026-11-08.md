# router が拡張の綴りを `ai_router_client::extensions` から読む (段 L2c、2026-11-08)

方針は [chat-product-split-2026-11-07.md](../plan/open/chat-product-split-2026-11-07.md) の §9 の L2。前の段は [chat-product-split-l2a-2026-11-08.md](chat-product-split-l2a-2026-11-08.md) (`ai-router-client::extensions` に拡張の綴りを置いた)。利用者向けの取り決めは [docs/ai-router.md](../../ai-router.md) の「拡張の見出し」。

L2a の後、拡張の見出しの綴り (`x-ai-priority`・`x-ai-window`・`x-ai-end-user`・`x-ai-prefer-row`・`x-ai-wait-events`・`x-ai-row`・`x-ai-class`・`ai_router_wait`) は、`ai-router-client` の `extensions` と `router/src` の 2 か所に文字で書かれていた。片方だけ変えるとずれるので、L2a は `router/src/client_tests.rs` の試験で突き合わせるだけにしてあった。L2c で router が `extensions` の定数を読むようにし、綴りを 1 か所にした。

## 何を変えたか

| 置き場 | 変え方 |
| --- | --- |
| `router/client/src/extensions.rs` | **足しただけ**: `IGNORED` (`x-ai-ignored`。router が応答に付ける欄で、client に無かった)・`class_of(&str)` (呼び手の綴りから class を読む。大文字小文字を問わず `-` は `_` と同じ。前の router の `parse_class`)。試験は既存の `a_call_asks_for_its_class_its_row_and_its_waits` に `class_name` と `class_of` の往復を足した |
| `router/src/completion.rs` | 見出しの綴り 7 か所 (`END_USER`・`PREFER_ROW`・`WAIT_EVENTS`・`PRIORITY`・`WINDOW` を読む / `IGNORED`・`ROW`・`CLASS` を付ける) を定数に。`class_name`・`parse_class` の写しは消し、`extensions::class_name`・`class_of` を読む |
| `router/src/calls.rs` | `WINDOW` (2 か所)・`IGNORED`・`ROW`・`CLASS`。`class_name`・`class_of` は extensions から |
| `router/src/embeddings.rs`・`search.rs` | `WINDOW`・`ROW`・`CLASS`・`class_name` |
| `router/src/policy.rs` | `class_name` の写し (2 つ目) を消し、extensions を読む |
| `router/src/chat_request.rs` | `WAIT_EVENT` の定義を消し、`wait_data` が `extensions::WAIT_EVENT` を読む |
| `router/src/anthropic_wire.rs`・`openai_wire.rs` | `WAIT_EVENT` を `extensions` から (`chat_request` を通さない) |
| `router/src/turns/run.rs`・`request.rs` | `parse_class` を `class_of` に (`turns` は A1 でチャットの側へ移る。呼び先が変わるだけ) |

見出しの名前・値・エラーのコード (`invalid_priority`・`invalid_end_user`・`invalid_prefer_row`・`invalid_wait_events`・`window_not_supported`)・応答の見出し・待ちの知らせの形・`user-job` の読み方は変えていない。`class_name`・`parse_class` は 1 つずつ (client) になり、class の綴りも 1 か所になった。

## 綴りのずれ

見つからなかった。router の綴りと client の綴りは、見出し 8 つ・`ai_router_wait` のどれも、文字どおり同じ (小文字の `x-ai-…`)。`HeaderMap` の `get`・`insert` は `&'static str` の定数を取るので、型の合わない所も無かった (`HeaderName` や `HeaderValue` の定数は足していない)。`LeaseClass` は `ai-contract` の 1 つの型を router も使っているので、`class_name` の写し 2 つ (`completion.rs`・`policy.rs`) は、そのまま client の関数に替えられた。

client に無かったのは `x-ai-ignored` だけ。`docs/ai-router.md` の取り決め (「X-AI-Ignored」: 読んだが送らなかった欄) のとおり `IGNORED` として足した。

## 番人

`router/src/guards.rs` の `the_router_spells_no_extension_of_its_own`: router の製品のコード (試験のファイル・`#[cfg(test)]` より後ろ・コメント・この番人自身を除く) の行が、`x-ai-`・`ai_router_wait` を (大文字小文字を問わず) 文字で書かないことを見る。黙って通らないように、読んだファイルが 40 を超えること、`completion.rs`・`calls.rs`・`embeddings.rs`・`search.rs`・`chat_request.rs`・`anthropic_wire.rs`・`openai_wire.rs` が `extensions::` を読む行を持つことも見る。試験・文書・コメントは綴りを自由に書ける (試験は綴りで頼むことで、ずれを見せる)。`client_tests.rs` の `the_extensions_are_asked_and_read_in_the_clients_spellings` は、今は綴りでなく挙動 (行の指名・class の応答・待ちの知らせ) を見る試験として残した (本物の router を client の見出しで呼ぶ)。

見ている範囲の限り: `code_lines` は最初の `#[cfg(test)]` から後ろを試験とみなす (ほかの番人と同じ)。`#[cfg(test)] mod tests;` のファイルは名前 (`tests`・`*_tests`・`testing`・`tests/`) で外す。`docs/ai-router.md` に綴りの定数への言及は無かったので文書は変えていない。

## 確かめたこと

- `cd apps/backend-rs && cargo test --workspace --locked`: router 396 (前 395。番人 1 つ)・core 307・llm-wire 99・client 11 (件数は同じで試験の中身を足した)・contract 13・image 7+7・凍結の写し 186 (ignore 1)+3 すべて通る
- `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0
- `scripts/check-pack-crates.sh`: OK (crate の tarball が別の workspace で組め、llm-wire の試験が通る)
- `cd chat/apps/backend-rs && cargo check --workspace --locked --all-features --all-targets`: 通る
- `python3 -P scripts/check-doc-links.py`・`check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests` (24)
- 標準の SDK の確認 (公式の `openai`・`anthropic` の SDK を本物の router につなぐ): 29 件・0 件失敗 (`w2/sdk/run.sh`)、`w7/tools/sdk-run.sh` 0 failed

## 残したこと

- 値としての class の名 (`"interactive"`) が、`router/src/turns/media.rs` の `priority` の JSON リテラルと、試験に残る。リクエストの本体の値で見出しの綴りではなく、`turns` は A1 でチャットの側へ移るので、そのままにした。
- L2b (チャットの `router_call` の写しを消す) が残るので、方針の L2 の行の ✅ は L2b の後。

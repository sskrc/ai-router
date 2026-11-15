# 埋め込みを常駐から外す E3a・E3b (arbiter の規則 5 の撤去とルーターの配線)

方針は [embedding-not-resident-2026-11-15.md](../plan/open/embedding-not-resident-2026-11-15.md) の段 E3a と E3b、事実は
[調査](../research/open/embedding-not-resident-2026-11-15.md)、前の段は
[E1・E2](embedding-not-resident-e1-e2-2026-11-15.md)。2026-11-15。**まだ配備していない** (セットアップは E4・管理画面と型は E3c)。

## E3a (`core/src/arbiter/models.rs`・`router/src/vram.rs`)

埋め込みを、ほかのモデルと**同じ規則**にした。埋め込みだけの規則を全部消した。

| 消したもの | 場所 |
| --- | --- |
| 規則 5・`Row.resident`・`ModelSnapshot.resident` | `models.rs` |
| `yield_requested` の `!resident`・`step` の規則 3 の例外・`room_for` の常駐除外・`room_by_size` の `kept` | `models.rs` |
| `declare`・`forget_resident`・`GpuGroups::declare_model`・`GpuGroups::forget_resident` | `models.rs` |
| `Residents`・`measure` の埋め込みの `continue` | `vram.rs` |

足したもの: **`GpuGroups::forget_unloaded(key, read_at)`**。サービスが自前のアイドルで下ろしたモデルを、表が知らないまま
「載っている」と数え続ける欠陥 (調査 §2 の最後。ai-worker に今ある) への対処。`measure` が `GET /api/ai/status` で
`loaded: false` と読んだ行を、次の 3 つがそろうときだけ表から外す (大きさは `sizes` に残す)。

1. 使い (`uses`) が無い。
2. 最後に使われた時刻 (`last_used`) が、**状態を読み始めた時刻より前**。読んでいる間に使いが取られて返された行は、その状態に
   載っていない (サービスはまだ載せていないか、載せた後だった) ので消さない。
3. 下ろしている最中 (`evicting`) でない。

`loaded` の欄が無い答えは何もしない。`loaded: true` の行には触れない。対象は AI サービスの `/api/ai/status` の道
(ai-worker・whisper・embedding)。自前の API の道 (TripoSR など) と Ollama は変えていない。

### 試験 (期待値は弱めていない。規則 5 の 5 つは「同じ規則」に書き直した)

| 前 | 後 |
| --- | --- |
| `a_resident_model_stays_and_does_not_count` | `the_embedding_model_is_unloaded_for_another_model_like_any_model` |
| `a_resident_model_does_not_queue_behind_a_waiting_model` | `the_embedding_models_use_is_queued_by_class_like_any_other`・`an_interactive_embedding_takes_the_room_before_a_batch_waiter` |
| `a_resident_model_can_be_forgotten_when_it_is_idle` | `an_idle_model_its_service_says_is_not_loaded_is_forgotten`・`a_model_being_unloaded_is_not_forgotten_under_the_unload` |
| `a_resident_model_is_taken_from_the_budget` | `the_embedding_model_takes_its_size_from_the_budget_and_goes_by_age` |
| `batch_work_is_asked_to_yield_…` の常駐の枝 | 同じ試験の中で、埋め込みの batch の使いも譲れと言われる |
| (新) | `the_embedding_model_in_use_is_not_unloaded` |

`vram.rs`: `the_embedding_rows_are_resident_and_leave_with_their_rows` → `a_model_its_service_says_is_not_loaded_leaves_the_table`
(下りた行は消え・載っている行と使用中の行は残り・返したあとの次の巡回で消える)・`a_model_used_while_its_status_is_read_is_not_forgotten`
(時刻の比較の試験)。`an_embedding_server_is_not_asked_for_its_size` → `the_embedding_service_is_asked_for_its_size`
(`/api/ai/status` だけを聞き、`vram_bytes` が行の大きさになる)。

## E3b (ルーターの配線)

| 場所 | 変更 |
| --- | --- |
| `core/src/ai_backends.rs` | `Family::Embedding` の `can_unload` を真に。`needs_group_alone` の埋め込みの例外を消した (`!unloads(row)` だけ) |
| `core/src/config.rs` | `check_ai_endpoints` の変数名。**`normalize_ai_endpoints` が、自分のアドレスにある埋め込みの行の `api_key` を落とす** (決め 2。ホステッド API の行 = OpenAI は残す) |
| `core/src/embedding_server.rs` | ローカルの行は鍵を送らない。探りは `GET /api/ai/status` (`AiService::probe`・モデルは載らない)。ホステッド API は今のまま `GET models` + 鍵。先頭の文書に「ほかのローカルの `/v1/embeddings` サーバーは対応しない」(決め 1) |
| `router/src/embeddings.rs` | `declare_resident` を `model_of` (GPU を使う埋め込みの行のキー) に替えた。バッチごとの使い (`use_key_in`) は残り、**今度は待つ** (`model_wait`・超えれば `503 model_busy`)。順番待ち (クラスの順・16 件ずつ) は変えていない |
| `router/src/window_api.rs` | `declare_resident` を消した。部屋が無ければ窓は `204` |
| `router/src/{completion,server}.rs` | `Serving.embedding_bytes` を消した |
| `router/src/config.rs` | `[arbiter] embedding_mb` と `embedding_bytes()` を消した (`deny_unknown_fields` なので古いファイルは起動しない。互換のコードは無い) |
| `router/src/liveness.rs` | 埋め込みの枝は `EmbeddingServer::probe` のまま (中身が `/api/ai/status` に替わった)。`/health`・`/v1/models` は聞かない |
| `contract/src/ai_services.rs` | `Family::Embedding` の文書の「常駐」を直した (`contract` に `resident` の欄は元から無かった) |
| `router/src/setup_files.rs`・`core/src/setup_script.rs` の試験 | `embedding_mb = 0` の見本を `margin_mb = 256` に |

試験: `embeddings/tests.rs` の `the_embedding_model_is_resident_and_is_never_unloaded` → `the_embedding_model_is_unloaded_for_another_model_like_any_other`・
`the_embedding_model_is_not_unloaded_under_a_call`・`a_search_is_queued_by_class_with_the_other_models`
(検索の `interactive` は別モデルの batch の待ちより先、同じクラスの先に居た待ちの後ろ)。
`the_embedding_models_size_is_kept_out_of_the_budget` → `the_embedding_models_size_counts_in_the_budget_unless_it_is_on_the_cpu`
(予算に入ると一番古い埋め込みが下ろされる・CPU の行は別のグループで邪魔にならない)。
新: `a_window_for_the_embedding_row_waits_for_room_like_any_model` (使用中のモデルがあれば窓は `204`・返せば窓が出て相手が下ろされる)。
`ai_backends` の `an_embedding_row_is_unloaded_like_any_service_and_shares_its_group`・`config` の `an_embedding_row_of_ours_has_no_key`・
`embedding_server`・`liveness` (`the_embedding_service_is_probed_at_its_status`) の試験。
`setup_files::the_first_table_the_setup_makes_is_one_the_router_takes` は、セットアップが渡す鍵が落ちることを確かめる形に変えた
(セットアップが鍵を渡さなくなるのは E4)。

## 方針とのずれ

1. **行の `api_key` は、自分のアドレスの埋め込みの行でだけ落とす**。方針 §4.7 は「欄は残す (別のノードをゲートウェイ越しに指す行のため)」と
   書くが、ゲートウェイは R7 で無くなり、`embedding_service` は鍵を見ない。ホステッド API の行 (URL が公開アドレス) は鍵を持つ必要があるので残した。
2. `forget_unloaded` は AI サービスの `/api/ai/status` の道だけに効かせた (自前の API の `loaded` は同じ意味と確かめていない)。
3. 管理画面の型 (`ModelSnapshot.resident` が消えた) はこの段では直していない: `arbiter::tests::the_frontend_types_are_generated_from_the_snapshot`
   は **E3c が `arbiter.generated.ts` を作り直すまで落ちる** (期待どおり)。

## 検証

- `cargo test --workspace --locked --no-fail-fast` (1 回の流し + 試験を直した後の 1 回): ai-router 412・ai-router-core 414 通る・llm-wire 102・ai-contract 10・ai-router-client 11 ほか。
  **落ちるのは `arbiter::tests::the_frontend_types_are_generated_from_the_snapshot` の 1 件だけ**で、`ModelSnapshot.resident` が消えて
  `apps/ai-types/src/arbiter.generated.ts` (E3c の持ち分) が古いため。E3c が `AI_ROUTER_WRITE_GENERATED=1` で作り直せば通る。
- `cargo clippy --workspace --locked --all-features --all-targets -- -D warnings`: 警告なし。
- `python3 -I -m unittest discover -s scripts/tests` 23 件 OK・`check-doc-links.py` 0 件の壊れ・`check-code-doc-refs.py` OK。

### 変異試験 (6 件・すべて落ちた。落ちた試験を括弧に。生成物の試験は常に落ちるので省く)

| 変異 | 落ちた試験 |
| --- | --- |
| 規則 3 の例外を埋め込みに戻す (`key.service != "embedding"`) | `the_embedding_models_use_is_queued_by_class_like_any_other` |
| 使用中のモデルを下ろす (`room_for` の使いの検査を外す) | `a_model_in_use_is_not_unloaded`・`the_embedding_model_in_use_is_not_unloaded`・`the_embedding_model_is_not_unloaded_under_a_call`・`a_window_for_the_embedding_row_waits_for_room_like_any_model` ほか 10 件 |
| `forget_unloaded` が読み始めの時刻を見ない | `an_idle_model_its_service_says_is_not_loaded_is_forgotten`・`a_model_used_while_its_status_is_read_is_not_forgotten` |
| `loaded: true` の行も消す | `a_model_its_service_says_is_not_loaded_leaves_the_table` |
| 使用中の行も消す | `an_idle_model_its_service_says_is_not_loaded_is_forgotten`・`a_model_its_service_says_is_not_loaded_leaves_the_table` |
| クラスの順を壊す (`other.seq < request.seq`) | `a_search_is_queued_by_class_with_the_other_models`・`the_embedding_models_use_is_queued_by_class_like_any_other`・`an_interactive_embedding_takes_the_room_before_a_batch_waiter`・`other_models_wait_in_class_order` ほか |

## 見られなかったこと

- 本物の `embedding_service`・`llama-server`・実機での `forget_unloaded` (ai-worker のアイドルの下ろし) の動き。E6。
- 再起動の直後は大きさ不明で、埋め込みも 1 つずつの扱いになる (方針 §4.4・§8 の「見た大きさの永続化は行わない」どおり)。

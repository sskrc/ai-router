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

## レビューでの直し (中 3・低 5 のうち 1・2・4・5・6・7。3 は RAG-System 側・8 は E5)

| # | 直し | 場所 |
| --- | --- | --- |
| 1 | 同じ group の同じサービスの行は同じ `ModelKey`。**同じキーの行は、全部が `loaded:false` のときだけ表から外す** (1 行でも `loaded:true` なら載っている・答えなかった行や `loaded` の無い行があれば消さない)。巡回の中で状態をキーごとに集めてから、まとめて表に伝える | `router/src/vram.rs` (`Said`・`measure`) |
| 2 | **大きな `/v1/embeddings` は、使いを 1 リクエストの間持ち続ける** (バッチごとに取らない)。反復の間に別モデルが下ろして、次のバッチが `model_wait` まで待ち、超えて 503 で全部捨てる道を塞いだ。窓付きの `batch` は窓が持つので変えていない。使いは最初のスロットより前に取る (モデルを待つ間、サーバーの順番を握らない) | `router/src/embeddings.rs` |
| 4 | **ホステッドの判定を URL の名前だけに頼らない**: `AiEndpoint::is_hosted_api()` を足した。埋め込みの行は、URL が公開らしく**かつ鍵がある**ときだけホステッド (ホステッド API は鍵を求め、`embedding_service` は鍵を取らない)。名前を置けない公開風の DNS 名の自前ノードは、鍵が無ければ自前のノードとして `/api/ai/status` で探り、GPU を使う行として表に載る。ほかの系統は今までどおり URL。`row_takes_gpu(row)` を足して `use_endpoint`・`vram`・`embeddings`・`window_api`・`calls` が使う。`unload_service` はホステッドの行に何も送らない (鍵を公開ホストへ出さない) | `core/src/config.rs`・`core/src/gpu_group.rs`・`core/src/embedding_server.rs`・`router/src/{vram,embeddings,window_api,calls}.rs` |
| 5 | 非対応の外部サーバー (素の llama-server・Ollama・TEI) が `/api/ai/status` に 404 を返したとき、死活の理由を「`embedding_service` ではないサーバー (この AI-Router の埋め込みの行は `embedding_service` だけに対応)」にした (英語。画面の理由の文はどこも英語) | `router/src/liveness.rs` |
| 6 | **`arbiter::local_group` は、埋め込みの行以外のループバックの行から選ぶ** (CPU の埋め込みの行は自分だけの group に置く前提なので、先頭に来ても GPU の予算を持っていかない。埋め込みの行しか無ければその group)。GPU の group に CPU の埋め込みの行を置くと `vram_bytes` が来ず group 全体が 1 つずつになるので、**`loaded` で大きさを言わない埋め込みの行が、ほかのサービスと group を分けているときは警告を 1 回ログに出す**。`Settings::validate` の誤りにはしていない: CPU で動かすかどうかは行ではなくサービスの設定 (`AI_EMBEDDING_NATIVE_GPU_LAYERS`) にあり、設定の検査からは分からない | `core/src/arbiter/mod.rs`・`router/src/vram.rs` (`measure` が名前を返し、`run` が 1 回だけ警告する) |
| 7 | **`loaded:true` なのに表に無い行 (再起動の直後・非同期のロード完了) は、使い無しの行として足す** (`GpuGroups::observe_loaded(key, read_at)`)。下ろしている最中の行・読み始めたあとに表から出た行 (その状態は下ろす前のもの) は足さない (`ModelGroup.left` に出た時刻を持つ) | `core/src/arbiter/models.rs`・`router/src/vram.rs` |

試験: `rows_of_one_model_are_forgotten_only_when_all_of_them_say_so` (1)・`a_large_request_keeps_the_model_between_its_batches` (2)・
`an_embedding_row_is_ours_unless_it_has_a_key_at_a_public_name`・`embedding_server` の公開風の名前の行・
`an_embedding_row_at_another_kind_of_server_is_told_so` (4・5)・`the_local_group_is_not_taken_from_an_embedding_row_when_another_service_is_here`・
`an_embedding_row_without_a_size_in_a_shared_group_is_named` (6)・`a_loaded_model_the_table_does_not_know_is_added`・
`a_model_its_service_says_is_loaded_takes_its_room_in_the_table` (7)。

変異 3 件 (すべて落ちた): (1) 1 行が `loaded:true` と言ってもモデルを載っているとしない → `rows_of_one_model_are_forgotten_only_when_all_of_them_say_so`、
(1) 答えなかった行があっても消す → 同じ試験、(2) 使いをバッチごとに手放す → `a_large_request_keeps_the_model_between_its_batches`
。落ちた試験: 1 は `rows_of_one_model_are_forgotten_only_when_all_of_them_say_so` ほか 2 件、2 は `rows_of_one_model_are_forgotten_only_when_all_of_them_say_so` だけ、使いの変異は `a_large_request_keeps_the_model_between_its_batches` だけ。検証: `cargo test --workspace --locked --no-fail-fast` で落ちるのは `arbiter::tests::the_frontend_types_are_generated_from_the_snapshot` の 1 件だけ
(E3c が型を作り直すまで。既知)・ai-router 417・ai-router-core 423 通る・clippy `-D warnings --all-features --all-targets` 警告なし・doc-links 0 件の壊れ・code-doc-refs OK。

### 方針とのずれ (追加)

- 4 の「鍵の有無」は、方針 §4.7 の「`api_key` の欄は残す」と合う: 鍵はホステッド API の行のしるしとして残る。ただし、公開風の名前の自前ノードに管理者が鍵を書くと、ホステッド API として扱われる (書かなければ自前)。この決めは `docs/ai-features.md`・`docs/ai-router.md` の埋め込みの行の説明に E5 が書く。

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

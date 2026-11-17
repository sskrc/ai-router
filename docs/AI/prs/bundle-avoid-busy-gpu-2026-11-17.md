# バンドル・エンドポイント選択で他モデル使用中の GPU グループを避ける (2026-11-17)

## 原因

`Gemma4-E4B` のような複数 GPU をまとめたバンドルへリクエストを送った際、別の GPU（GTX1070 / P40）が空いているにもかかわらず、音楽生成を実行中の `V100` が選ばれて完了待ちが発生していた。

1. `calls.rs`（音楽生成などの非 LLM サービス）や `embeddings.rs` が `RowChoice`（`serving.choice`）に稼働数を計上しておらず、`choose_member` からは `V100` がアイドルに見えていた。
2. `choose_member` が `LlmSlots`（その LLM 行単体のスロット空き）と `RowChoice` しか見ておらず、Arbiter（`GpuGroups`）上で別モデルが GPU グループを占有している状態を確認していなかった（スティッキー選択 `previous` でも同様）。
3. `calls.rs::pick_row` と `embeddings.rs::pick` でも、複数候補がある場合に Arbiter 上で別モデルが使用中の GPU を避けていなかった。

## 変更内容

- `apps/backend-rs/core/src/arbiter/models.rs`: `ModelTable::would_wait` / `GpuGroups::would_wait` を追加。対象グループで別モデルが使用中／アンロード中（`Room::Busy`）、または別モデルの待機リクエストがある場合に `true` を返す（アイドルモデルの追い出しのみで済む `Room::Evict` は `false`）。
- `apps/backend-rs/core/src/llm_bundles.rs`: `choose_member` に `gpu: &GpuGroups` を渡し、`row_ready` で `slots.is_free(row)` に加えて `!takes_gpu(&row.url) || !gpu.would_wait(&llm_key(row))` を判定するように変更。新規リクエスト・スティッキー選択ともに使用中の GPU グループを回避する。
- `apps/backend-rs/router/src/completion.rs`・`apps/backend-rs/router/src/window_api.rs`: `choose_member` に `serving.gpu` を渡すように更新。
- `apps/backend-rs/router/src/calls.rs`: `Engaged` に `RowUse`（`serving.choice.use_row(row)`）を保持させ、`pick_row` の順位付けでも `row_takes_gpu(row) && serving.gpu.would_wait(&endpoint_key(row))` を考慮するように変更。
- `apps/backend-rs/router/src/embeddings.rs`: ローカル GPU を使用する間 `serving.choice.use_row` を保持し、`pick` のモデル名解決でも `gpu.would_wait` を考慮するように変更。

## 検証

- `cargo test --manifest-path apps/backend-rs/Cargo.toml -p ai-router-core llm_bundles::tests` (8 passed, 新規テスト `a_member_whose_gpu_is_busy_with_another_model_is_avoided` 含む)
- `cargo test --manifest-path apps/backend-rs/Cargo.toml -p ai-router-core arbiter::models::tests` (29 passed)
- `cargo test --manifest-path apps/backend-rs/Cargo.toml -p ai-router` (489 passed)

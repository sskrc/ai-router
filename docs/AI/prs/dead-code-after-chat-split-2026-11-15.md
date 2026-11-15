# チャットを分けたあとに呼ぶ所が無くなったコードを消す (2026-11-15)

きっかけ: [docs-cleanup-v2-2026-11-15.md](docs-cleanup-v2-2026-11-15.md) が、AI-Router のコードに「チャットの優先実行」の名残 (`InteractiveLease`・`claim_interactive`・`AI_CHAT_GPU_PRIORITY`・`AI_CHAT_MAX_TURNS*`) を見つけた。チャット ([chat-product-split-a1-2026-11-14.md](chat-product-split-a1-2026-11-14.md)) を ai-chat へ分けたので、呼び手が居ない。`rg` で一巡して、本番のコード・設定の読み手・試験以外の使い手が無いことを確かめて消した。

## 消したもの

- **GPU の「チャットの優先実行」** (`core/src/arbiter/gpu.rs`): `InteractiveLease` (`for_turn`・`for_tool`・`claim`・`wait_for_batches`・Drop)・`claim_interactive`・`end_interactive`・`wait_claims_over`・`set_yielded`・`wait_yielded`・`InteractivePolicy`・`PriorityRun` (`MAX_RUN`・`COOLDOWN`・`CLAIM_TTL`)・`POLICY_ENV_TEST`・`Group` の `interactive` と `claimed`・`Hold` の `yielded`。環境変数 `AI_CHAT_GPU_PRIORITY`・`AI_CHAT_GPU_PRIORITY_LINGER_SECONDS` も消えた (読む所が無くなった)。claim を立てるのは `InteractiveLease` だけで、`yielded` を立てるのは claim のために止まる持ち主だけだったので、claim と一緒に消した。
- **ダッシュボードの欄**: `GpuGroupSnapshot.chat_claimed`・`HolderSnapshot.yielded` (`apps/ai-types/src/arbiter.generated.ts` は `the_frontend_types_are_generated_from_the_snapshot` を `AI_ROUTER_WRITE_GENERATED=1` で作り直した。管理画面はこの 2 欄を読んでいない)。`row_choice::held_groups` は「持ち主が居る」だけを見る。
- **仕組みの口**: `GpuClient` の `set_yielded`・`wait_claims_over`、`arbiter::protocol` の `GPU_YIELDED`・`GPU_CLAIMS`・`GpuYieldRequest`・`GpuClaimsQuery`・`GpuClaims`。
- **設定の欄** (`core/src/settings.rs` の表): `ai_chat_max_turns` (`AI_CHAT_MAX_TURNS`)・`ai_chat_max_turns_per_user` (`AI_CHAT_MAX_TURNS_PER_USER`)。同じくチャットのもので呼ぶ所が無かった `ai_chat_full_access_enabled` (`FS_AI_CHAT_FULL_ACCESS_ENABLED`)・`ai_chat_custom_instructions_enabled` (`FS_AI_CHAT_CUSTOM_INSTRUCTIONS_ENABLED`)・`ai_chat_files_max_bytes_per_user` (`AI_CHAT_FILES_MAX_BYTES_PER_USER`)。
- **行の欄 `confirm_reads`** (チャットの読み取りツールの結果を、利用者がクリックするまで行のモデルに渡さない): `AiEndpoint.confirm_reads`・`LlmModel.confirm_reads`・`RowField::ConfirmReads`・管理画面の行エディタの欄・訳 (ja・en)・試験。読み手が `config.rs` の中だけだった。
- **コメント**: `arbiter/mod.rs`・`arbiter/models.rs`・`row_choice.rs` の「チャットの claim」の言い方。

## 規則に影響しないこと

残したのは、今の `interactive`/`user_job`/`batch` のクラスの順 (`LeaseClass`)・窓の `yield: urgent` (`ModelUse::yield_requested`・`windows`)・モデルの表 (`arbiter::models`) で、どれも claim を通っていなかった。確かめた試験: `windows/tests.rs` と `arbiter/models.rs` の既存の試験 (クラスの順・窓の `yield`) が通る。claim と一緒に消えた 4 つの試験 (claim が止める・連続の休み 3 つ) のかわりに、排他の持ち主の待ち行列がクラスの順だけで決まることを `the_three_classes_are_served_in_order` で足した。

## dev の設定への影響

無い。消した設定は env とデータベースの設定行の名前で、`ai-router-dev.toml`・`ai-router-deploy.toml.example`・`setup/` の設定の表のどれにも無い (`rg` で確認)。`confirm_reads` は行の欄だが、`AiEndpoint` は知らない欄を読み飛ばす (`deny_unknown_fields` ではない) ので、dev のデータベースに残っていても起動は止まらない (次に行を書き直すと消える)。

## 残したもの (消さなかったもの)

- `chat_removed.rs`・`router/src/util.rs` の `WENT_TO_THE_CHAT`・`guards.rs` の番人: 廃止した欄を断る試験と案内で、呼び手の名残ではなく今の振る舞い。
- `AiAssignments` の `chat` の用途・`Purpose::Chat`・`LlmModel.chat_default`: データベースの設定行 `ai_assignments` (`deny_unknown_fields`) に入り、字幕の翻訳の既定の行の元にも使われる。**ただし、下の「見つけたが、この段の外」の通り、`AiAssignments` ごと呼ぶ所が無い**ので、まとめて別の段で決める。
- `GpuGroups` の排他の持ち (`acquire`・`hold`・`renew`・`release`・`share`・`wait_free`・`GpuHold`・`SharedUse`) と `GpuClient` の残り: クラスの順の試験が使っている。本番の呼び手はもう無い (旧 RAG-System の索引ワーカーのための口)。

## 見つけたが、この段の外 (別の段で決める)

- `core/src/settings.rs` の `Settings` の表は、RAG-System の設定 (`FS_*`・`PHOTO_*`・`ai_index_*`・`oidc_*`・`ai_router_url` ほか 40 余り) をまだ持ち、読み手が表の中と試験だけ。`SettingError`・`Invalid`・`SettingValue` だけが外から使われる。
- `config.rs` の `llm_models`・`default_chat_model`・`caption_models`・`find_llm_model`、`ai_backends.rs` の `AiAssignments` と `rows_for`、`core/src/http.rs` の試験の名簿の `src/ai_chat/...`・`src/services/...` (この写しに無いパス) は、呼ぶ所がコードに無い。
- `env.rs` の `env_u64` は、この段で本番の使い手が無くなった (試験だけ)。

## 検証

`cargo test --workspace --locked --no-fail-fast` 全部通る・clippy `-D warnings --all-features --all-targets` 0 件・管理画面 `typecheck`・`lint`・`vitest` (12 ファイル 61 件)・`vite build` 通る・`ai-types` の `typecheck`・`python3 -I -m unittest discover -s scripts/tests`・`check-doc-links.py`・`check-code-doc-refs.py`・`check-settings-example.py` 通る。dev のコンテナでの確認はしていない (写しの中だけの作業)。

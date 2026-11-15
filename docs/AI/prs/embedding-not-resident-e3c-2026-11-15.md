# 埋め込みを常駐から外す E3c (管理画面・型)

方針は [embedding-not-resident-2026-11-15.md](../plan/done/embedding-not-resident-2026-11-15.md) の段 E3c、前の段は
[E3a・E3b](embedding-not-resident-e3ab-2026-11-15.md)。2026-11-15。

## 変えたもの

| 場所 | 変更 |
| --- | --- |
| `apps/ai-types/src/arbiter.generated.ts` | `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-router-core --lib arbiter::tests::the_frontend_types_are_generated_from_the_snapshot` で作り直した。差は `ModelSnapshot.resident` の 1 つだけ |
| `apps/ai-types/src/aiSettings.generated.ts` | `AI_SERVICE_TRAITS` の `embedding` の `can_unload` が `false` → `true` (E3b が `Family::Embedding` を下ろせる行にした分)。この repo には書く試験が無いので、**使い捨ての試験で `all_traits()` を JSON に書き出して表の 16 行と突き合わせ**、差が `embedding.can_unload` の 1 つだけと確かめて 1 行を直した (試験は消した)。型の注釈 (`AiEndpoint.api_key` など) は Rust の注釈が変わっていないので同じ |
| `ArbiterScreen.tsx` | 「常駐」のチップを消した。状態の欄は「譲る依頼中」・「使用中」・「N 使われていない」だけ (埋め込みもほかのモデルと同じ行) |
| `locales/{ja,en}.json` | `admin.arbiter.resident` の訳を消した |
| `ConnectionFields.tsx`・`locales/{ja,en}.json` | 埋め込みの行 (`family === 'embedding'`) の `api_key` の欄に、「自分のアドレスの行では鍵は使われず保存時に捨てられる。要るのは公開 API の行だけ」という説明 (`rowEditor.apiKey.hintEmbedding`) を出す。欄は残した: 公開 API (OpenAI) の行は鍵を持つので、行の URL を見てから決まるサーバー側の判断 (E3b の `normalize_ai_endpoints`) を画面に写さず、説明だけにした |
| `locales/locales.test.ts`・`BackendRowCard.test.tsx` | 新しい訳の鍵の検査・埋め込みの行がその説明を出す試験 |
| `core/src/config.rs` (試験だけ) | `OPENAI_API_KEY` を書く 2 つの試験 (`a_row_sends_its_own_key_…`・`an_anthropic_row_has_its_own_key_and_group`) が並列で競っていた揺れを、試験の中の `Mutex` (`FAMILY_KEY_ENV`、`env.rs` の試験と同じ流儀) で 1 つずつにして直した |

`ModelSnapshot` のほかの欄 (`users`・`size`・`idle_seconds`・`yield_requested`) の意味は変えていない。`loaded: false` の行が表から外れるのは E3a。

## 検証

- admin: `typecheck`・`lint`・`vitest` (12 ファイル 62 件)・`build` (1 回) が通る。`ai-types` の `typecheck` が通る (`locales.test.ts` は vitest の中)。
- `cargo test --workspace --locked --no-fail-fast` を 1 回: 全部通る (ai-router 412・ai-router-core 421・llm-wire 102・ai-contract 10・ai-router-client 11・ai_router_image 7+9)。E3a の記録の「落ちる 1 件」(`the_frontend_types_are_generated_from_the_snapshot`) は通る。`config` の鍵の試験も通った。
- `check-doc-links.py` 0 件の壊れ・`check-code-doc-refs.py` OK。変異試験は行っていない (依頼どおり)。

## 見られなかったこと

- 実画面 (arbiter の画面・行の編集の説明の見た目)。dev の作り直しは E6。
- 揺れの直しは、同じ変数を読む別のモジュールの試験 (`OPENAI_API_KEY` を `openai` の行で読むもの) との競りまでは塞いでいない (`config` の中の 2 つだけ)。

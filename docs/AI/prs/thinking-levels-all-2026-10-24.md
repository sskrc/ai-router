# 思考の深さを、各サービスが受け付けるものすべて送れるようにした (2026-10-24)

方針は [thinking-levels-all-2026-10-24.md](../plan/done/thinking-levels-all-2026-10-24.md) (段 D1〜D5)。

ユーザーの指示 (10-24): 「low と mid と high しかないけど、それ以外のオプションがある場合もあるんじゃないの?」→「ちゃんとすべてのタイプを送れるように修正して」。

## 何を変えたか

| 層 | 変更 | 場所 |
| --- | --- | --- |
| 型 | `ThinkingLevel` を `minimal`・`low`・`medium`・`high`・`xhigh`・`max` の 6 つにした (浅い順、`Ord`)。値は各 API の綴りのまま送る | `core/src/thinking.rs` |
| 系統の表 | `LlmProvider::thinking_levels` (Ollama は low〜high、OpenAI 互換は minimal〜xhigh、Anthropic は low〜max) と `levels_on(wire)` (深さの無い `chat_template_kwargs` では空)。画面には `ServiceTraits.thinking_levels` で渡す | `core/src/llm.rs`・`core/src/ai_backends.rs` |
| 保存 | 行の `thinking_level`・`thinking_levels` から、系統に無い深さを捨てる | `core/src/config.rs` (`normalize_ai_endpoints`) |
| 呼び出し | 送る深さを、送り方が運べるもの・断られていないものに絞る (`choosable_levels` に `sendable` と `refused` を足した)。深さを理由に断られたら、その深さを行ごとに覚え (`ModelCatalog::refused_levels`)、行の既定 → 深さ無し の順に送り直す。深さの無い指定まで断られたら今までどおり指定を外す | `core/src/llm.rs` (`LlmClient::chat`・`thinking`・`after_refused_level`) |
| 状態 | `/ai/status` の選べる深さから断られた深さを外す。`ChatModelRow.thinking_level` は選べる深さに入っているときだけ返す | `src/services/model_answers.rs`・`src/ai_chat/provider.rs` |
| 管理者の画面 | 「既定の深さ」と「利用者が選べる深さ」を系統の表から作る (API の綴りのまま)。送り方が `chat_template_kwargs` の行では出さない。説明の文を直した | `Config/AiBackends/LlmFields.tsx`・`locales` |
| チャット | メニューの表記に 最小・超高・最大 を足し、保存値の検査を 6 つにした | `useChatAgentSettings.ts`・`locales` |

## 決めたこと

- **OpenAI 互換に `max` は入れない。** OpenAI 側で受け付けると確かめられなかった。思考を切るときの `none` は深さではなく、今までどおり OFF で送る。
- **モデルごとの違いは表に書かない。** 行は 1 モデルなので、そのモデルが受け付ける深さは管理者がチェックで選ぶ。間違えても、断られた深さは自動で外れる。
- **断られた深さの記憶はプロセスの間だけ。** 今までの「思考の指定を断られた行」と同じ。モデルを替えた管理者が再起動しなくても、別の行 (id が変わる) なら記憶は効かない。
- 題名づけ・ベンチマークの最小の思考は `low` のまま。3 系統すべてが受け付ける。

## 試験

- `thinking.rs`: 6 つの並べ方、`choosable_levels` (送り方が運べるもの・断られたものを外す)、API の綴りでの直列化。
- `llm.rs`: `every_depth_of_a_family_is_sent_and_no_other` (OpenAI に minimal〜xhigh、Anthropic に low〜max、Ollama に low〜high がそのまま載る。系統に無い深さは行から落ちる)。`a_refused_depth_falls_to_the_rows_own_then_to_none` (xhigh を断られたら medium で送り直し、次からは xhigh を送らない。行の既定まで断られたら深さ無し。思考の指定そのものは残る)。`a_refused_thinking_field_is_dropped_for_the_row` は OFF (`reasoning_effort: none`) が断られる場合に直した。
- `config.rs`: 知らない値・系統に無い値 (`max` の OpenAI 行・`ultra`) を捨てる。
- `model_answers.rs`: 断られた深さを選べる深さから外す。
- フロント: `BackendRowCard` (系統ごとのチェック・`chat_template_kwargs` で無し)、`useChatAgentSettings` (minimal・xhigh・max の保存と復元)。vitest 全件 2068 件・tsc・eslint。
- バックエンド: rag-core 326 件・fs 1488 件、clippy (このファイル群に警告なし)。
- e2e `thinking-depth-is-sent`: 段が「無し・低・中・高・超高・最大」と並び、「最大」を選ぶと要求に `thinking_level: max`。

## 確かめていないこと

- 実物のサーバーでの断りの文言。OpenAI・Anthropic・Ollama の実際の 4xx の本文に think・reasoning・effort が入ることは、公開の資料と報告から見込んだだけ。dev で T5 と一緒に見る。

# 思考の深さを、各サービスが受け付けるものすべて送れるようにする (2026-10-24)

前の段: [chat-thinking-depth-choice-2026-10-24.md](../../prs/chat-thinking-depth-choice-2026-10-24.md) (T6)・[chat-thinking-effort-menu-2026-10-24.md](../../prs/chat-thinking-effort-menu-2026-10-24.md)。方針の元は [chat-features-2026-10-22.md](../done/chat-features-2026-10-22.md) の T。

ユーザーの指示 (10-24): 「ちゃんとすべてのタイプを送れるように修正して」。

## 今の形と、足りないもの

深さの型 `ThinkingLevel` (`core/src/thinking.rs`) は `low`・`medium`・`high` の 3 つしか持たない。管理者の画面のチェックと、チャットのメニューもこの 3 つに縛られている。各サービスが受け付ける深さは、もっと多い。

| 送り先 | 受け付ける深さ (モデルによって一部だけ) | 今送れるもの |
| --- | --- | --- |
| Anthropic `output_config.effort` | `low`・`medium`・`high`・`xhigh`・`max` | low〜high |
| OpenAI 互換 `reasoning_effort` | `minimal`・`low`・`medium`・`high`・`xhigh` (思考を切るときの `none` は今も送っている) | low〜high |
| Ollama `think` | `low`・`medium`・`high` (gpt-oss など) | 全部 |
| llama-server・vLLM `chat_template_kwargs` | 深さは無い (ON/OFF だけ) | 全部 |

もう 1 つの穴: 深さを断られたときの扱い。今は思考の指定が断られると、その行には**プロセスの間ずっと思考の指定を送らない**。深さが増えると「このモデルは xhigh を受け付けない」の類の断りが起きやすくなり、そのたびに思考の指定がまるごと消えてしまう。

## 決めたこと

1. **深さは 6 つ**: `minimal` < `low` < `medium` < `high` < `xhigh` < `max`。名前は各 API の値そのまま (送るときに読み替えない)。
2. **系統ごとに送れる深さを、系統の表に 1 行で書く** (`LlmProvider::thinking_levels`)。Ollama は low〜high、OpenAI 互換は minimal〜xhigh、Anthropic は low〜max。深さの無い送り方 (`chat_template_kwargs`) では空。`max` を受け付けると確かめられた OpenAI のモデルは無いので、OpenAI 互換には入れない。
3. 表は画面にも渡す (`ServiceTraits.thinking_levels`)。管理者の「既定の深さ」と「利用者が選べる深さ」は、その系統の深さだけを出す。保存するときも、系統に無い深さは捨てる (`normalize_ai_endpoints`)。
4. **モデルごとの違いは、行の管理者が選ぶ範囲で決める** (行は 1 モデル)。間違えて選んでも止まらないように、次の 5 にする。
5. **断られた深さは、その行で覚えて使わない。** 深さを付けた呼び出しが思考の指定を理由に 4xx で断られたら、その深さをその行で覚える。送り直しは、行の既定の深さ (断られていなければ) → 深さ無し → 思考の指定無し の順にする。覚えた深さは `/ai/status` の選べる深さからも外す (メニューから消える)。覚えるのはプロセスの間だけで、今の「思考の指定を断られた行」と同じ。
6. 思考を最小にする呼び出し (題名づけ・ベンチマーク) は今どおり `low`。どの系統も受け付ける。

実装の記録: [thinking-levels-all-2026-10-24.md](../../prs/thinking-levels-all-2026-10-24.md)

## 段

| 段 | 内容 | 状態 |
| --- | --- | --- |
| D1 | `ThinkingLevel` を 6 つに。並べ方 (`offered_levels`)、系統の表 (`LlmProvider::thinking_levels`・`ServiceTraits.thinking_levels`)、保存時に系統に無い深さを捨てる。型を書き出し直す || ✅ |
| D2 | 選べる深さと送る深さを、送り方の深さで絞る (`choosable_levels`・`LlmClient::thinking`)。3 系統の本体に 6 つの深さがそのまま載ることの試験 || ✅ |
| D3 | 断られた深さを行ごとに覚え、既定 → 深さ無し → 指定無し の順に送り直す。覚えた深さを `/ai/status` から外す || ✅ |
| D4 | 画面: 管理者の深さの選択を系統の表から作り、深さの無い送り方を選んだ行では出さない。チャットのメニューの表記 (最小・超高・最大)・保存値の検査 || ✅ |
| D5 | e2e・文書 (`ai-features.md`)・prs || ✅ |

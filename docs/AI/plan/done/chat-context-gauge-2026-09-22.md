# チャット送信欄にコンテキスト残量の円グラフを出す (2026-09-22)

調査: `chat-context-window-display-2026-09-22.md` (research/open)

送信欄 (`.chat-composer-bar`) の右側、モデルチップの手前に小さなドーナツ円グラフを置く。
他の AI ツールと同じ「使用量リング + 中身は tooltip」の形。

## 決め

- **数字の意味は「直近ターンの最終ステップの `prompt_tokens`」**。会話履歴は末尾 8 件しか
  渡さないので累積の残量計にはならない (調査参照)。窓を埋めるのは 1 ターン内の tool ループなので、
  ターン中はステップごとに更新し、ターンが終わったら最後の値を出したままにする。
  ステップ間で足さない (前ステップを含む累積値なので二重計上になる)。
- **分母が取れないときはリングを出さない**。Ollama は実際に送った `num_ctx`、
  llama-server は `/props` の `n_ctx` で正確に取れる。ホスト型 API (OpenAI 等) には出所がなく、
  モデル名からの推定は外れると嘘の残量を出すので採らない。
  → ホスト型行を選んでいる間はゲージが出ない。エンドポイント表への列追加は別件。
- **非インタラクティブ**にする。`:hover` を足すと `hoverFeedback.test.ts` の除外リスト更新が要るうえ、
  読むだけの表示にクリック先がない。中身は `title` と `aria-label` で渡す。
- subagent は独立した窓を持つので、イベントは親ループ (`runtime.rs`) からだけ出す。

## 段

| # | 内容 | 状態 |
| --- | --- | --- |
| 1 | `AssistantReply` に `usage` を足し、Ollama の `prompt_eval_count` / `eval_count` を読む | ✅ |
| 2 | OpenAI 互換の `ChatReply.usage` を同じ形に写す | ✅ |
| 3 | 分母を載せる — Ollama は `resolve_num_ctx` の戻り、llama-server は `props_context_length()` (TTL キャッシュ) | ✅ |
| 4 | `runtime.rs` がステップごとに `context` SSE イベントを出し、`metadata` にも最終値を載せる | ✅ |
| 5 | フロント: 型 (`chatTypes.ts`) と受信・状態保持・会話クリアでのリセット | ✅ |
| 6 | フロント: ドーナツ描画コンポーネント + `index.css` のクラス + ja/en 文言 | ✅ |
| 7 | 検証: `cargo test` / `vitest` (theme 一式) / `eslint` / 無認証 dev で実画面 | ✅ |

## 検証で見るもの

- Ollama 行と llama-server 行の両方でリングが動くこと (分母が違う)
- tool を数回回すターンで、ステップごとにリングが伸びること
- ホスト型行に切り替えるとゲージが消えること
- `dimensionScale` / `styleConventions` / `important` / `hoverFeedback` / `tokens` が通ること

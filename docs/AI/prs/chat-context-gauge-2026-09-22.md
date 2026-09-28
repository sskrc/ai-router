# 送信欄にコンテキスト使用量の円グラフを出した (2026-09-22)

方針: `plan/done/chat-context-gauge-2026-09-22.md`
残作業: `research/done/chat-context-window-display-2026-09-22.md` (ホスト型 API の分母)

チャットの送信欄 (`.chat-composer-bar`) の、モデルチップの手前に小さなドーナツを置いた。
中心に穴のあるリングが使用率ぶんだけ埋まり、右に `18%`。マウスを乗せると
「コンテキスト 18% 使用 — 5,980 / 32,768 トークン (直近のターン)」。

## バックエンド

トークン数も窓の幅も、実はサーバーまで届いていて `AssistantReply` に載る前に捨てていた。
その 1 か所を通しただけで両プロバイダとも数字が出る。

- `AssistantReply` に `usage: Option<ContextUsage>` を追加 (`ai_chat/mod.rs`)。
  `ContextUsage` は `prompt_tokens` / `completion_tokens` / `context_length`。
- Ollama: `done` チャンクの `prompt_eval_count` / `eval_count` を `ollama_usage()` で読む。
  分母は `resolve_num_ctx()` が**そのリクエストで実際に送った** `num_ctx` — モデルの上限ではなく、
  実際に効いている窓。
- OpenAI 互換: `ChatReply.usage` を写す。分母は `openai_context_length()` が
  `/props` の `n_ctx` から取る (60 秒 TTL キャッシュ、ビジョン判定と同じ形)。
  ホスト型 API は `/props` を持たないので `None` のまま。
- `runtime.rs` がステップごとに `context` SSE イベントを出し、最終 `metadata` にも
  `context_usage` を載せる。subagent は独立した窓なので親ループからしか出さない。

## フロント

- `contextUsageFromPayload` / `contextUsagePercent` / `contextUsageLevel` (`chatMessages.ts`)。
  パーセントは切り捨て + 0..100 にクランプ。99.9% が「100%」に見えないように。
- `ContextGauge.tsx` — 20x20 の viewBox に `stroke-dasharray` / `stroke-dashoffset` のリング。
  読むだけの表示なので button ではなく `role="img"` + `aria-label`。
- `index.css` に `.chat-context-gauge*`。75% で琥珀 (`--warning`)、90% で赤 (`--danger`)。
  幅 768px 以下では数字を隠してリングだけにする (モデルチップに幅を譲る)。
- ja/en に `chat.context.tooltip`。

## 数字の意味 (ここを間違えると読み違える)

**会話の残量計ではない。** バックエンドは履歴を末尾 8 件しか渡さないので、会話を続けても
プロンプトは増えない。窓を埋めるのは 1 ターン内の tool ループで、毎ステップ
`loop_messages` を丸ごと投げ直す。したがってリングは

- ターン中に伸びる (tool 結果が積まれるため)
- ターンが終わると最後の値で止まる
- ステップ間で足さない — 各ステップの `prompt_tokens` は前ステップを含む累積値

**分母が取れないときは何も描かない。** ホスト型 API を選んでいる間はゲージが消える。
モデル名からの推定は外れたときに嘘の残量を出すので採らなかった。

## 検証

- `cargo test --lib ai_chat` 81 件 (新規 2: Ollama の done チャンク読み / usage の欠損時)
- `pnpm exec vitest run` 562 件 (新規 4)。`breakpoints.test.ts` に一度落ちた —
  `@media (max-width: 767px)` は許されず、幅は 768 / 1024 の 2 つだけ
- `eslint` / `tsc --noEmit` エラー 0
- rag-system-dev の実機で SSE を直接確認:
  - Ollama (gemma4:e4b) → `{"prompt_tokens":5980,"context_length":32768,"step":1}`
  - llama-server (Bonsai2) → `{"prompt_tokens":6932,"context_length":16384,"step":1}`
  - tool を回すターン → step 1/2/3 で 5,991 → 6,647 → 10,531 と伸びる
- CDP で実画面: ダーク / ライト両テーマでリングと 18% を描画、3 段階の色が両テーマで別々に解決
  (ok `rgb(148,163,184)` / warn `rgb(251,191,36)` / danger `rgb(248,113,113)`、ライトは別値)

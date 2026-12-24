# 書いている呼び出しの量を、互換のチャット API で知らせる (2026-12-21)

調査は [tool-draft-events-2026-12-21.md](../../research/done/tool-draft-events-2026-12-21.md) (research)。
RAG-System の側の方針は `chat-tool-drafts-router-2026-12-21.md` (plan)。

## 決めたこと

- 引数の断片は流さない。数だけを、待ちの知らせ (`ai_router_wait`) と同じく独自の名前の出来事 `ai_router_tool_draft` で知らせる
  (理由は調査の「引数の断片をそのまま流さない理由」)。呼び出しは今までどおり段の終わりに丸ごと出す。
- 知らせる道具は、Anthropic の形の要求が `eager_input_streaming: true` を付けたもの。新しい見出しは足さない
  (標準の欄で、呼び手が「書いている間を見たい」と言っている)。
- 数え方は `llm_wire::tool_draft` (`DraftScan`・`DraftThrottle`) をそのまま使う。1 つの呼び出しにつき 1 秒に 4 回まで。
- 綴りと読み方は `ai_router_client::extensions` (`TOOL_DRAFT_EVENT`・`Draft::{data, of}`)。
- OpenAI の形には付ける標準の欄が無いので、出さない。

## 進み

| 段 | 中身 | 状態 |
| --- | --- | --- |
| 1 | `extensions::Draft`・`ChatRequest::drafted`・`anthropic_wire` の読み取りと出来事・`completion` の `Forward::tool_draft` と `with_drafted`。試験 | ✅ (2026-12-21) |
| 2 | Release `v0.16.0` を切る | ✅ (2026-12-21、記録 [release-v0-16-0-2026-12-21.md](../../prs/release-v0-16-0-2026-12-21.md)) |
| 3 | dev の AI-Router に入れる (RAG-System の側は v0.16.0 を取り込み済み、実画面の確かめは向こうの user-actions の U88) | ✅ (2026-12-24、記録 [release-v0-16-0-2026-12-21.md](../../prs/release-v0-16-0-2026-12-21.md) の「dev に入れたこと」) |

# turns-frozen

A frozen copy of the chat's harness (`ai-harness`) and host contract
(`ai-host-contract`), taken from `chat/apps/backend-rs` at `a14c801`
(`harness/`, `host-contract/`). It is here for one reason: the turn API
(`router/src/turns`), which RAG-System uses until its step S4, builds on the loop.

## Why

C2 of chat-product-split-2026-11-07.md rebuilds the live harness in `chat/` into
the chat server's: it takes away the loop's ports for the queue
(`ChatContext.llm_slots`, `row_choice`, `TurnSettings.ai_endpoints`, ...). The
router would stop building if it read the live one. So the router reads this copy,
and `chat/` changes freely.

## What it is

- The packages keep their names (`ai-harness`, `ai-host-contract`), so `router`'s
  code and `Cargo.lock` do not change. The copy is a member of AI-Router's
  workspace (a path dependency inside the workspace directory is a member), so
  `cargo test --workspace` and clippy run it.
- Their `path` dependencies point into this tree (`ai-router-core`, `llm-wire`,
  `ai-contract`), which is where the live crates read them from too.
- Tests that cannot hold here were taken out: the one of the harness's `guards.rs`
  that reads `chat/`'s tree (`the_chat_reads_only_the_crates_it_is_allowed_of_ai_router`)
  and the ones that write `chat/apps/chat-types` (`host-contract`'s `ts_tests` and
  `the_frontend_types_are_generated_from_the_card`, and `testing.rs`). The live
  crates in `chat/` have them. The other guards of `harness/src/guards.rs` are
  kept as they were.
- `router/src/guards.rs` leaves this directory out of its word scan (`LEFT_OUT`).

## What not to do

- Do not fix or extend it. A change belongs in `chat/apps/backend-rs/harness` and
  `host-contract` (the live ones), and the turn API of the router is not to grow.
  If the router needs something of the loop that this copy lacks, that is a
  reason to bring A1 forward, not to edit the copy.
- Do not pack it. AI-Router's Release carries no host contract from v0.3.0 on
  (`scripts/pack-crates.sh`); the chat's repository releases the live one.

## When it goes

A1 of chat-product-split-2026-11-07.md takes `router/src/turns` out of the
router, and this directory with it (and the `ai-harness` lines of
`router/Cargo.toml`). Nothing else reads it. The freezing of `chat/` itself (after
D1) is another matter: see section 6 of that plan.

The live side: `chat/apps/backend-rs/harness`, `chat/apps/backend-rs/host-contract`.

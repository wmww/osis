# Handoff
> Summary: For the next coordinator: the state of the current pieces, what to start next, what is open. The route is notes/priorities.md (First); standing rules are notes/agents/coordinator.md and notes/principles.md. Written by Tern.

## State
Nothing in flight; every session landed and was reviewed and gated.
- **Keys through holding**: built (notes/key-holding.md); only holders write to a thing, and a removal reaches writers as the holder's new keyset. Open: issues/left-out-holder-waits-for-a-writer.md, issues/inbox-names.md, issues/second-grantee-loses-keys.md, issues/told-sync-grantee-never-reaches.md, issues/told-grantee-storage.md.
- **Sync ID = tid**: built. Stores judge steps from the role entries they hold (charged to their bringer when they give nothing); sync holders open only the thing's roster, admin history, creation record and the evidence and key records behind them (copies keyed by cut); the deposit key comes from the sync secret; nothing is answered to a bare tid (HeadMoved tells waiting holders). The sync-only cut stays: it is the stub of a thing a unit only syncs. Left: the rename of "sync ID" to tid, and the store-judging tests listed in issues/sync-id-is-tid.md.
- **Readers keep only what is valid on their side**: built. Open: issues/in-question-role-commit-lost.md, issues/dispute-writes-kept-uncharged.md, issues/order-plain-seed-10-slow.md.
- **Cleanup**: notes, issues and terms are current; agent prompts live in notes/agents/. Next: spec slimming.

## Next
1. The rename of "sync ID" to tid: mechanical, every crate; run it while little else is in flight.
2. The open issues above, by priority.
3. Forks (issues/forks.md, a proposal with questions for Tess): not before Tess takes it up.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact.
- Outsiders verifying a thing's keys or steps without reading it (trust-first-seen lets a stolen admin node capture them; per-admin step credentials are a second fork rule).
- A list on a holder of what it holds roles on: grants belong to things. No taken or accepted grant, no fire kept as proof, no reachability tied to admin structure, no "person" concept: accounts are not people.

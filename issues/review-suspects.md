# Seen once or suspected, none confirmed
> Summary: Failures seen once and never traced, and doubts from reading engine and sync code. Each is to be confirmed and given an issue, or dropped.
> Priority: low
> Tags: engine, sync, security, tests, cli

## Seen once
- **Corrupt**: "a verified delta failed to decode again", decoding a stored streamed delta (`apply::atomic::stream_stored`), with store faults on all three nodes. Not since 78d1462a33.
- **A unit's statement left behind** ("hold different shared sets on their connection", sync harness): a node keeping a thing in a blind store comes to read it through a grant, just after meeting a rotation. Guess: the statement made within another thing's open is never taken back.
- **A pair join through the daemon got no answer**: cli `commands_run_through_the_daemon_plan_cli` at load 36, `Network("link: no node answered")`, not in 12 runs after. If it comes back: `OSIS_NODE_TRACE=all` on the joiner says whether the dial or the link's answer is late.
- **A dial storm** in the sync harness, by a dial hint to a peer that never answers.

## Suspected, by reading
- **A bad part outside the closure**: `apply::examine` judges a part bad on arrival, but not while it waits for its thing (`Reason::Outside`). So such a commit applies its header or waits, where a node holding the thing refuses it.
- **A dropped signal that should wait** (no history kept, and its author's grant gone or undecided) stays dropped or is held waiting by arrival order. Reads are alike, what is pending is not. Found while a part could wait for its key, which none does now: check first whether a wait that is left shows it. Direction: a waiting fire that is out of history goes, and its commit with it if nothing else is in it.
- **`Ground::may_log` returns early** (sync `read/live.rs`) when the engine says no over every stored blob. Right only if more blobs never turn a yes into a no, and a blob that loses to another is skipped, so one may.
- **Trying a wrong secret on a section** costs a pass over the whole section, for every key held. The blob's own key first would make copies cost one.
- **`records_moved`** puts off logging a new reader's record blob to the next pass each time records move: moving often, it never goes.

Not checked since 92a85a5b16, but the first two suspected.

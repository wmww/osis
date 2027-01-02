# Arbitrary values
> Summary: When a picked number (threshold, cap, timeout, grace period) is acceptable, how it is recorded, the caps that must not come back, and the numbers with a consequence someone can notice.

The rule and its razor (what happens at 0 and at infinity?) are in vision/arbitrary-values.md. They apply to every picked number in code or spec. A number may stand only as one of these:
- **A switch between correct strategies** (P): either would be correct at every size, and the number only changes speed. First ask whether dropping one strategy is simpler.
- **A bound on hostile or runaway input** (R): memory, work, message size. Past it there is a defined, safe, tested outcome: refuse, evict, close.
- **A minor consequence** (M): past the value something small happens (a little extra work, a late erase), stated beside it.
- **An agreed trade-off** (O): a protocol constant where no value is free of cost, stated in the spec and reviewed by Tess (issues/magic-number-review.md).

Never acceptable: a value that turns likely incorrectness into unlikely incorrectness, such as a race window, a retry count that usually suffices or a timeout that usually covers the slow path. Then the code is wrong, not the number. A cap a hostile party can push an honest user toward is a bug even in class R (`MAX_LIST_BYTES`).

**Recording one**: a named constant, with a comment giving its class and what 0 and infinity would do. The comment is the record: there is no table. Spec constants: spec/wire.md §2.

## Caps that must not come back
Each only made a bug unlikely. What holds in its place needs no number.
- **Sweeps and steps when opening seals**: opening runs to a fixpoint. It ends because each is opened once.
- **A depth limit on rotation**: any depth rotates, each thing for a cause of its own.
- **Queue caps and request timeouts as flow control**: the request window bounds what is in flight (spec/sync-streams.md §1), and the stall clock runs from the last progress of the oldest answer owed.
- **A handshake timeout** (`HANDSHAKE_TIMEOUT`): the idle timeout ends a silent one, and a listener drops its oldest past `MAX_INCOMING`.
- **A wait at close** (`CLOSE_WAIT`): `close` ends the node whoever else has a handle.

## Values with a consequence someone can notice
- `MAX_DRIFT` 1 h: how far ahead a commit's time may lie. `ROLE_KEEP` 90 days bounds nothing that anybody can notice: it keeps role parts from being dropped as covered, and nothing covers one, as no role aspect is snapshotted. `TOMBSTONE_LIFETIME` 30 days: a node away longer logs a deleted entry again.
- `PASS_WAIT_MS` 1 h: a complete pass goes on without a peer away longer, at the cost of an extra seal or a concurrent key later.
- `MAX_LIST_BYTES` 64 MiB, about 1.9 million commits: past it a lowering's writer leaves content and then purge requests to its own vouches. Only one that would list more role commits than that cannot be written (issues/revoke-list-cost.md).
- `FOLLOW_LINK_MS` 1 h: a redeem whose sharer has not answered by then fails, and the user tries again.

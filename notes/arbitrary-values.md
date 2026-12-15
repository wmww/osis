# Arbitrary values
> Summary: When a picked number (threshold, cap, timeout, grace period) is acceptable, how it is recorded, the caps that must not come back, and the numbers with a consequence someone can notice.

The rule and its razor (what happens at 0 and at infinity?) are in vision/implementation.md, Arbitrary values. They apply to every picked number in code or spec. A number may stand only as one of these:
- **A switch between correct strategies** (P): either would be correct at every size, and the number only changes speed. First ask whether dropping one strategy is simpler.
- **A bound on hostile or runaway input** (R): memory, work, message size. Past it there is a defined, safe, tested outcome: refuse, evict, close.
- **A minor consequence** (M): past the value something small happens (a little extra work, a late erase), stated beside it.
- **An agreed trade-off** (O): a protocol constant where no value is free of cost, stated in the spec and reviewed by Tess (issues/magic-number-review.md).

Never acceptable: a value that turns likely incorrectness into unlikely incorrectness, such as a race window, a retry count that usually suffices or a timeout that usually covers the slow path. Then the code is wrong, not the number. A cap a hostile party can push an honest user toward is a bug even in class R (`SIDES_MAX`, `MAX_LIST_BYTES`).

**Recording one**: a named constant, with a comment giving its class and what 0 and infinity would do. The comment is the record: there is no table. Spec constants: spec/wire.md §2.

## Caps that must not come back
Each only made a bug unlikely. What holds in its place needs no number.
- **Sweeps and steps when opening secrets** (`reopen_all`, `reopen_from`): a take-up runs to a fixpoint. It ends because a thing is looked at again only when its held epochs grew.
- **A depth limit on rotation** (`MAX_DEPTH`): the cascade is iterative and visits each thing once, so any depth rotates.
- **A count of tries for a refused deposit** (`MAX_INBOX_TRIES`): it backs off and tries again until it is taken or no longer needed.
- **Queue caps and request timeouts as flow control**: the request window bounds what is in flight (spec/sync-streams.md §1), and the stall clock runs from the last progress of the oldest answer owed.
- **A handshake timeout** (`HANDSHAKE_TIMEOUT`): the idle timeout ends a silent one, and a listener drops its oldest past `MAX_INCOMING`.
- **A wait at close** (`CLOSE_WAIT`): `close` counts the user's handles and fails with `StillOpen` while others exist.

## Values with a consequence someone can notice
- `MAX_DRIFT` 1 h: how far ahead a commit's time may lie. `ROLE_KEEP` 90 days: how long an offline node can be away and still sync cleanly. `TOMBSTONE_LIFETIME` 30 days: a holder away longer logs a deleted entry again.
- `LOST_HEARD_WAIT_MS` is `ROLE_KEEP`: a thing lost because an `until` passed waits this long to be heard out before it is erased.
- `PASS_WAIT_MS` 1 h: a complete pass goes on without a peer away longer, at the cost of an extra box or a concurrent epoch later.
- `MAX_LIST_BYTES` 64 MiB: a removal whose list passes about 1.9 million commits cannot be written (issues/removal-list-cost.md).
- `MAX_READ` 1 GiB: a larger value can only be streamed.
- `FOLLOW_LINK_MS` 1 h: a redeem whose sharer has not answered by then fails, and the user tries again.
- `SIDES_MAX` 64: past six forks on one thing a blind store does not serve every side (issues/store-sides-found.md).
- `DEFAULT_IDLE_COMMIT` 2 s: the most typing a crash loses.

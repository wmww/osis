# A snapshot keeps a revoked writer's late write
> Summary: What a revoked writer sends to a writer who has not heard of the revoke counts everywhere for good once that one's node writes a snapshot, though no vouch would keep it. The revoked writer can make it write one.
> Priority: normal
> Tags: security, spec, engine, tess-call

The rule (Tess): a revoked writer's earlier write counts only if a party still holding the role received it before the revoke's claimed time. Vouches keep it (spec/validity.md §1.8). A valid snapshot vouches for every write it carries, whenever received (§2.4).

Smallest cases, both run (engine histories; the read is "late", and "old" without the snapshot):
- `A.sets("old"), apart(A), A.revokes(B), B.sets("late"), C.snapshots(), meet()`
- Forced, no snapshot asked for: B writes `B.sets("m").purged_on_replace(), B.sets("late")` instead, and C's node owes a cover at once (spec/history.md §4).

Direction: a snapshot states when its writer received each write it carries, and a revoke takes those received too late: notes/studies/snapshots.md, Design 2, with its cost, what failed instead, and the question for Tess whether such a write may count. It waits for the vouch design, as carried writes must then say which key signed them.

What a user should see, and what stays lost: issues/content-rules.md, A cancelled write and what it replaced.

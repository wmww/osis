# A false fact in a snapshot makes every writer write covers without end
> Summary: A writer's snapshot that misstates another's write and carries a marked one is covered by no honest snapshot, so each other writer holding it loops inside one transaction (debug builds panic).
> Priority: normal
> Tags: security, engine, retention, spec, purge

Reproduced (engine, debug build: the loop guard of `settle_none` panics; by reading, a release build has no guard and loops on).

Two other-author writes on one map: writer W's entry `d`, plain, and hostile writer H's entry `k`, marked purge on replace. H writes a snapshot of both whose `Facts` state `d` falsely (`Faults::lie_facts`). W holds it and sets `k`. Then:
- H's snapshot holds a dead marked write, so it is under purge on replace and W owes a cover (spec/history.md §4).
- W states `d` as its header does. A snapshot that states a carried write otherwise than the body does covers nothing (§5), so H's snapshot stays uncovered and the cover is owed again.
- Each new cover drops the one before, so the verdict (`retention::replace`, `owed`) alternates and the check for an unchanged verdict never stops it.

The rule was open to this before for a false purge-by, but only where an admin had set purge on replace. The mark is each writer's own, so now any writer can do it on any aspect.

**Direction**
- Stopping after one cover per transaction is not enough: each later transaction, and each other writer's cover arriving, owes one again.
- Skipping a body that some held snapshot contradicts is wrong too: a false snapshot would then keep an honest one from being covered.
- Judging by the header where it is held leaves two snapshots that disagree on a forgotten commit.
- With the purge design (issues/purge-history-expiry.md) `Facts` shrink to the mark alone. Then a snapshot can state a write marked where any held statement says so, and cover a body whose marks it includes. Every cover then covers, and a false mark costs only copies in snapshots. If that design waits, this needs its own fix first.

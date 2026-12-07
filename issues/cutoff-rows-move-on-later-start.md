# Cutoff rows refreshed to the same value move their readers
> Summary: a cutoff row whose derivation reads the time from now on (`Clock::until` of `None` or of a time passed, `at`, `bound`) holds from its refresh time, so each refresh to an equal value narrows its interval's start, writes the row (`spans_moved`) and moves every reader: early cutoff is lost for those rows. Measured: 37% of equal-value refreshes.
> Priority: normal
> Tags: memo, performance, engine, sync

**Measured** (engine, sync and osis default tests, a probe counting `Cutoff::refresh_in` outcomes): of 134,493 refreshes to an equal value, 49,615 wrote the row for its interval alone. Worst: `sync: bodies` 20,112 of 34,513, `sync: read facts` 7,041 of 12,522, `sync: body` 7,722 of 15,296. Most read the time with no end ahead (`until(None)`, e.g. `retention::kept_purged` for a commit with no `expires`): their interval is [refresh time, ∞), so the end never moves, only the start.

**Why the start counts today.** A reader holds over the row's interval at its read. A later start matters only to a reader judging before it: after the writer's clock is set back, or a read judging before the writer's time. Both are rare, yet the row moves at every refresh.

**A direction.** Write the row only when its new interval ends earlier (or reads a clock the old did not, bounded): a follower pulled through `get_in` needs that move to wake at the new end. Cover a judging time before the row's start some other way: the cutoff's link (`Lazy::stale`, `stale_keys`) also counting a row whose interval leaves out this thread's judging time, and a clock set back making every `Effects` key timed on that clock due (a generation per clock, so O(those keys) once per set back). Tests: a refresh to an equal value with a later start keeps its readers; a memo reader at a time before the row's start misses; a set back makes a follower whose start is before it but whose row's is after it due. notes/snapshot-reads-design.md, Risks.

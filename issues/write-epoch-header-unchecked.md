# A write's epoch header is the writer's claim
> Summary: Nothing checks a content commit's write epoch (spec/wire.md §4 field 7) against the epochs its sections open under, and a part naming an epoch unknown here applies at once and is not judged again when that epoch later arrives waiting, so two readers holding the same commits differ by arrival order while it waits.
> Priority: low
> Tags: engine, keys, security

Honest writers name the epoch they would seal under at the write (spec/keys.md §11 Writing; where that differs from the one they seal under, issues/write-epoch-names-another-epoch.md). A hostile writer may name any epoch:
- A false name (an unknown epoch, or one established at the reader) lets its part apply while the epoch its sections are under waits: no worse than before the header existed.
- A part whose named epoch is unknown applies; when that epoch later arrives and waits, the part is not judged again (`apply::epoch_waits` is read only at the part's apply). A reader that took the epoch first keeps the part waiting. Cause guessed from the code, not reproduced.

Ways to weigh: a part naming an unknown epoch waits like one naming a waiting epoch, bounded as waiting parts are; or a reader gates on the epochs its sections opened under, the header only where none did (copies). Forks piece 4 (exclusion reads the header) should settle which.

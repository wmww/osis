# The may-write table judges a narrower rule than the one that makes a thing wait
> Summary: A thing enters `Indexes::cover_waiting` when `snapshot::may_snapshot` says `Later`, which includes `carried_passes_on` (a content write read under an epoch not established here), but the may-write table's verdict is `write::may_write_held`, which ignores it: such a waiter is let go at the next transaction end and re-awaited, every transaction, while its epoch wait lasts.
> Priority: normal
> Tags: engine

Found by reading (verdicts-3 review), not by a test.

Paths: `replace::settle_none`, `compact::owe_unwritable` and `compact::owed_resnapshot` call `await_cover` on `may_snapshot(..) == Later`. `may_snapshot` is `Later` either from `may_write_held` (minting, setting) or from `carried_passes_on` false. The table (`replace::wake_covers`) judges only `may_write_held`, so a waiter held back by the epoch alone is judged `Yes` as it enters: it leaves the waits, its purge-on-replace aspects go to `none_due`, the trigger is woken, and `settle_none` or the trigger puts it back. Each transaction end repeats that for every such waiter: work per transaction grows with the waiters (notes/principles.md, fast by construction), and two copies of "may this node write a snapshot" exist.

Direction: one verdict, the one the waiter entered by. `carried_passes_on` reads the state (`per_unit::opened::passes_on`, `bounds::live`), so it can only be read by a verdict once the state reads through `Reads` (notes/verdicts-design.md, Build order 3, the none table's prerequisite). Until then, either key the wait by its reason (a waiter for its epoch woken by `keys.0` arrivals on its chain, as before 835e24c843) or judge `may_snapshot` per waiting aspect in the act. Test: a writer granted later holding a live write under an epoch it reads but never establishes (spec/keys.md §17 Granted without history): count `may write: judged` over transactions that touch nothing of the thing (flat, zero).

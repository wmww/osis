# Engine: validity
> Summary: How the engine keeps every delta's validity a function of the held commits: judging again, one rebuild path, what snapshots vouch for, bodies whose cover fell, and the reads that can still differ when data was dropped.

**Principle** (spec/validity.md §1): validity is a function of the held set. An invalid delta changes no value, and a node that held one reads as one that never did. Why revoke works as it does: notes/revoking.md.

- **Hidden** is a third verdict of a part, beside valid and invalid (spec/actors.md §4.3): in no state and no cover, but never dropped for it, as a word may still come. So what a node had stays, whatever becomes of its author's keys.
- **Re-judging**: a verdict table keyed by held commit (`apply::validity::Table`). The role walk reports the commits whose verdict moved, so a lowering costs nothing per delta it does not reach. Validity never depends on a thing's history setting.
- **One rebuild**: every flip of validity, drop other than as covered, strip and re-arrival rebuilds the aspect from its held valid bodies (`apply::rebuild`). Nothing is un-merged in place: a register's earlier value comes back only from a body. It reads newest first and stops at the write everything older loses to. Cost: the aspect's history, per flip (issues/work-grows-past-change.md).
- **Snapshots** are judged like any delta. One is signed with a write key, with an admin key only where it covers what an admin alone may drop, and drops no more than its key's level allows (`retention::purge::grade`). An invalid one gives, dates and covers nothing.
- **Carried writes**: a valid snapshot vouches for every write it carries, whatever author a copy claims, so a revoked writer's late write, compacted by an honest writer before it heard, stays until an admin resets it (issues/snapshot-keeps-late-revoked-write.md). Differing copies of one write settle by a fixed order.
- **Uncovering**: a body dropped as covered stays dropped while a held valid cover carries it. When a cover turns invalid, goes, or loses copies to a strip, what it alone carried is missing again and fetched. A forgotten cover's own covers are kept while a held part names it (`cv/` rows), since with the body gone nothing else tells which snapshot carried it.

## Flips against dropped data
The one way honest nodes can read differently: a lowering arriving late turns applied writes invalid, and one node dropped a body it would now need.
- **The rule** (spec/history.md §10): a body dropped other than as covered counts as never received. So nodes holding the same bodies read alike, and one lacking a body gets it from any node holding it. Each new way of dropping reopens this class: fix it by this rule, not case by case.
- **Rejected ways out**: a revoke that does not act backwards (by arrival it is not deterministic, by a chosen peer it needs a coordinator, by claimed time it still acts backwards); tying writes to keys (a key proves only the earliest time of a write); a time window on how far back a revoke reaches (backdating is what revoke must prevent).

**Holes left**
- A hostile writer signing two commits with one counter voids both, where both are known. A node that forgot the first counts the second.
- Two clocks on either side of a keep bound or an expiry differ for seconds.
- **Session-sources double revoke**: a write a revoker left out because a snapshot covered it is lost everywhere if that snapshot's author is then revoked without listing it, and no writer still in had the snapshot in time to vouch for it.
- Writes a revoker had not received are lost unless a witness lists them.

# Engine: validity
> Summary: How the engine keeps every delta's validity a function of the held commits: judging again, one rebuild path, what snapshots vouch for, bodies whose cover fell, and the reads that can still differ when data was dropped.

**Principle** (spec/validity.md §1): validity is a function of the held set. An invalid delta changes no value, and a node that held one reads as one that never did. Why removal works as it does: notes/removal.md.

## Re-judging
- Validity is a verdict table (`apply::validity::Table`) keyed by held commit. The role walk reports the commits whose verdict moved, so a lowering costs nothing per delta it does not reach.
- A grant judges no content commit again. Validity never depends on a thing's history setting.
- **An addendum's validity reads its header, never its body**, so it reads alike once the body is dropped.
- **Who could ever have held a role** (`Held::ever_admins`, `ever_writers`) is for answers that must not depend on arrival. It only grows.

## One rebuild
Every flip of validity, drop other than as covered, strip and re-arrival rebuilds the aspect from its held valid bodies (`apply::rebuild`). Nothing is un-merged in place: a register's earlier value comes back only from a body. It reads newest first and stops at the write everything older loses to. Cost: the aspect's history, per flip (issues/long-aspect-cost.md).

## Snapshots
### Authority
A snapshot is judged along its stated path like any delta. An invalid one gives nothing, dates nothing and covers nothing.

### Carried writes
A valid snapshot vouches for every write it carries; nothing is judged by the author a copy claims. So a removed writer's late write, compacted by an honest writer before it heard of the removal, stays until an admin resets it (issues/snapshot-keeps-late-removed-write.md). Differing copies of one write settle by a fixed order. Rejected: dropping a write because some snapshot's copy differs, which acts on a writer's word about others.

## Uncovering
A body dropped as covered stays dropped while a held valid cover carries it. When a cover turns invalid, goes, or loses copies to a strip, what it alone carried is missing again and fetched. With no copy anywhere the write is gone at every node alike.
- **The chain of covers**: a forgotten cover's own covers are kept while a held part names it (`cv/` rows), since with the body gone nothing else tells which snapshot carried it.

## Flips against dropped data
The one way honest nodes can read differently: a lowering arriving late turns applied writes invalid, and one node dropped a body it would now need.
- **The rule** (spec/history.md §10): a body dropped other than as covered counts as never received. So nodes holding the same bodies read alike, and one lacking a body gets it from any holder. Each new way of dropping reopens this class: fix it by this rule, not case by case.
- **Rejected ways out**: making removal not act backwards (by arrival it is not deterministic, by a chosen peer it needs a coordinator, and by claimed time it still acts backwards); tying writes to key epochs (an epoch proves only the earliest time of a write); a time window on how far back a removal reaches (backdating is what removal must prevent).

**Holes left**
- A hostile writer signing two commits with one counter voids both, where both are known. A node that forgot the first counts the second.
- Two clocks on either side of a keep bound or an `until` differ for seconds.
- **Session-sources double removal**: a write a remover left out because a snapshot covered it is lost everywhere if that snapshot's author is then removed without listing it.
- Writes a remover had not received are lost unless a witness lists them.

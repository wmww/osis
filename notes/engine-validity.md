# Engine: validity
> Summary: How the engine keeps every delta's validity a function of the held set (spec/validity.md §1): re-judging and its cost, un-merge by one rebuild, snapshot authority and carried writes, uncovering and the chain of covers, flips against dropped data.

Elsewhere: why removal works as it does (notes/removal.md), invalid bodies dropping (notes/engine-retention.md Invalid bodies).

## Principle
Validity is a function of the held set, never of arrival order: an invalid delta changes no value, and a node that held it reads as one that never did. So every judgement input is held or persisted with its commit, re-judging follows what changed, and every change of what counts goes through one rebuild from the held valid bodies.

## Re-judging
- `Core::timelines_changed` turns the walk's change report into what to judge again: the held deltas it reaches (the walk reports only what moved, so a lowering costs nothing per delta it does not reach: notes/perm-paths.md), every commit with a grant write new or moved, every delta below a new record, commits whose void, required-role or overreach inputs changed, everything after a rebuild at open. The same report feeds purge rights, compaction wakes and covers owed.
- No delta's validity depends on its thing's `retention^.0` setting. A rollback restores flags with the commits index.
- Rejected: re-judging every held delta per role commit, or every commit on a changed grant (a long role history re-judged all its holder's writes per arrival). A grant re-judges no content commit.
- **Addenda by header**: an addendum's validity reads its header and the timeline, never its body, so the persisted row equals what a rebuild reads with the body dropped. Likewise inputs from a body (rotation role, overreach) persist in the commit's `node/metas` row.
- **Possible holders** (`Held::ever_admins`, `ever_writers`): the one helper for "could this author ever have held the role" where the answer must not depend on arrival (purge rights). A set grown from the thing through mint admins and grants of any validity, so it only grows; one set over the thing and its members (per-member sets took 20 s per call on a chain of 1000 nested holders).
- Checks: debug builds assert nothing stale is left at each transaction's end and that no flag moved outside the re-judged set; `Engine::misjudged` checks each flag against a fresh judgement (notes/test-harnesses.md, Debug checks).

## Un-merge and the one rebuild path
- Un-merge is by invalid delta, not by author (spec/crdt.md §4.6): invalid bodies never travel, so a rule taking more than the delta's own writes would make reads depend on whom a node met first. A non-snapshot delta carries no foreign stamps, so `rebuilt` joins every held valid body whole, leftovers included, and nothing of an invalid part.
- Every validity flip, valid body drop other than as covered, strip and re-arrival rebuilds the aspect (`apply::rebuild`). A drop as covered leaves the value as it is (notes/engine-retention-dating.md Invariant) and only rewrites the rows holding the body. No in-place un-merge: re-merging needs the bodies (a register's earlier value comes back only from them), and one path keeps every case alike. An invalid part changes no state, so its arrival and drop rebuild nothing.
- **Where a rebuild stops**: newest body first, once the state's root reset or register write is past the next body's `ts` (spec/crdt.md §4.2 prunes older writes); debug builds read the rest and compare. So a chat kick reads down to the winner only.
- Checks: after every transaction the state equals a rebuild (`apply::check_rebuilt`); osis-crdt checks un-merge against the model on random histories.
- Cost: O(aspect history) per flip, rare by design (issues/long-aspect-cost.md); an invalid arrival reads no other body.

## Snapshot authority and carried writes
### Authority
- A snapshot's part is judged along its stated path like any delta, by the role its aspect needs. An invalid snapshot gives nothing: its copies never join, it dates nothing, it covers nothing, so a lowerer lists the commits it would have covered.
- Frontiers and `Absorbed` are no receipts, so a lowering frontier does not depend on a snapshot's validity. A commit whose part is away applies without it whatever snapshots are held.
- A snapshot dropped other than as covered carries nothing: what it alone covered goes missing (Uncovering).

### Carried writes
A write's own delta is the one carrying its dot. A valid snapshot vouches for every write it carries; nothing is judged per claimed author.
- **Copies join like any write** (spec/validity.md §2.6 Copies): never compared with a held delta's, never stripped. Differing copies settle by the copy order. Rejected: stripping a delta's writes where a valid snapshot's copy differs (acting on a writer's claim about others' history, at a whole-state read per join).
- Own delta invalid: its body gives nothing; a held valid snapshot's copies stay, and a cover must carry them too.
- Own delta never received: the write is in the state only through valid snapshots; when they fall the rebuild keeps it only where another held valid body carries it, alike with a node that got the lowering first.
- So a removed holder's unseen write compacted by an honest writer before it learned of the removal stays wherever that snapshot is held (spec/validity.md §2.6 Copies) until an admin's reset or revert.

## Uncovering
- A body dropped as covered stays dropped while the test that dropped it (`snapshot::covered`) passes on what is held now; one dropped by expiry or purge stays dropped. It passes with a carrying snapshot (held and valid, or itself dropped as covered under covers that carry it), or any two valid held own replaces later than the body, recorded as its covers or not, so the test is a function of what is held.
- It runs whenever a cover may stop carrying: it turns invalid, arrives again invalid, drops or goes missing other than as covered, or loses copies to a strip (`retention::covers_stripped`: the strip may have taken what covered the body, a purged replacer, and only the body can tell, so the stripped cover leaves `covered_by` and the body is asked for and judged again on arrival). For the same reason a snapshot held as its leftover covers no never-received part by its tables (`snapshot::covered_join`). A failing part is set missing and the aspect rebuilt; sync fetches it from any holder. A missing snapshot covers nothing until it arrives (else an older valid snapshot would "cover" it and the compactor drop it for good). Chains un-drop whole.
- **The chain of covers**: with the body gone nothing else tells a snapshot carrying it from one that does not (tables reach no expiring delta and no write that died unseen), so a forgotten coverer keeps its covers while a held part names it (`retention::handed`, rows `cv/`); one no held part names is spliced out, so rows are bounded by the held parts dropped as covered. Rejected: rewriting each part naming a forgotten coverer to name its covers (each snapshot of a growing aspect rewrote and re-judged every earlier body). A part dropped as covered counts covered, its carriers the held valid snapshots on its chain.
- The chain is sound only because `covered` judges a held body by the join, not the frontier: a snapshot can carry writes past its frontier, and by the frontier a holder would call uncovered what a node that dropped the body calls covered, re-placing it every pass for the other to delete.
- **Fetching it back**: the body counts missing, so sync fetches it where a source shows it and asks reader peers by ID (spec/sync-judgement.md §4 Dropped bodies); a holder finds it uncovered, so must-hold, and logs it again. With no copy anywhere the write is gone at every node alike.

## Flips against dropped data
The one class of honest-use read divergence: validity is a non-monotone function of the held set (an explicit lowering arriving late turns applied writes invalid), so a node that dropped a body it would need computes a different join than one that kept it. The class is (a validity flip) x (a non-vouching drop under the flipped write).
- Every flip is an explicit lowering arriving late; `until` and self-removals are judged at the write's own `ts`, so they never flip. Compaction vouches; expiry and purge leave no effect anywhere (spec/crdt.md §4.7). Each new dropping mechanism re-opens a shape of the class, so the fix is a rule, not per-case patches.
- **The rule** (spec/history.md §10, spec/sync-judgement.md §4 Dropped bodies; `retention::takes_late`): a body dropped other than as covered counts as never received, and a copy arriving again joins and is judged again; an uncovered body is the same rule. Memory parts stay final. So nodes holding the same bodies read alike; a node lacking one gets it from any holder; with none it is gone alike.
- **Rejected: removal rules.** Convergence is decided by what the node dropped, not by the removal rule. Giving up retroactive invalidation: by arrival breaks determinism, by a chosen peer is a sequencer, by claimed `ts` is still retroactive, and the removed writer would keep write power. Binding writes to key epochs: an epoch proves only a lower bound on write time. A first-witness receipt frontier on every delta: reduces loss, closes no divergence. A reach-back window on `ts`: backdated vandalism is what removal prevents.
- **Holes left** (F forged by an authenticated writer, bounded; C clock or arrival, transient; L nodes alike but something lost):
  - Drops in the role walk are never undone within it (L; spec/validity.md §1.6 The timeline).
  - Differing copies join by copy order (F, no divergence). Equivocation by a valid writer whose first commit's writes are all dead: nodes holding the first void both, those that forgot it count the second (F). A forged snapshot listing a part shows the commit partly until the part arrives (F).
  - A keep bound or an `until` straddled by two clocks (C, seconds); a value read past its T until the next tick (C).
  - **Session-sources double removal**: a write left out of A's frontier because Y's snapshot covered it, then Y removed by a frontier not covering that snapshot: lost alike (L; a lowerer listing every commit avoids it).
  - Writes the remover had not received: lost alike; a re-grant brings back only what some node still holds (the designed semantics).

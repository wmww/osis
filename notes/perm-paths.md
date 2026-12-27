# osis-perm: the walk along stated paths
> Summary: How `osis_perm::paths` judges roles, the one walk the engine judges by: the rule, content and purges as point queries, the walk replayed from the earliest key an update touches, components, trust for forks, what it costs, the engine on it, where it reads less than the spec, rejected rules, how it is checked against roles-model.

The rules: spec/validity.md, spec/permissions.md. Why they are so: notes/write-path.md, notes/removal.md, notes/forks.md. Open questions in the walk: issues/walk-open-readings.md.

**Principle: a part's role rests on the grants of the one path it states, read in key order. A lowering is judged where a pass reaches it holding its role. It applies, for the rest of the walk, if its drops leave its own authority standing; else it is void until a later pass judges it again.** Nothing searches for another path. The rest follows: what a part needs of each grant, what a lowering puts in question (the parts resting on its grant whose need it no longer meets), and which writes a trusted lowering takes out before the walk (its seeds).

**Content follows from it.** Whether a delta is valid is asked along its path when needed. Nothing is stored per delta but its facts, so a lowering costs nothing per delta it cuts.

## Rules a fresh reader may not expect
Each is the spec's.
- A part rests on its stated path alone. Losing that is a fall even if another path keeps the role.
- A cut's list answers that cut. Where the cut took down a re-grant it also answers the hop's earlier cuts, but no other hop's.
- A void lowering drops nothing.
- A commit's grant writes on one thing fall together.
- An actor rewriting its own grant unchanged lowers.
- **Order within a commit**: parts on no hop of a path the commit states come first, then those on one; in each group by thing, then actor.
- **The key hop** (key actor, the thing signed as) is a grant like any, first on every path.
- **A finalize** is not flagged. It is read off the part: a removal of another actor's grant with no list.
- **Closes** (spec/permissions.md §1.5): closing thing G makes every grant G holds give nothing to a part dated after it. A record's expiry reads the same way. G's close is a pseudo-grant, so parts resting on G's grants share its component.

## Content by point query
- **Stored per grant**: its applied writes by key, each with the grant's state after it; its **cuts** at write and at admin (applied explicit writes that take the role below that level); its first point at each level, for a re-grant.
- **Judging a delta**: per hop, the value before its position and the last cut after it. Only if that fails: whether the cuts are answered by a list or an addendum naming the commit, then the re-grant. So an appended delta costs its hops times a logarithm, whatever is held.
- **A purge request's right** is the same query, at admin and at write. Which deltas a request names, and whether its right reaches them, is the engine's (`retention::purge`). A destruction needs admin.
- **Own cover** (spec/validity.md §2.6): a snapshot marked own also counts where an applied lowering by its author, ordered after it, lists it.
- **Addenda** are the one stored validity. No addendum vouches for another, so it is not recursive. Vouching for purges is not built (issues/addenda-gaps.md).
- **`Changed`** tells the engine what to judge again: statuses, and per grant the earliest key its history changed and the latest changed cut, never a list of deltas. The engine indexes deltas by grant and position. Then, for each whose verdict moved, it judges those it names, until none moves.

## One definition
The walk is a run of passes over the held parts in key order. Drops and verdicts carry from pass to pass (spec/validity.md §1.3). A pass that ends in drops is cut back to the earliest one and goes on from there, since everything before it steps unchanged.

**An update replays from the earliest key it touches.** Events judged at or after that key are undone, the pass is cut back, and the walk goes on. This equals the walk from scratch: a pass that judged something before the key had read nothing at or after it. So from scratch, update and forget are one code path.

**Every role commit taken is walked** (spec/validity.md §1.9), applied or not: a drop or verdict of the settled walk may rest on a part that only an earlier pass applied.

## Components
A verdict reads only the grants it can reach. A held part joins the grants it touches that some held part sets, so an update walks only its component (`Paths::single` walks everything in one, as a test mode). A grant no held part sets joins nothing, else every commit signed as S would be one component.
- **Merge**: the smaller side's parts and events move to the larger, then the walk replays from the joining part.
- **Components never split.** After a forget, or through a part that can never apply, things stay joined. It costs later replays, never a wrong reading (issues/perm-eval-cost.md).
- An organization whose admins act through it on everything is one component by design.

**Trust per component.** For a fork, a trusted lowering's seeds are taken out before the walk. A trusted write that the walk does not apply is void, and the component is walked again without it. Where several fail together, each is tried with the others inactive, and only those that fail there too are void.

**Addenda, by reach.** An update judges again only the addenda whose path or names it moved.

**Snapshot carries.** A snapshot carries the held commits whose counters meet a write its held body holds, never what its frontier claims, which is only its writer's word. A list that names a snapshot names what it carries, for that thing and aspect.

**Forget and update.** A grant write leaves at its key, as a backdated one comes. A delta leaves only the indexes. A commit read as it was is not taken again.

**The void check** (`keeps`) reads back along the setters of a lowering's path, reading each once.

**The delta-facts seam.** The walk reads delta facts through a trait (`paths::Store`), so they could come from the engine's store instead of memory, about 4 KB a small commit (issues/memory-per-commit.md). Today `MemStore` is the only one. It would be the engine's first index read from the store on demand, inside an update, undone with the transaction. A walk built over a store that kept its facts would skip those commits, so a rebuild has to fill it.

## Cost shapes
Counted at n and 10n in `core/perm/tests/it/paths/counts.rs`.
- **A part at the end**: its own step. **A backdated or forgotten part, or a lowering that applies with drops**: its component from the earliest key touched.
- **k lowerings that each drop an early write**: k restarts through what lies between. One admin can force that.
- **Void lowerings at the end of a chain of k grants**: k squared for k of them.
- **A fork probe**: trust switched on and back for one component.
- **A cut delta** reads every list and addendum naming its commit, junk included, so a hostile party can make one judgement long.
- A walk replaying only what read something changed is not built: the simplest right walk wins, and many role changes being fast is no priority.

## The engine on it
- **`timeline::Timeline`** is one object over the walk for the whole held set. It answers statuses, rosters, effective roles at a point, and how long an actor held a role. `apply::validity::reading` gives the walk each held commit, as a function of the index.
- **The walk is never read behind what is held.** Each input notes that a commit's reading may have moved (`Held::touch_commit`), and `Core::timelines()` asserts that nothing is owed. A single change is given at once, a batch once at its end: giving each role commit by itself made opening square. Rejected: updating when somebody reads (readers cannot), and checking every read (3.6 times the test cost).
- **Waiting**: a part waits while a grant of its path is neither a record grant nor set by a held write ordered before it (`validity::path_judged`), read by the walk's own path, so that waiting and judging agree. It asks for no grant past the first that gives nothing: else whoever stated a path it has no role along learned, by what waited or was served, whether the rest of it exists; and one such statement named by a rotation left every reader asking without end for what nobody gives. So a role commit whose path ends on the way goes as its header (`State::path_ends`).
- **A missing record**: parts whose record chain stops at a thing with no held record are filed under it and given again when it comes.
- **A lowering's list**: what the authors resting on the lowered grants wrote there (`receipt::scope_of`). **Addenda owed**: per cut, the deltas stated along that hop.

## Read short of the spec
To finish against the model:
- A snapshot's stated facts are read empty, and a copy it carries is held invalid.
- A commit's own grant writes are ordered by the path for their own thing only (issues/stated-path-certificates.md).
- "Could ever purge" (spec/history.md §2) is read from roles of any validity at any time, not along the stated path.
- Coarse: `Engine::forks` copies the timeline, and `path_now` is stamped whole.

## Rejected
Most have a control in roles-model, which fails.
- **A cap on how far a void check reads**: the verdict would depend on the cap.
- **Refusing a commit with several grant writes**: a single-use link is redeemed by one, whose leave is on its own path's last grant, and would apply nowhere.
- **Each part of a commit falling by its own need**: a leave could fall while the grant beside it stands, splitting a link redeemed twice. To drop a leave with its link's grant would name links in the rule.
- **A list answering any cut**: a later remover of A's writer would bring back what that writer wrote through a thing that had already lost A.
- **A self-removal or a may-grant grant as a candidate for a fork**: they carry no list, so an honest leave would show a fork.
- **Taking verdicts back** (a walk that is not judged once): every one tried fails worse (notes/reference-models.md, paths 16).

## The differential
`core/perm/tests/it/paths/` compares every reading with roles-model `paths` under `Rules::purging`, per node view: statuses, histories, final roles, void trusted writes, content, copies, purge rights and forks.
- It generates grant histories, the removed-node story, purges, and content with addenda and covers. Updates and forgets in random order must read as from scratch, with `Changed` exact.
- The model knows every snapshot everywhere, so a world is read as the view knows it (`as_known`).
- `hand.rs`, `hand_content.rs`, `hand_purge.rs`: a hand world per rule, named as the model's. `shapes.rs`: hostile shapes no generator makes.
- Each control of the model fails a default test here. One planted fault is caught by nothing: no stamp when a drop happens within a run.
- `_plain` properties run in the gate, `_large` at a tenth of their size; `OSIS_FULL=1` runs all.

# osis-perm: acts judged by their reasons
> Summary: How `osis_perm::paths` judges roles: acts and what they need, the two readings (nothing trusted; the node's own) and how each is kept as commits come and go, trust, content and purges as point queries, what it costs, the engine on it, where it reads less than the spec, how it is checked against roles-model.

The rules: spec/validity.md §1, §2, §5, spec/permissions.md. Why they are so: notes/studies/removal-judgement.md, notes/forks.md.

**Principle: an act stands if what it rests on was given by a standing act and no standing act since strikes it.** Nothing searches for another path, and no step on the way to a reading leaves a mark on it. Whether a delta is valid is asked along its path when needed, so a removal costs nothing per delta it cuts.

## The parts
| file | holds |
|---|---|
| `paths/parts.rs` | the held grant-class parts, their acts, what each needs of which grant, and who reads an act |
| `paths/could.rs` | what could have applied; a part that could not has no act |
| `paths/judge.rs` | a `Reading`: verdicts, settling, loops, and keeping it |
| `paths/look.rs` | a reading asked: what a grant gives when, and the clauses content shares |
| `paths/content.rs` | deltas, lists, addenda, snapshots, purge rights |
| `paths/mod.rs` | `Paths`: the two readings, the trust set, forks, `Changed` |
| `timeline.rs` | rosters, effective roles, tenures over it |

- A part has at most two acts: what it gives and what it takes. A giving below admin with no list has a second that takes nothing: "an act needing admin in its place" (spec/validity.md §1.3). A finalize is one act nobody reads.
- What a grant gives is a list of values (`Values`): a write below admin with no list only gives, so a grant may give write for a while and read after.

## Two readings
- **The open reading** trusts nothing (spec/validity.md §5.3). Stores and spent keys ask it, as `Side::May` or `Side::Surely`: each undecided act is read as helps the question, or as hinders it, at each place by itself. `May` is asked besides of the **parts** (`Paths::parts`, `Reading::given_that`): per contested grant the open reading settled on, once as if a taking on it stood and once as if none did. A question must hold whole in one of each two, so a path is asked at once (`gave_along`, `gives_along`, `roles_on_now`), never hop by hop.
- **The node's own** settles what that leaves undecided, by the trust set. While nothing is undecided there they are one, and only one is kept.
- Both are the same code. The open one alone is kept as commits come and go; the node's own is worked out from it anew (`Reading::under`), as whether trust stands in a loop reads the trust set and grounds outside the loop.

## Keeping a reading
Each settled act has a **rank**; what settled it has a lower one. When something comes or goes:
1. Every act that reads it is judged again on its reasons of lower rank alone. One that they settle alike stays. Any other is opened, with the whole of a loop it was settled in, and on from it.
2. What is open is settled by reasons, then loop by loop. A loop is looked for only from acts whose reasons moved, or from an opened taking that falls by itself.

Ranks are what makes stopping early right: two acts that each hold the other up would else both stay when the reason they had is gone. An act fallen since, of higher rank, is read as open too, so this one question goes over the fallen parts of a grant.

**New acts that move nothing are taken in as they are** (`Reading::takes_in`), in the node's own reading: those no held act reads, and those that all fall by a reading whose every standing taking is trusted (proved in the study). Without that a removed admin has everything under whom they strike read again by each act anybody makes.

## Trust
- The set is moved by the caller at the end of a batch (`trust_what_stands`), never within one: several updates may make one batch.
- It is the takings that stand, no others. Only `answers()`, those undecided in the open reading, need keeping on disk.
- `forks()` and a choice work the node's reading out from the open one: the loops trust settled are not kept as such.

## What it costs
Counted at n and 10n in `core/perm/tests/it/paths/counts.rs`, in parts read.
- One more act costs what it reads: a grant, a removal, an act that falls in the node's reading, an honest act beside what a removed admin made up.
- k removals of one actor that name nothing cost what hangs on that actor, each.
- Beside an open fork, or one trust settled, an act that a held one reads costs what is undecided in the open reading, as the node's own is worked out anew.
- The parts are worked out when first asked after an update. They cost what is undecided, twice per contested grant. Only a grant that surely was given and whose actor made an undecided taking is contested, so a removed admin adds none, whoever they let in or take from.
- What takes everything down costs one pass over it. So does, in the open reading, each removal by a removed admin that takes its own ground.
- **Undecided** counts k removals of one actor once beside each act that hangs on that actor: a choice, a listing of forks and working out the node's own reading each cost that. The end of a batch asks for the open forks alone, worked out once until an act moves (`Paths::open_forks`): it comes with every message, whoever sent it.
- A delta costs its hops, the lowerings after it on them, and what names its commit, junk included: a hostile party can make one judgement long.

## Content
- `Changed` tells the engine what to judge again: per grant the earliest key it changed from and the latest lowering concerned, never a list of deltas. The engine indexes deltas by grant and position.
- No verdict is stored. An addendum reached has what it lists judged again, whether or not its own verdict moved.
- **Snapshot carries.** A snapshot carries the held commits whose counters meet a write its held body holds, never what its frontier claims. A list that names a snapshot names what it carries, for that thing and aspect; one not held names nothing.
- **The delta-facts seam.** Delta facts are read through a trait (`paths::Store`), so they could come from the engine's store instead of memory (issues/memory-per-commit.md). Today `MemStore` is the only one.

## The engine on it
- **`timeline::Timeline`** is one object for the whole held set. `apply::validity::reading` gives it each held commit, as a function of the index.
- **It is never read behind what is held.** Each input notes that a commit's reading may have moved (`Held::touch_commit`), and `Core::timelines()` asserts that nothing is owed. A single change is given at once, a batch once at its end.
- **Waiting**: a part waits while a grant of its path is neither a record grant nor set by a held write ordered before it (`validity::path_judged`). It asks for no grant past the first that gives nothing: else whoever stated a path it has no role along learned whether the rest of it exists.
- **A missing record**: parts whose record chain stops at a thing with no held record are filed under it and given again when it comes.

## Read short of the spec
- A snapshot's stated facts are read empty, and a copy it carries is held invalid.
- "Could ever purge" (spec/history.md §2) is read from roles of any validity at any time, not along the stated path.

## The comparison
- `core/perm/tests/it/paths/live.rs`: worlds of every kind of role write, of admins that mostly remove each other, of content with addenda and covers, and of purges and own covers. Commits come and go in batches, with choices. After every update both readings are as from scratch; after every batch and choice all of it is as roles-model `Judging::Spec`, the trust set and the forks among it.
- Tiny, story, content, purge and close worlds are read once each, from scratch. `hand*.rs`: a hand world per rule. `shapes.rs`: hostile shapes no generator makes.
- The model keeps an idle act for a self-removal's and an ended value's giving, and one value per grant for what it lets grant; the comparison leaves those out.

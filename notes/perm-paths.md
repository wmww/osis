# osis-perm: acts judged by their reasons
> Summary: How `osis_perm::paths` judges roles: acts and what they need, the two readings (nothing trusted; the node's own) and how each is kept as commits come and go, trust, content as point queries, what it costs, the engine on it, where it reads less than the spec, how it is checked against roles-model.

The rules: spec/validity.md §1, §2, §5, spec/permissions.md. Why: notes/studies/what-stands.md, notes/forks.md.

**Principle: an act stands if what it rests on was given by a standing act and no standing act since strikes it.** Nothing searches for another path, and no step on the way to a reading leaves a mark on it. Whether a delta is valid is asked along its path when needed, so a revoke costs nothing per delta it cuts.

## The parts
| file | holds |
|---|---|
| `paths/parts.rs` | the held grant-class parts, their acts, what each needs of which grant, and who reads an act |
| `paths/could.rs` | what could have applied; a part that could not has no act |
| `paths/judge.rs` | a `Reading`: verdicts, settling, loops, and keeping it |
| `paths/look.rs` | a reading asked: what a grant gives when, and the clauses content shares |
| `paths/content.rs` | deltas, snapshots, who may purge |
| `paths/vouch.rs` | what fell to a lowering, what of it a node may vouch for, what keeps a grant |
| `paths/mod.rs` | `Paths`: the two readings, the trust set, forks, `Changed` |
| `timeline.rs` | grants, effective roles, tenures over it |

A part has at most two acts: what it gives and what it takes.

## Two readings
- **The open reading** trusts nothing (spec/validity.md §5.3). Stores and spent keys ask it, as `Side::May` or `Side::Surely`: each undecided act is read as helps the question, or as hinders it, at each place by itself. `May` is asked besides of the **parts** (`Paths::parts`): per contested grant, once as if a taking on it stood and once as if none did. A question must hold whole in one of each two, so a path is asked at once (`gave_along`, `gives_along`, `roles_on_now`), never hop by hop.
- **The node's own** settles what that leaves undecided, by the trust set. While nothing is undecided there they are one, and only one is kept.
- The open one alone is kept as commits come and go; the node's own is worked out from it anew (`Reading::under`), as whether trust stands in a loop reads the trust set and grounds outside the loop.

## Keeping a reading
Each settled act has a **rank**; what settled it has a lower one. When something comes or goes:
1. Every act that reads it is judged again on its reasons of lower rank alone. One that they settle alike stays. Any other is opened, with the whole of a loop it was settled in, and on from it.
2. What is open is settled by reasons, then loop by loop.

Ranks are what makes stopping early right: two acts that each hold the other up would else both stay when the reason they had is gone.

**New acts that move nothing are taken in as they are** (`Reading::takes_in`): those no held act reads, and those that all fall by a reading whose every standing taking is trusted (proved in the study). Without that a revoked admin has everything under whom they strike read again by each act anybody makes.

**Trust** is moved by the caller at the end of a batch (`trust_what_stands`), never within one. It is the takings that stand, no others. Only `answers()`, those undecided in the open reading, need keeping on disk.

## Words
- **A vouch is an item with no act**, at the start of its `ts`. A **word** (a list's or a vouch's, for one act) is no act either but a question asked of a reading (`Reading::said`, `keeps`). It goes forward in time, so it ends. Each is answered once per question (`Told`), or many revokes naming one act would make it exponential.
- **What strikes a list's own lowering asks after no word of that list**, read as a strike is. Without it a vouch a revoked admin made up moves a node's side.
- **Acts can hold each other up**, as a vouch is later than the act it is for. So `Reading::standing` is a least fixpoint, and what only holds itself up falls (`unfounded`).
- A giving, taking or vouch is read by all that the lists and vouches resting on its grant name (`Parts::spoken`).

## A loop with no taking
As a list's word is struck only where the list's own lowering is kept, an act can stand just where it falls: whoever vouches for a lowering and not for what its list names of their own ground makes one, once that lowering is chosen. There is no taking to choose, so all of it falls (spec/validity.md §1.5, 1), or the thing would stay pending for ever. An honest node writes no such vouch (`Paths::vouching`).

## Falls read either way
A taking that no side can hold falls (spec/validity.md §1.5, 3), but trust is asked first. The open reading trusts nothing, so the node's own opens again each loop settled so in which it trusts a taking (`Reading::doubted`), and what hangs on it. So what stands in the open reading need not stand in the node's own. Such a loop is listed as a fork only where the two read it apart.

## What it costs
Counted at n and 10n in `core/perm/tests/it/paths/counts.rs`, in parts read.
- One more act costs what it reads. k revokes of one actor that name nothing cost what hangs on that actor, each. What takes everything down costs one pass over it.
- Beside an open fork, or one trust settled, an act that a held one reads costs what is undecided in the open reading (issues/side-judgement-work.md).
- A delta costs its hops, the lowerings after it on them, and what names its commit, junk included: a hostile party can make one judgement long.

## Content
- `Changed` tells the engine what to judge again: per grant the earliest key it changed from and the latest lowering concerned, never a list of deltas. No verdict is stored here.
- A snapshot carries the held commits whose counters meet a write its held body holds, never what its list claims. A list that names a snapshot names what it carries, for that thing and aspect; one not held names nothing.
- **The delta-facts seam.** Delta facts are read through a trait (`paths::Store`), so they could come from the engine's store instead of memory (issues/memory-per-commit.md). Today `MemStore` is the only one.

## The engine on it
- **`timeline::Timeline`** is one object for the whole held set, never read behind what is held: each input notes that a commit's reading may have moved (`Held::touch_commit`), and `Core::timelines()` asserts that nothing is owed.
- **Waiting**: a part waits while a grant of its path is neither a record grant nor set by a held write ordered before it (`validity::path_judged`). It asks for no grant past the first that gives nothing: else whoever stated a path it has no role along learned whether the rest of it exists.

## Read short of the spec
- A snapshot's stated facts are read empty, and a copy it carries is held invalid.
- "Could ever purge" (spec/history.md §2) is read from roles of any validity at any time, not along the stated path.

## The comparison
`core/perm/tests/it/paths/live.rs`: worlds of every kind of role write, of admins that mostly revoke each other, of content, of purges and of closes. Commits come and go in batches, with choices. After every update both readings are as from scratch; after every batch and choice all of it is as roles-model `Judging::Spec`, the trust set and the forks among it. `hand*.rs`: a hand world per rule. `shapes.rs`: hostile shapes no generator makes.

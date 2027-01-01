# osis-perm: whose a commit is, and what it may do
> Summary: How `osis_perm::Perm` judges what a node holds: actors' key sets and which rivals a node goes by, acts and what they need, words for both, the two readings and how each is kept as commits come and go, hidden role commits, content as point queries, what it costs, and how it is checked against roles-model.

The rules: spec/actors.md §2 to §5, spec/validity.md §1, §2, §5. Why: notes/actors.md, notes/studies/what-stands.md, notes/studies/succession-rules.md, notes/forks.md.

**Principle: an act stands if it is its author's, its author's grant was given by a standing act, and no standing act since strikes it.** The first is answered by keys, or by words. A word stands by its writer's role, so both settle together. No step on the way to a reading leaves a mark on it. Whether a delta counts is asked when needed, so a revoke costs nothing per delta it cuts, and a replaced key costs only what came too late for it.

## The parts
| file | holds |
|---|---|
| `actors.rs` | the successions held and trusted, and what moves as they come and go |
| `unit.rs` | an actor's sets of keys as a graph (`Form`), and what who goes by some of them reads there (`Way`, `Unit`) |
| `auth.rs` | what a commit's keys take to be its actor's (`Auth`) |
| `parts.rs` | the held grant writes and words, their acts, what each needs, and who reads an act |
| `could.rs` | what could have applied; a part that could not has no act |
| `judge.rs` | a `Reading`: verdicts, settling, loops, words, and keeping it |
| `look.rs` | a reading asked: what a grant gives when, and the clauses content shares |
| `content.rs` | deltas, snapshots, who may purge |
| `vouch.rs` | what a node has to say: `owed` |
| `perm.rs` | `Perm`: the two readings, the trust set, forks, what is hidden, batches, `Changed` |

A grant write has at most two acts: what it gives and what it takes. An act stands in one of its ways (`Ground`): a giving below admin has two, as an admin's and as a may-grant grant, and every walk over what an act hangs on goes by way. A commit's own words are an item with no act.

## Keys
- Perm is given no succession of a freestanding actor: the engine refuses it where it comes (`actors::learn`), and only it holds the records that tell.
- An actor's sets grow by each succession that comes, each after those it names (`Form::grown`), and are worked out anew where one goes. A set is named by the succession that gave it, and never known by its keys: they are public, and whoever held one that was replaced can give an honest one's again. So nothing depends on the order they came in or on what else came, the graph has no circle, and it is as big as what the successions weigh. roles-model's `tests/names.rs` holds that.
- Several sets may have one key, as after a read succession (spec/actors.md §2): a commit signed with it is of each.
- What a commit is asked about is what replaced the last sets that have a key of it, on the line of each end the node comes to (`Form::asked`). At an end whose line has none of them only words count, shared by all keys that came of the same sets (`Beside`). What an update moved is told by the sets that came on a line or left all (`Unit::moved_since`), never by asking of each key: n rivals ask n things of each of n.
- osis-keys takes how each set stands from here (`Actors::stands`): only one place says which successions count.
- A write set is of one admin set, and goes with it.
- **`Auth`** is a list of tests over words, the same for all signed alike. It knows no time of receipt: it holds the last ms at which each succession was still ahead, by its date and by when it came. So `Changed::signed` says per key after which ms commits read otherwise, and content had in time is not looked at again.
- **In time is only for keys on the line the node goes by.** Else a rival made by one long revoked turns good once an honest succession takes it along.
- **What a succession takes by its date** (spec/actors.md §4.2) is an act: `Dated` (succession, thing, need), an item on no grant, resting on the actor's. It is there while a held grant write or word may fall to it (`Parts::follow_dated`), under an ID no commit has, by which it is trusted and kept (`Perm::dated` says of what). For content, on which nothing rests, it is asked anew each time (`Reading::takes_by_date`), so no delta makes an act.
- **An answer** (spec/actors.md §5.3) is such an item too, with `Need::Words`: it rests on no grant and stands by the words against its succession on the thing. The one for admin is kept as an act, and the one for write, on which only content hangs, is asked anew (`Reading::is_answered`). Where it strikes, `Auth` no longer lets through what came in time.

## Two readings
- **The open reading** trusts no taking (spec/validity.md §5.3). Stores and spent keys ask it, as `Side::May` or `Side::Surely`: each undecided act is read as helps the question, or as hinders it.
- **The node's own** settles what that leaves undecided, by the trust set. While nothing is undecided there they are one, and only one is kept.
- The open one alone is kept as commits come and go; the node's own is worked out from it anew (`Reading::under`), as whether trust stands in a loop reads the trust set and grounds outside the loop.
- Whose a commit is reads alike in both. **Hidden role commits**: a copy of the reading with them read as authored says on which things they matter (`Perm::matters`). It is made only while some may, and not for a thing the node has read.

## Keeping a reading
Each settled act has a **rank**; what settled it has a lower one. When something comes or goes:
1. Every act that reads it is judged again on its reasons of lower rank alone. One that they settle alike stays. Any other is opened, with the whole of a loop it was settled in, and on from it.
2. What is open is settled by reasons, then loop by loop.

Ranks are what makes stopping early right: two acts that each hold the other up would else both stay when the reason they had is gone.

**New acts that move nothing are taken in as they are** (`Reading::takes_in`): those no held act reads, and those that all fall by a reading whose every standing taking is trusted (proved in the study). Without that a revoked admin has everything under whom they strike read again by each act anybody makes.

**Batches**: `Perm::end_batch` leaves out rivals made by who is out, then trusts what stands and what it goes by. What it leaves out reads other things' grants, so it goes round until nothing moves, a rival left out twice staying out.

## Words
- A **word** (a list's or a commit's own, for one act) is no act but a question asked of a reading (`Reading::keeps`, `mine`, `own_word`). Names go by hash, so no commit speaks for itself. Each is answered once per question (`Told`), or many revokes naming one act would make it exponential.
- **What strikes a list's own lowering asks after no word of that list**, read as a strike is. Without it a word a revoked admin made up moves a node's side.
- **Acts can hold each other up**, as a word is later than the act it is for, and by a word an act may be its author's whose grant is what lets the word stand. So `Reading::standing` is a least fixpoint, and what only holds itself up falls (`unfounded`).
- **A vouch says nothing against what takes its own keys**, or it needs a word itself, and one node goes on without end.

## A loop with no taking
As a list's word is struck only where the list's own lowering is kept, an act can stand just where it falls: whoever vouches for a lowering and not for what its list names of their own ground makes one, once that lowering is chosen. There is no taking to choose, so all of it falls (spec/validity.md §1.5, 1), or the thing would stay pending for ever. An honest node writes no such vouch (`Perm::owed`).

## Two stories
Why a date is judged as an act and neither believed nor ignored. A node holds, each by keys current when it came: F lets in X, X revokes F, then a succession of F dated before both.
- F is Mallory's account, X is Bob, whom she let in. The succession is her revenge: believed, Bob and all she ever let in lose the thing.
- F is an account that just revoked Zed, X is Zed's friend. The succession is honest: ignored, the friend has the thing.

The node sees the same in both, so it is a fork, and it stays where it was. Where nobody revoked F the date is believed; where the revoke rests on nothing the date takes, it is not. A made-up leave of F is such a fork as well.

## Falls read either way
A taking that no side can hold falls (spec/validity.md §1.5, 3), but trust is asked first. The open reading trusts nothing, so the node's own opens again each loop settled so in which it trusts a taking (`Reading::doubted`), and what hangs on it. So what stands in the open reading need not stand in the node's own. Such a loop is listed as a fork only where the two read it apart.

## What it costs
- One more act costs what it reads. k revokes of one actor that name nothing cost what hangs on that actor, each.
- Beside an open fork, or one trust settled, an act that a held one reads costs what is undecided in the open reading (issues/side-judgement-work.md).
- A succession costs its actor's successions so far, and the role commits by the keys whose reading it moves: `counts::many_successions_cost_what_they_weigh`.
- A delta costs the lowerings after it on its author's grant, and what names its commit, junk included: a hostile party can make one judgement long.

## Content
- `Changed` tells the engine what to judge again: per grant the earliest key it changed from and the latest lowering concerned, per key of an actor from when on, never a list of deltas. No verdict is stored here.
- A snapshot carries the held commits whose counters meet a write its held body holds, never what its list claims. A list that names a snapshot names what it carries, for that thing and aspect; one not held names nothing.
- **The delta-facts seam**: delta facts are read through a trait (`Store`), so they could come from the engine's store instead of memory (issues/memory-per-commit.md). Today `MemStore` is the only one.

## Checking
- `tests/it/live.rs`: random worlds of anybody's grants, words, successions and content at any date (`roles_model::worlds`), coming and going in batches, with choices of every kind. After every update all is as roles-model reads it, and what moved is told; at the end, opened again from what is kept.
- `live::what_gives_takes_nothing`: a grant write without a list, to one who made no role commit there, takes away nothing that counted.
- `tests/it/hand.rs`: a rule each, that random worlds meet too seldom.
- `tests/it/honest.rs`: people with a node each, through up to three actors or many behind one, who act by the writers' rules (`net.rs`): that they settle with no user, what is lost, and that what a revoked one makes up beside them after each step moves nothing, new keys of the actors it was behind among it, also with a friend still in who writes. `controls` turns the writers' rules off one by one. That a set by who is out is due shows in none of its counts; handing over, putting out and the lists of leaves show in how many forks stay open and what is lost, not as a failure.

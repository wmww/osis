# Today's code for roles and keys
> Summary: For who has to work in osis-perm, or in what the engine does with roles and keys, before issues/design-pass.md rebuilds both: what of today's rules goes, where each part is, how a reading is kept, when keys are replaced and words written, what it costs, how it is tested.

The rules it carries: spec/actors.md §2 to §8, spec/validity.md §1, §2, §5, spec/keys.md. Why things are so: notes/permissions.md, notes/forks.md, notes/keys.md.

## What not to build on
issues/design-pass.md, Steps, 4 deletes osis-perm and most of what is here. A fault in one of these goes into its issue and is not mended:
- **Coming in time as a reason to count**, and with it what a succession takes by its date (`Dated`), answers by any admin, and successions that hand over or put out.
- **Hidden role commits** that hold a thing pending.
- **Grants to an actor** without saying to which of its keys.
- **The own cover** of a revoke, and lists that name what a snapshot carries (issues/snapshots-as-plain-content.md).
- **May-grant**, and that an admin's node closes the grant of who left with it (`Engine::left_open`). In the rules to come no node lowers anybody unasked.
- **That lowering a joiner ends the link** it came by.
- **Facts of content in perm** (`Store`, `MemStore`), and a second copy of the grants in the engine (`Held`).

What stays is the way of judging: an act stands by its reasons, and what goes round in a loop is a fork (notes/studies/what-stands.md).

## osis-perm
**Principle: an act stands if it is its author's, its author's grant was given by a standing act, and no standing act since strikes it.** No step on the way to a reading leaves a mark on it. Whether a delta counts is asked when needed, so a revoke costs nothing per delta it cuts.

| file | holds |
|---|---|
| `actors.rs` | the successions held and trusted, and what moves as they come and go |
| `unit.rs` | an actor's sets of keys as a graph (`Form`), and what somebody who goes by some of them reads there (`Way`, `Unit`) |
| `auth.rs` | what a commit's keys take to be its actor's (`Auth`) |
| `parts.rs` | the held grant writes and words, their acts, what each needs, and who reads an act |
| `could.rs` | what could have applied; a part that could not has no act |
| `judge.rs` | a `Reading`: verdicts, settling, loops, words, and keeping it |
| `look.rs` | a reading asked: what a grant gives when, and the clauses content shares |
| `content.rs` | deltas, snapshots, who may purge |
| `vouch.rs` | what a node has to say: `owed` |
| `perm.rs` | `Perm`: the two readings, the trust set, forks, what is hidden, batches, `Changed` |

- **Two readings.** The **open** one trusts nothing (spec/validity.md §5.3). Blind stores and spent keys ask it, each undecided act read as helps the question (`Side::May`) or as hinders it (`Side::Surely`). The **node's own** settles the rest by its trust set. While nothing is undecided they are one. Only the open one is kept as commits come and go; the other is worked out from it anew (`Reading::under`).
- **A set of keys** is named by the succession that gave it, and never known by its keys: these are public, and whoever held a replaced one can give an honest one's again.
- **A commit is asked about** what replaced the last sets that have a key of it, on the line of each end the node comes to (`Form::asked`). `Auth` is that as a list of tests over words, the same for all that is signed alike.
- **A word** is no act but a question asked of a reading (`Reading::keeps`, `mine`, `own_word`). Each is answered once per question (`Told`), or many revokes that name one act would make it exponential.
- **Acts can hold each other up by words**, so `Reading::standing` is a least fixpoint, and what only holds itself up falls (`unfounded`). A loop with no taking in it has nothing to choose, so all of it falls.
- **Batches**: `Perm::end_batch` leaves out rivals made by who is out, then trusts what stands and what it goes by. Leaving out reads other things' grants, so it goes round until nothing moves. A rival left out twice stays out.

### Keeping a reading
Each settled act has a **rank**, and what settled it has a lower one. When something comes or goes, every act that reads it is judged again on its reasons of lower rank alone. One that they settle alike stays; any other is opened, with the whole of a loop it was settled in, and on from it. Without ranks two acts that each hold the other up would both stay once the reason they had is gone. New acts that move nothing are taken in as they are (`Reading::takes_in`), or a revoked admin has everything read again by each act anybody makes.

A kept reading can go astray, where one worked out from what is held cannot: issues/perm-kept-reads-otherwise.md.

### What it costs
- One more act costs what it reads. Beside an open fork it may cost all that is undecided (issues/side-judgement-work.md).
- A succession costs its actor's successions so far, and the role commits by the keys whose reading it moves.
- A delta costs the lowerings after it on its author's grant, and what names its commit, junk included: a hostile party can make one judgement long.

### Content
A delta is judged at the start of its `ts`, before the grant writes of that `ts`: a commit is stamped above all its node held on the thing, so the two were written apart, and to order them by ID would let a lower one win. `created.0` counts whoever writes it, or every revoke would have to list each thing's record for good.

`Changed` tells the engine what to judge again: per grant the earliest place it changed from and the latest lowering concerned, per key of an actor from when on, never a list of deltas. No verdict is stored in perm.

**The delta-facts seam**: facts of deltas are read through a trait (`Store`), kept in memory by `MemStore`, its only one. Both go.

### Checking
- `tests/it/live.rs`: random worlds of anybody's grants, words, successions and content at any date, coming and going in batches. After every update all is as roles-model reads it, and what moved is told.
- `tests/it/hand.rs`: a rule each, that random worlds meet too seldom.
- `tests/it/honest.rs`: people with a node each, through actors, who act by the writers' rules: that they settle with no user, what is lost, and that what a revoked one makes up moves nothing. `controls` turns the writers' rules off one by one.

## The engine
**Principle**: what a node may open, whether a key counts and what it owes are read from the role commits held, never queued by arrival. Only opened secrets, and what each role commit says of keys, are stored.

- `engine/held.rs`, `engine/roles.rs`: what perm is given, grants, the node's own role. `sides.rs`: forks (notes/forks.md).
- `actors.rs`: the records of actors, their successions and what these tell.
- `keys/mod.rs`: what each role commit says of keys, what this node opened, which seals proved false. `keys/read.rs`: what counts, what is due, who reads, derived keys. `keys/open.rs`: opening. `keys/act.rs`: rotations, re-seals, history entries. `keys/seeds.rs`: the actors of things, their seeds, whom the node is and signs as, who wrote a commit behind its author. `keys/lost.rs`: notes/engine-lost-access.md.
- `flows/grants.rs`, `flows/links.rs`, `flows/vouches.rs`: granting, lowering, links, vouches. `apply::validity::leaves_no_admin`: the question before a thing is left without an admin, asked for every local role commit.
- `apply/mod.rs` (`examine`), `apply/validity.rs` (`taken`): which role commits are taken. `closure/units.rs`: which key units are synced. `sync/peers.rs`: the actors this node proves, and the role a peer's give.

### Reading
- **Whom a node is, and what it can sign as, are two readings**: a node that has not got an actor's new seeds yet has lost nothing. `State::behind` goes by the grants alone, and gives what is served, kept and lost. `State::signs` is the level at which the node holds the seeds of an actor's current keys, and gives writes, rotations and words.
- **Which actor writes** (`State::writer`): the one the caller names. Else, of those that may make the whole write, the one with the best role, then the nearest to the node, then the least ID, the public last. Any but the node's own actor writes in commit form: a session of its own for each node would tell outsiders how many nodes write as it.
- **Every function that reads keys takes a side or none**, so that a blind store and a reader use the same rules.
- **A seal is opened whatever its commit's verdict**, for reading alone, and once: what it gave or failed to give is kept.
- **By a key that its author's key unit does not show**, a role commit is refused, and wanted again once that unit moves. Content by one pends (`Reason::MissingKey`), and content by a replaced key does too (`Reason::Unauthored`), but where this node would speak for it (`vouches::speaks_for`).
- **A role commit is taken or refused whole** (`could.rs`). A refused one is stored nowhere, and says which grants it lacked. One taken that waits is noted with what it says of keys, so that these are frozen.
- **The public**: that whoever may as itself writes and shows as itself (`State::writer`, `meets_as_now`); that what the public has, another node may hold, though this one acts as it (`others_may`); that no node is found as it (`names`, `dial_name`), and that it goes by another name at each peer (`name_key`), as anybody proves it.

### Writing
- **Before encrypting** under a thing, the node makes the rotation that is due (`keys::act::ready`). Where it may not, the write is refused: somebody else must act first.
- **Who lowers or revokes replaces at once** the keys of the actor of that thing that this makes due (`keys::act::replace`), after the words it owes. Everybody else waits for a complete pass, or two nodes replace the same keys.
- **Which ends it replaces** (`State::to_succeed`): those it tends (spec/actors.md §8). One of another side of a fork behind the actor is left alone, else the sides replace each other's keys without end.
- **What a succession tells is opened whole or not at all** (`seeds::open_told_of`). One that this node cannot open says nothing of who made it, so its keys are not due by that.
- **A grant writes a new entry** beside the reset of the last one, never into it: nested writes of two admins would combine.
- **The order at an input's end** (`keys::act::finish`): words first, as after the succession they would need one themselves. Then, round by round: what is sealed is opened, sets are handed over, actors' keys replaced, seals of seeds added, things' keys rotated, seals and history added.
- **Vouches** are written at each input's end (`flows/vouches.rs`; what is owed: `Perm::owed`).
  - Words against a lowering are tried on a copy of the reading first, and left out for every revoke if one would open a fork. None is said against what takes the vouch's own keys, or it would need a word itself, without end. Nor for what the node counts by its side of a fork alone, or whoever heard first would settle it for all.
  - That who wrote a commit is in is said only as that commit's author. A node that is two actors would else show outsiders that these have somebody in common.
  - What fell to a revoke just heard keeps its body and its entries for peers until this node had its say: an entry gone may not be made again while a rotation is due.
- **Own self-revokes** wait in `held_wait`, at every node of the same actor. Until one is out, the node judges and shares as if it had not left, or it could not give the revoke to anyone (spec/keys.md §12).

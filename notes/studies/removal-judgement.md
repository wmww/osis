# How to judge which grants and removals stand
> Summary: Study, not a design: judge each act by its reasons, not by its place in a walk. Whatever cannot be settled so is a loop of removals, and that is the fork. It closes the critical hole of the walk, is proved safe against removed admins for plain roles, and needs no new data.

An **act** is a grant, a removal or a leave. A removal **strikes** the acts of the one it removes that it does not name. **Proved** = argued below. **Modelled** = run in roles-model `paths/loops.rs`. **Read** = from spec or code. **Guessed** = neither.

## The outcome wanted
Written before reading what earlier variations of the walk broke on.
1. **What the remover had received stands. What nobody had falls**, whatever its date.
2. **A fallen act does nothing.** So each verdict has its reason in the final reading, never in a step on the way there.
3. **Reasons that end somewhere give one answer.** An act stands or falls by others, those by others again. Where that ends at acts nobody strikes, no date chooses.
4. **Reasons that go round give none.** A removes B, B removes C, C removes A: no signed word settles it. That is a fork, for a loop of any length, and it is shown.
5. **No loop, no fork.** Two admins removing the same one is no loop.
6. **Removed ones gain nothing**, however many work together. What they make up is struck by their own removal, so it changes nothing or closes a loop with it. A node trusting the removal reads as if it were not there.
7. **A date is a claim.** It may order acts on one grant (given, removed, given again). It may not choose between two admins.
8. **The same commits and trust read alike**, offline.

The walk breaks 2: a verdict given on the way stays when its reason has gone. All else on issues/walk-open-readings.md 4 follows from that.

## The candidate
> **An act stands if a standing grant dated before it gave its author the role, and no standing removal of that author dated after that grant strikes it. What this leaves open goes round in a loop, and that loop is a fork.**

A record grant stands from the start. An act through several things needs this of each grant on its path.

**Working it out.** Settle every act whose reasons are settled, until nothing moves. The order does not matter. Of what is left, take each loop that waits on nothing outside itself:
1. A removal that would take away its own author's role, with no other removal's help, falls. (The spec's void removal.)
2. Else the removals in it that the node trusts stand.
3. Else it is an open fork: its acts, and all that waits on them, are undecided, and the thing is pending. The user is asked which of its removals to trust.

Then go on settling.

**Three details.**
- An act dated after a removal of its author needs a grant dated after that removal, named or not.
- **A leave** strikes only its author's own later acts. A removal strikes the leaves it does not name.
- **Every removal strikes, also one of somebody already out.**

**Default side**: when a batch closes a loop, the node trusts those of the loop's removals that stood before the batch. By the proof below its reading then does not move.

**An end for everyone** comes by itself (modelled for a pair): an admin outside the loop removes one party and does not name that party's removal. That removal falls at every node, whatever it trusted. The writer's rule must leave it out. As today, the loser can date back a removal of that admin, which is a new loop.

## Why it holds
**Proved**, for full admins, leaves and paths of any length. Let W be a reading with nothing open. Add any set H of acts by removed ones: each rests on some grant such that a standing removal in W, dated after every standing grant there, does not name the act.
- **Nothing settled changes, so any change shows a fork.** Take the first act settled otherwise than in W. If it is one of H now standing, the removal that strikes it was settled as fallen before it, so was itself an earlier change. If it is an act of W, its reasons are acts of W, one of them changed earlier, or a standing act of H, also earlier. Either way there was an earlier one.
- **Trusting the removals gives back W.** Take a loop waiting on nothing outside it. If it holds an act of H, it holds the removal that strikes it, which is trusted and stands. If it holds none, it was open in W too.
- **No fork where no removal takes down another.** A loop needs a strike, as a grant only rests on earlier ones. With one striking act in it, that act takes its own ground and falls by step 1.
- **The same reading for the same commits.** Settling adds facts and never takes one back, so order is nothing. Each step takes all its loops at once.

**Modelled**: one thing; the founder lets the others in; then acts by anyone with any lists; then acts made up by the removed, at any date, naming nothing or everything. None fails.

| people | acts | made up | share of all worlds | hostile ends |
|---|---|---|---|---|
| 3 | any 2 | 2 | all | 284,000 |
| 3 | any 3 | 1 | all | 232,000 |
| 4 | any 3 | 1 | 1 in 7 | 798,000 |
| 4 | 4 that stand | 1 | 1 in 11 | 886,000 |
| 4 | 3 that stand | 2 | 1 in 2 | 23.7 million |

- On 1 in 101 of the last row's worlds today's walk fails, the critical hole among them, in 67 of 487,000 ends with no fork shown.
- Under the weaker rules the checks fail too: without step 1 one removal alone is a fork, and without trust nothing is settled.
- Hand worlds: the critical hole, the ring in three date orders, the idle write, two removals of one admin.

## What it cannot do
- **Without vouching, two removals of one admin keep only what both name.** Alice had Bob's grant of Erin and Carol had not: Erin falls, with no fork, whoever was first. Today she stays if Alice was first, and it shows as a fork. In random honest play about 1 act in 50 more falls than today (2,949 against 2,570 of some 18,560).
- **A removal falls with its author where the remover had not received it.** Carol removed Mallory, Alice removes Carol unaware: Mallory is back, and nobody is told. The same today (notes/forks.md, Hole). It is what vision says of acts nobody had, and only vouching mends it.
- **A removed admin can still make a fork** at nodes that hold no side: new ones, long offline ones, and those that got both at once. This cannot be avoided (notes/forks.md, Why no top authority).
- **One who only left** can date acts back to before the leave, until somebody removes them. The same today.

## Hardest case
**Bob dates a leave back under his remover.** Bob made Carol admin; she removes him, naming that. He then dates a leave to before it, as if he had never been able to make her one. Her removal strikes the leave, the leave strikes her grant, her grant carries her removal. That is a loop with one removal in it, so "a fork needs two removals" is untrue: it needs two removals or leaves. It is a fork at a node with no side, and settled by trust (modelled).

**The user's choice in a longer loop.** In the ring, trusting A's removal of B leaves C standing, whose removal of A stands too: A and B are out. That is what trusting one signed word means, but the question put to the user must show the outcome, not only the pair.

## Cost
- **Data**: nothing that commits do not carry today.
- **Work** (argued, not measured): with nothing open, a new act costs itself and what rests on it or is struck by it, whatever its date. The walk replays its component from the earliest key touched. A forged act of a removed admin costs its own look-up. Loops cost their own size for each one settled, which a hostile admin can drive up only with removals.
- **Fork detection is free**: what is open is the fork. Today each candidate costs a walk with it trusted (issues/walk-open-readings.md 1).

## What it would replace
- **spec/validity.md**: §1.3 to §1.6 (passes, dropped set, verdicts, the void check, settling); §5.1 (seeds, failing and void trusted writes); in §5.2 what cannot stand beside, held first and sides deciding together; §5.3 with its reach-back. Paths, lists, levels of need and §1.9 stay. So does §2, which reads the resulting timeline.
- **Code**: most of `core/perm/src/paths/walk.rs` (2,056 lines), and in `core/engine/src/sides.rs` finding and telling forks. The point queries on content stay.

**To settle before building**
- **Lower roles**: "gave the role" becomes "gave what the act needs", and a lowering strikes what needs more than it leaves. In the model, but not searched.
- **May-grant grants** apply only where the holder has no grant yet. That is a reason of the kind "something does not stand" and could make loops with no removal in them. I would drop the condition and let the later grant count (guessed).
- **A commit's parts on one thing** should be one act, standing or falling whole (guessed: it only adds reasons). Timed grants, finalizes, closes and key actors are not modelled.

## Vouching (notes/studies/removed-acts.md)
**It fits without a change to the candidate.** A vouch is one more way for an act to stand: on its voucher's path, struck by removals of the voucher that do not name both the act and the vouch. The proof covers it, as what a removed one vouches for is struck like what it does.

| rule there | under the candidate |
|---|---|
| Every removal asks after every earlier act, also of one already out (rule 5) | falls away: it is so for all |
| A leave whose grant fell still counts against a vouch from a later day | falls away: with the vouch the act stands in its own place, and the leave after it |
| The order of two removals decides nothing | no longer an aim, but so by definition |
| A removed admin's leave, or a removal that itself falls, leaves its marks: the two failing worlds | cannot happen (proved) |
| A vouch speaks only against removals dated after it, and those it names (rule 4) | stays: else a friend who had not heard brings in a forged act |
| A removal must name act and vouch (rule 3), and naming a removal but not what it names denies that act (rule 6) | stay: they are about who says what, not about judging |

**Modelled**: the search of that study under the candidate, 1,000,000 random worlds with six people and vouches (3.1 million removals, 224,000 vouches, 330,000 hostile ends): none fails, and none has a removal standing without its ground. Without vouching the same search fails only where vouching is what is missing: acts an admin had that fall, and the grant kept back (with that grant left out, no reading moves in 60,000 worlds). That a friend's naming keeps a grant (`Planted`) still fails, so rule 6 is needed; the search does not catch the controls `AnyDate` and `ActNamed`, which rest on hand worlds.

**What Tess would choose between**

| | without vouching | with it |
|---|---|---|
| Removed admins change nothing unshown | yes, but for the next line | yes |
| A grant kept back, named by a friend who is removed later, comes out and counts (issues/a-grant-kept-back-and-named-counts.md) | still open, as today | closed |
| An act that an admin had, but the remover had not, stands | no | yes |
| An act that nobody but its author and those resting on it had | falls (proved unavoidable) | falls |

## Rejected
| rule | smallest counterexample |
|---|---|
| The walk: a verdict once given stays | issues/walk-open-readings.md 4. Smallest found: C removes B; D removes C, naming that; C dates a leave back; B dates a removal of C back. C's removal of B is undone, and no fork shown (modelled) |
| Taking verdicts back while walking (notes/reference-models.md, paths 16) | a pair removing each other: each verdict undoes the other for ever. It looks for an answer where there is none; the candidate stops and calls it a fork |
| A stable set: each act out exactly if a standing one strikes it, a fork where there are several sets | the ring of three has none at all, so there would be no side to choose (argued) |
| In a loop everybody's removal stands | Mallory, removed, makes up a removal of Alice: both are out. One hostile admin removes everyone |
| In a loop nobody's removal stands | the same act undoes Mallory's removal |
| In a loop the earliest date wins | Mallory dates hers first |
| By what each writer had received, no dates at all | needs each grant to name the removals it comes after, which commits do not carry. A made-up act can claim any basis, so the same loops remain; it gains only that a wrong clock cannot misorder a grant and a removal (argued) |

## Found beside it
**Today a removed admin can put every node to asking, not only new ones** (issues/a-later-dated-removal-forks-everywhere.md).

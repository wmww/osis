# How to judge which grants and removals stand
> Summary: Study, not a design: judge each act by its reasons, not by its place in a walk. What cannot be settled so is a loop of removals, and that is the fork. One rule covers every kind of role write and most of content, closes the critical hole of the walk, and needs no new data. It lacks one thing the walk has: one of a pair cannot give way by a leave dated back.

An **act** is one grant-class part of a commit. **Proved** = argued below. **Modelled** = run in roles-model `paths/loops.rs`. **Read** = from spec or code. **Guessed** = neither.

The rule as designed is spec/validity.md §1 and §5, and roles-model `Judging::Spec`; building it: issues/replace-the-role-walk.md.

## The outcome wanted
1. **What the remover had received stands. What nobody had falls**, whatever its date.
2. **A fallen act does nothing.** Each verdict has its reason in the final reading, never in a step on the way there.
3. **Reasons that end somewhere give one answer.** Where they end at acts nobody strikes, no date chooses.
4. **Reasons that go round give none.** A removes B, B removes C, C removes A: no signed word settles it. That is a fork, for a loop of any length, and it is shown.
5. **No loop, no fork.** Two admins removing the same one is no loop.
6. **Removed ones gain nothing**, however many work together.
7. **A date is a claim.** It may order acts on one grant. It may not choose between two admins.
8. **The same commits and trust read alike**, offline.

The walk breaks 2: a verdict given on the way stays when its reason has gone. All else on issues/walk-open-readings.md 4 follows from that.

## The rule
> **An act stands if each grant it rests on was given by a standing act dated before it, and no standing act since then strikes it. What this leaves open goes round in a loop, and that loop is a fork.**

- **Strikes**: a later write on that grant that leaves less than the act needs, read at the act's date (or at the write's own, if later). Made after the act, it strikes only if it is a removal or lowering that does not name the act.
- A record grant stands from the start. An act rests on every grant of its path, the key hop among them.
- Every removal strikes, also one of somebody already out. It strikes every leave it does not name.
- A leave strikes only what is dated after it.

**Working it out.** Settle every act whose reasons are settled, in any order. Of what is left, take each loop that waits on nothing outside itself:
1. A removal that would take away its own author's role, with no other open removal's help, falls.
2. Else, of the removals in it that the node trusts, all stand if trust is at rest there (nothing new stands beside them), else the greatest set that defends itself by its own strikes.
3. If none stands so, it is an open fork: its acts, and all that waits on them, are undecided, and the thing is pending.

Then go on settling.

**Trust**: a node trusts what stands in its reading, and nothing else. What falls is trusted no more. So its default side is what it read before, and an act that would fall by that reading changes nothing. A user who chooses again in a loop trust had settled takes that trust back; an answer in an open one only adds to it, or two questions could take turns for ever (modelled). Two limits matter, and the proof fails without either:
- **What fell must be forgotten.** Bob and Carol removed each other, and a node took Bob's side. Alice then removes Bob, not naming his removal, so Carol is back. Bob dates a removal of Alice back. A node still trusting his first removal now reads both it and Alice's as standing: Carol is out, and no fork is shown (modelled).
- **Trust is in what a write takes, not in what it gives**, nor in the rest of its commit. Alice removes Carol and makes Dave an admin in one commit. Dave removes Alice, taking his own ground, so his removal falls. Carol, out, dates a grant of Dave back, which is another ground while the loop is open. If trust in Alice's commit held up her grant of Dave, his removal would then stand on the very grant it strikes, and Alice is out, unshown (modelled; the same with a grant until a day, which both gives and ends).

"Removal" here means whatever takes: a removal, a lowering, an end, a leave, a close. A user may be asked about any of them.

## Why it holds
**Proved**, for acts of every kind below. Let W be a reading with nothing open, and trust what stands in it. Add any acts H that would each fall by W.
- **Nothing settled changes, so any change shows a fork.** Take the first act settled otherwise than in W. Its reasons are acts of W, one of them changed earlier, or a standing act of H, also earlier. So there was an earlier one.
- **Trusting what stood gives back W.** A loop holding an act of H holds what strikes it in W, which is trusted. A loop that W settled by trust is still inside one loop, so all its trusted removals are settled together, as before. No trusted removal fell in W, so none returns. A removal that fell in W by step 1 stood on a grant it strikes, and no trust holds that grant up.
- **No fork where no removal takes down another.** A loop needs a strike, as a grant only rests on earlier ones. With one strike in it, that one takes its own ground.
- **The same reading for the same commits and trust.** Settling only adds facts. Loops that wait on nothing outside themselves do not touch each other, so their order is nothing.

**Later batches.** Let the node trust what stood in W, made up acts H that this trust takes down, and a batch N. Let X be the reading of all but H, with no fork open, and H falling by it too. The reading with H is X, or has a fork open, where each loop is settled by reasons or by a set that defends itself. **Proved:**
- **Trusted removals that stood together do not take each other down.** So a set of them that defends itself takes down no trusted one, two such sets make one, there is a greatest, and one that fails beside more fails beside fewer: leaving out several at once loses none.
- **Such a set needs nothing of H.** Its own strikes alone defend it, and what trust takes down gives it no ground. Without H fewer strike, so it defends itself there too, and reasons never take down what defends itself. So all of it stands in X.
- What follows from it by reasons agrees with X, as X with H fallen is a full reading that holds it. What H still blocks stays open, and is shown.

**Only modelled**: that the other half of step 2, trust at rest, keeps this. It is needed after a choice, as in a ring what a user chose stands against another that stands. There a made-up act can later take that choice down: Carol removed Alice, Alice removed Carol and Bob, Bob removed Carol, and the user chose Bob's. Carol makes up a second removal of Alice, and Alice removes Carol again. Bob's removal then falls, and without what Carol made up it does not. Who is in is the same here. 1 dense world in 11,000 ends so, 1 in 460,000 with a made-up act standing; none does where no user chose.

This covers removed ones because whatever they make up falls by W. It says nothing of acts by somebody who only left, or by an admin still in.

**How far a removed admin can go.** At a node that holds a side: nowhere. At one that holds none (new, long offline, or given both at once) they can open a fork, as today (notes/forks.md, Why no top authority). One answer ends all that this removed one can make up, so the questions are at most as many as the removals they contest (argued).

**Modelled**, none failing:

| search | size |
|---|---|
| every small world of full admins and leaves, 3 or 4 people, at nodes that heard it in any order and chose either way; then 1 or 2 acts made up by the removed | 4.3 million ends; 14,877 worlds whole, larger families sampled |
| random worlds of every kind of write below, over an account, a thing it has a role on and another; then up to 6 acts that would fall | 700,000 worlds, 8.2 million ends |
| the search of notes/studies/removed-acts.md, with vouching | 100,000 worlds |
| two nodes with one history, one of them given made-up acts, compared after every later batch until a user is asked (`loops/tests/later.rs`): every kind of write | 1 million worlds, 2.1 million made-up acts |
| the same for admins, grants, removals and lists alone, by a small program not kept | 30 million worlds |

The searches find what they should: today's walk, trust that settles nothing, trust kept in what fell, and one removal shown as a fork all fail. The whole-commit hole above was found by the second search, 2 worlds in 600,000. So a rare hole may be left.

## Every kind of role write
Each modelled by a hand world with a control (`loops/tests/features.rs`) and in the random search.

| feature | needs of its own |
|---|---|
| Roles below admin, lowerings, the may-grant flag | nothing: an act needs a role, or a role with the flag |
| `until` | nothing: read at the act's date, an end leaves nothing from its day on. Ends are then removals like any, and can be a side of a fork |
| Key actors, a key's own leave, several devices of an account | nothing. Two devices removing each other fork the account, not the things it has roles on |
| Paths through several things, record grants, descents | nothing |
| Several parts in one commit | nothing: each is judged alone. That a commit's parts on a thing fall together (spec/validity.md §1.4) goes. A list still names a commit whole |
| Links, a single-use link used twice | nothing: the later use falls to the earlier one's leave, until the sharer's removal names the one it had |
| Finalize | less: it strikes nothing and no act rests on it, so it only tells keys that a grant ended. Its conditions no longer decide any role |
| **May-grant grants** | **a clause today**: they apply only where the actor has no grant. It can make no fork (proved: whatever strikes others needs admin, which no flag gives). I would drop it, see below |
| **Leaves** | **a clause**: a removal strikes a leave it does not name, even where it leaves more than the leave does. Without it Bob, lowered to write, dates a leave back and undoes a grant the lowering named |
| **Closes** | **a clause**: a close strikes every later act through the closed thing, on whatever grant, also one given after it. Letting a later grant count again would do without the last part, and would make un-making reversible |
| **Makings** | **a clause**: a thing's grants count from a making that could have applied, which need not stand. If it had to stand, removing the admin who made an account an actor would take every role of that account (modelled). A making is checked before judging, as a signature is |

**If the may-grant condition goes**, a grant gives the most of what its standing writes give. Users would see:
- Who may add somebody at write may also raise a reader to write, and give again to somebody an admin lowered. Today they can do so only after a full removal.
- Two who add Dave at once both count, so he stays when one of them is removed.
- Such a grant never takes anything from somebody who holds more.

## What users lose against today
- **Two removals of one admin keep only what both name**, without vouching. Alice had Bob's grant of Erin and Carol had not: Erin falls, with no fork, whoever was first. In random honest play 7,236 of 46,384 acts fall, against 6,289 today: 1 in 49 more (modelled). It is the same for content, where an addendum mends it.
- **One of a pair can no longer give way for everyone.** Bob and Carol remove each other. Today Bob dates a leave to before his removal, and Carol is in at every node, with nothing to choose (modelled). Here Carol's removal strikes that leave, the leave strikes Bob's removal, and it stays a loop. He can grant Carol again and then leave: every node on a side then reads Carol in and Bob out, but one with no side still asks. vision/forks.md (Harm scope) promises that either may settle it across the network. An admin outside the pair still can.
- **A removal falls with its author where the remover had not received it.** Carol removed Mallory, Alice removes Carol unaware: Mallory is back, and nobody is told. The same today; only vouching mends it.

**Honest histories that read as they should** (modelled): an admin removed and granted again, twice; a leave and a return; two admins who hand the role to and fro. An act dated between a leave and the return does not count.

**What the user is asked.** Every loop is people who cut each other off, so it is a fork as vision/forks.md means it. But a loop can hold many removals, and choosing one settles others: in the ring, trusting A's removal of B leaves C's removal of A standing, so A and B are out. So show who would be in and out by each choice, and group the choices by person.

## Content
The same sentence judges content, needing write (spec/validity.md §2). It reads which acts stand, not an order in which they were applied. Compared in the random search with §2.1 read over the resulting timeline (581,000 deltas): 38 differ because a second removal of somebody already out now asks too, 1,668 the other way, because the search lets lists name content dated after them (so in the few read by hand).

Three clauses stay content's own:
- **Addenda**: a writer's word against a removal. With vouching both would be one rule.
- **A path granted again** revives what is dated after its first point. A later removal that names such content must then answer the earlier one too (§2.1). Both clauses go if a new grant revived nothing.
- **Snapshots** are content that no addendum speaks for, and an own cover stands with the removal that names it (read, not modelled).

**At an open fork** the thing is pending, so nobody reads content. A blind store needs only what may stand on some side: what is not settled as fallen. That is one reading, in place of one for each choice of sides (modelled: it encloses the reading of a side). It can hold a little more than the sides do.

## Keeping it current
**State**: each act's verdict, the acts on each grant and through each grant in date order, each removal's list as a set, and the loops settled so far. When an act arrives:
1. **Look it up** against what stands: per grant of its path, the latest standing giver before it, then the removals after that. If it falls, stop: by the proof nothing else moves.
2. **Else open** what now hangs on it: acts whose verdict it changes or leaves unsure, on from those, and any settled loop they touch.
3. **Settle those alone**, by the rule.

**Modelled** on one thing with admins and leaves (`loops/tests/live.rs`): after each of up to 16 acts in 400,000 random worlds the kept state is the rule read afresh under the trust it is left with. With 10,000 role changes held, one more costs:

| one more act | acts opened | reads |
|---|---|---|
| a grant | 1 | 2 |
| a removal naming all 12 acts of the one it removes | 1 | its list |
| a second removal of the same one, naming nothing: 1,036 fall | 1,037 | 4,479 |
| a removed admin's removal of the founder, dated back or on | 0 | 2 |
| an admin still in removes the founder, naming only their own ground: 7,706 fall | 10,005 | 64,925 |
| a grant after that | 1 | 4 |

- So cost follows what changes. The worst is an admin in good standing who takes everything down: one pass over it, 20 ms unoptimised.
- An act on a grant with k later removals looks up k lists. Only admins can add those.
- A settled loop costs its own size when touched. Only admins in good standing can make it large.
- The walk replays its component from the earliest key touched, and once more for each fork candidate (read).

## What it would replace
Sizes are rough, by reading.

| | goes | comes |
|---|---|---|
| spec/validity.md | §1.3 to §1.6 (passes, dropped set, verdicts, the void check, settling), §5.1 to §5.3 (seeds, failing and void trusted writes, what cannot stand beside, held first, sides deciding together, reach-back): 2,100 of 6,150 words. In §1.4 also that parts fall together; in §2.1 cuts read "as restored" | the rule, its three clauses, trust, open forks: 450 words |
| spec/permissions.md §2.3 | the conditions of a finalize; the may-grant condition, if dropped | |
| `core/perm` `paths/walk.rs` | seeds, rounds, passes, verdicts, `keeps`: 1,250 of 2,056 lines. Compiling commits, components and names stay in part | 500 lines: look up, open, settle |
| `core/perm` `paths/mod.rs` | fork candidates and trial switches: 250 of 841 lines | 50 |
| `core/engine` `sides.rs` | held first, telling, one walk per choice of sides: 300 of 851 lines | 80 |

Paths, lists, needs, what could have applied (§1.9), evidence and the writer's rule for lists stay. Most of core/perm's hand worlds on verdicts and seeds go with the walk. Fork detection is free, as what is open is the fork, which makes issues/walk-open-readings.md 1 needless.

## Vouching (notes/studies/removed-acts.md)
**It fits without a change to the rule.** A vouch is one more way for an act to stand: on its voucher's path, struck by removals of the voucher that do not name both the act and the vouch. What a removed one vouches for falls like what it does.

| rule there | here |
|---|---|
| Every removal asks after every earlier act (rule 5); the order of two removals decides nothing | so by definition |
| A leave whose grant fell still counts against a vouch from a later day | falls away: with the vouch the act stands in its own place, and the leave after it |
| A removed admin's leave, or a removal that itself falls, leaves its marks: the two failing worlds | cannot happen |
| A vouch speaks only against removals dated after it, and those it names (rule 4) | stays |
| A removal must name act and vouch (rule 3), and naming a removal but not what it names denies that act (rule 6) | stay |

Without vouching, the search of that study fails only where vouching is what is missing: acts an admin had that fall, and a grant kept back and named by a friend (issues/a-grant-kept-back-and-named-counts.md), which stays open as today.

## Rejected
| rule | smallest counterexample |
|---|---|
| Every trusted removal of a loop stands, whatever strikes it | Carol removed Bob, Dave removed Frank. Bob makes up a removal of Alice. Erin removes Dave: with Bob's act it is all one loop, and Dave's removal goes on standing (modelled; 14 dense worlds in 1,000) |
| The same only where none defends itself | six removals in a ring, two of them trusted: each falls by what the other lets stand, so both would stand by force (argued; 3 in 1,000) |
| A set may be defended by what it lets stand, untrusted acts too | a made-up act then holds up a trusted removal (modelled) |
| Trust kept in what is undecided | reading again after a choice reads otherwise (modelled) |
| The walk: a verdict once given stays | C removes B; D removes C, naming that; C dates a leave back; B dates a removal of C back. C's removal of B is undone, and no fork shown (modelled) |
| A removal also falls to its own author's leave, so that one of a pair can give way | three forms tried, each failing the small worlds: a removed one's second leave brings back what the first had taken, unshown (modelled) |
| A leave stands also where its grant gave nothing | a ring settled by trust: the leave takes one removal out and a trusted one falls, unshown (modelled) |
| A commit's parts on a thing stand or fall together; trust in a removal holds up what its write gives | Trust, above |
| Taking verdicts back while walking (notes/reference-models.md, paths 16) | a pair removing each other: each verdict undoes the other for ever |
| A stable set: each act out exactly if a standing one strikes it | the ring of three has none, so there is no side to choose |
| In a loop everybody's removal stands, or nobody's, or the earliest | Mallory, removed, makes up a removal of Alice: both are out; or hers undoes the one of Mallory; or Mallory dates hers first |
| By what each writer had received, no dates at all | needs each grant to name the removals it comes after, which commits do not carry, and a made-up act can claim any basis (argued) |

## Not checked
- Keeping state current for paths, flags, ends, closes and content: the same three steps, but not run.
- Vouching together with flags, ends, closes and keys.

## For Tess
- May a pair's own way to give way (vision/forks.md, Harm scope) shrink to nodes on a side?
- May the may-grant condition go?

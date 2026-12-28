# How to judge which grants and revokes stand
> Summary: The reasons behind spec/validity.md §1 and §5: judge each act by its reasons, not by its place in a walk; what cannot be settled so is a loop of revokes, and that is the fork. What was wanted, why it holds, what each kind of role write needs, what users lose, what was rejected.

An **act** is one grant-class part of a commit. **Proved** = argued below. **Modelled** = run in roles-model `paths/loops.rs`. Built as notes/perm-paths.md.

## The outcome wanted
1. **What the revoker had received stands. What nobody had falls**, whatever its date.
2. **A fallen act does nothing.** Each verdict has its reason in the final reading, never in a step on the way there. (A walk that gives each act its verdict as it passes breaks this, and two revoked admins could take out a third, unshown.)
3. **Reasons that end somewhere give one answer.** Where they end at acts nobody strikes, no date chooses.
4. **Reasons that go round give none.** A revokes B, B revokes C, C revokes A: no signed word settles it. That is a fork, for a loop of any length, and it is shown.
5. **No loop, no fork.** Two admins revoking the same one is no loop.
6. **Revoked ones gain nothing**, however many work together.
7. **A date is a claim.** It may order acts on one grant. It may not choose between two admins.
8. **The same commits and trust read alike**, offline.

## The rule
> **An act stands if each grant it rests on was given by a standing act dated before it, and no standing act since then strikes it. What this leaves open goes round in a loop, and that loop is a fork.**

Of what is left open, take each loop that waits on nothing outside itself: a revoke that would take away its own author's role, with no other open revoke's help, falls; else, of the revokes the node trusts, all stand if trust is at rest there, or the greatest set that defends itself by its own strikes; else it is an open fork.

**Trust**: a node trusts what stands in its reading, and nothing else. Two limits matter, and the proof fails without either:
- **What fell must be forgotten.** Bob and Carol revoked each other, and a node took Bob's side. Alice then revokes Bob, not naming his revoke, so Carol is back. Bob dates a revoke of Alice back. A node still trusting his first revoke now reads both it and Alice's as standing: Carol is out, and no fork is shown (modelled).
- **Trust is in what a write takes, not in what it gives**, nor in the rest of its commit. Alice revokes Carol and makes Dave an admin in one commit. Dave revokes Alice, taking his own ground, so his revoke falls. Carol, out, dates a grant of Dave back. If trust in Alice's commit held up her grant of Dave, his revoke would then stand on the very grant it strikes, and Alice is out, unshown (modelled).

## Why it holds
**Proved.** Let W be a reading with nothing open, and trust what stands in it. Add any acts H that would each fall by W.
- **Nothing settled changes, so any change shows a fork.** Take the first act settled otherwise than in W. Its reasons are acts of W, one of them changed earlier, or a standing act of H, also earlier. So there was an earlier one.
- **Trusting what stood gives back W.** A loop holding an act of H holds what strikes it in W, which is trusted. A loop that W settled by trust is still inside one loop, so all its trusted revokes are settled together, as before. No trusted revoke fell in W, so none returns. A revoke that fell in W by step 1 stood on a grant it strikes, and no trust holds that grant up.
- **No fork where no revoke takes down another.** A loop needs a strike, as a grant only rests on earlier ones. With one strike in it, that one takes its own ground.
- **The same reading for the same commits and trust.** Settling only adds facts. Loops that wait on nothing outside themselves do not touch each other, so their order is nothing.

**Later batches.** Let the node trust what stood in W, made up acts H that this trust takes down, and a batch N. Let X be the reading of all but H, with no fork open, and H falling by it too. The reading with H is X, or has a fork open. **Proved:**
- **Trusted revokes that stood together do not take each other down.** So a set of them that defends itself takes down no trusted one, two such sets make one, and there is a greatest.
- **Such a set needs nothing of H.** Its own strikes alone defend it, and what trust takes down gives it no ground. Without H fewer strike, so it defends itself there too. So all of it stands in X.
- What follows from it by reasons agrees with X. What H still blocks stays open, and is shown.

**Only modelled**: that trust at rest keeps this after a user's choice, as in a loop what a user chose stands against another that stands. There a made-up act can later take that choice down: 1 dense world in 11,000 reads otherwise, 1 in 460,000 with a made-up act standing; none does where no user chose.

This covers revoked ones because whatever they make up falls by W. It says nothing of acts by somebody who only left, or by an admin still in.

**How far a revoked admin can go.** At a node that holds a side: nowhere. At one that holds none (new, long offline, or given both at once) they can open a fork. One answer ends all that this revoked one can make up (argued).

**Searches**, none failing: every small world of 3 or 4 admins with 1 or 2 acts made up by the revoked (4.3 million ends); 700,000 random worlds of every kind of write below; 1 million worlds of two nodes with one history, one of them given made-up acts, compared after every later batch until a user is asked. They do find what they should: the walk, trust kept in what fell, a commit's parts trusted together (2 worlds in 600,000, so a rare hole may be left).

## Every kind of role write
Each modelled by a hand world with a control (`loops/tests/features.rs`) and in the random search. Roles below admin, lowerings, key actors, paths through several things, record grants, several parts in one commit and links need nothing of their own. These need a clause:
- **May-grant grants** apply only where the actor has no grant. Dropping that would let who may add somebody at write also raise a reader to write, and give again to somebody an admin lowered.
- **Leaves**: a revoke strikes a leave it does not name, even where it leaves more than the leave does. Without it Bob, lowered to write, dates a leave back and undoes a grant the lowering named.
- **Closes**: a close strikes every later act through the closed thing, on whatever grant, also one given after it.
- **Makings**: a thing's grants count from a making that could have applied, which need not stand. If it had to, revoking the admin who made an account an actor would take every role of that account.

**Content** is judged by the same sentence, needing write. Three clauses stay its own: addenda, a path granted again, snapshots.

## What users lose
- **Two revokes of one admin keep only what both name**, without vouching. Alice had Bob's grant of Erin and Carol had not: Erin falls, with no fork, whoever was first.
- **One of a pair can no longer give way for everyone** by a leave dated back: Carol's revoke strikes that leave, the leave strikes Bob's revoke, and it stays a loop. vision/forks.md (Harm scope) promises it. Brought back by notes/studies/vouching.md.
- **A revoke falls with its author where the revoker had not received it.** Carol revoked Mallory, Alice revokes Carol unaware: Mallory is back, and nobody is told.

**What the user is asked.** A loop can hold many revokes, and choosing one settles others: in the loop of three, trusting A's revoke of B leaves C's revoke of A standing, so A and B are out. So show who would be in and out by each choice, and show the choices by person.

## Rejected
| rule | smallest counterexample |
|---|---|
| Every trusted revoke of a loop stands, whatever strikes it | Carol revoked Bob, Dave revoked Frank. Bob makes up a revoke of Alice. Erin revokes Dave: with Bob's act it is all one loop, and Dave's revoke goes on standing (modelled) |
| The same only where none defends itself | six revokes in a loop, two of them trusted: each falls by what the other lets stand, so both would stand by force |
| A set may be defended by what it lets stand, untrusted acts too | a made-up act then holds up a trusted revoke (modelled) |
| Trust kept in what is undecided | reading again after a choice reads otherwise (modelled) |
| The walk: a verdict once given stays | C revokes B; D revokes C, naming that; C dates a leave back; B dates a revoke of C back. C's revoke of B is undone, and no fork shown (modelled) |
| A revoke also falls to its own author's leave, so that one of a pair can give way | three forms tried, each failing the small worlds: a revoked one's second leave brings back what the first had taken, unshown (modelled) |
| A leave stands also where its grant gave nothing | a loop settled by trust: the leave takes one revoke out and a trusted one falls, unshown (modelled) |
| Taking verdicts back while walking | a pair revoking each other: each verdict undoes the other for ever |
| A stable set: each act out exactly if a standing one strikes it | the loop of three has none, so there is no side to choose |
| In a loop everybody's revoke stands, or nobody's, or the earliest | Mallory, revoked, makes up a revoke of Alice: both are out; or hers undoes the one of Mallory; or Mallory dates hers first |
| By what each writer had received, no dates at all | needs each grant to name the revokes it comes after, and a made-up act can claim any basis (argued) |

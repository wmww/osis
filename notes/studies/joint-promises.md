# Which promises conflict
> Summary: Study, not a design: the four combinations of promises that cannot all hold, with the argument for each, and what each weakening saves.

**Short answer.** Four combinations cannot all hold. Three are settled already (forks, deletion, marks left by deletion). The fourth is reading at once versus never reading on an ended role: osis reads at once.

**Proved** = a short argument (Arguments, below). **Checked** = run on a model.

## The promises

| promise | from |
|---|---|
| No coordinator; offline for any time; everything completes alone | vision |
| Same commits read alike (per side, in a fork) | vision |
| Admins are equal and can revoke each other | vision |
| A revoked party has no power and reads no new content, once the revoke (and its rotation) is known | you; vision is silent |
| Its earlier writes count only if the revoke's list names them or, for plain content, a party still holding the role vouches | you |
| Roles and reading reach through things | vision |
| Revoked is never held, except until a node has seen the revoke | you |
| Deletion is prompt and permanent | vision |
| Blind stores keep and serve without reading | vision; that they *judge* is agents' |
| Readers see the grants that give a role, no others | agents; waits on you |
| Work in proportion to change | you; vision asks for scaling |

## What cannot all hold

**1. Equal admins + no coordinator + a revoke is final + everyone can read. Proved.** Alice revokes Mallory; Mallory signs a revoke of Alice with an earlier date. Swap who is honest and the commits are the same, so a newcomer getting both must wait or may choose wrong. Sides and the pending state are the price. Ranking admins does not escape it: one admin handing over can still sign two histories.

**2. Reading at once + never reading, even briefly, on a role that has ended. Proved and checked.** Carol's new phone joins her account and receives only a document's record, which gives the account a role. Perhaps that role ended and the phone hasn't been told. If it reads, it may be wrong; if it waits for a peer, it can't read offline. osis reads at once, and waits for a pass only before it forgets.

**3. Prompt deletion + a revoke undoes what the revoked party did. Proved.** Bob's node deletes on Mallory's request, then learns she was revoked first. If his was the last copy, it is gone. Vision accepts this.

**4. Deleted stays deleted + offline for any time + no trace kept. Proved.** A phone returns with an old message. A node that forgot the deletion can't tell it from a new one. Something must be remembered, though perhaps one entry per author rather than one per deletion.

## Which weakenings are worth it

| change | saves |
|---|---|
| Allow a brief read before the revoke is seen | **Most**; taken |
| Let witnesses vouch for deletes | Little code, but fixes a real loss |
| Grants promise: "gives *or gave* a role" | Almost nothing, but the strict wording can't be met while readers verify old writes themselves |
| Reads on until the actor's rotation arrives | Left-out records and re-keys; taken (notes/keys.md, Sealing to actors) |
| Rank admins | Less than it looks: handovers still fork |

**Only expensive, not impossible:** revoke lists, one sealed key per actor per rotation, and hiding later role changes from a revoked party. **No conflict found** between blind stores and the rest; their leaks come from how delivery works.

## Arguments
View: what a node holds, with its own receipt order. Two runs with one view at a node get one answer there.

**A1 Fork.** Promises: admins equal; no coordinator; a revoke R by an honest admin, once held, leaves its target nothing its list omits; a reader with a role reads. Run 1: A honestly writes r1 = revoke B, list without r2; B, hostile, signs r2 = revoke A, list without r1, stamp of its choice. Run 2: B honestly writes r2; A, hostile, signs r1. Commits are equal, since stamps and lists are the choice of whoever signs. Node C takes both in one batch: run 1 demands B out, run 2 demands A out. So C errs or waits. Convergence is not a premise: giving it up (sides) helps only nodes that have an order, and a hostile party can pick the order by delivering first. Each premise is needed: an irremovable top admin, a consensus order, or waiting (pending) each revokes the conflict. One admin handing over twice is the same argument with equality replaced by transfer (notes/rank-design.md, Why not).

**A2 Read at once vs never on an ended role.** N reads M; T's record names M admin. Run 1: nothing else exists. Run 2: the record grant was lowered, the lowering has not reached N. N holds the record alone in both, its source then goes away. "Completes with no other node online" demands a read in run 1; `Bound` (NeverHeld.tla: N never reads on a role its sources had ended before it joined) forbids it in run 2. notes/principles.md (Revoked is never held) has no such demand: it excepts a node that has not yet seen the revoke.

**A3 Deletion.** A node V holds the only copy of x and takes purge p by B. Run 1: p stands. Run 2: a revoke of B not listing p exists and arrives later. Same view at p's arrival. Prompt deletion drops x; run 2 then needs x. The same argument covers a node dropping a thing on its own revoke when that revoke later falls. Vision concedes it (Deletion).

**A4 No trace.** Run 1: V held x, deleted it, kept nothing. Run 2: V never saw x. A long-offline honest node brings x. Same view; "stays deleted" and "a write counts" differ. So V's state must differ. The lower bound is one distinction, not one per deletion: a per-source context compresses honest contiguous counters. That it is safe against hostile sources once bodies are dropped is doubtful (notes/revoking.md, List encoding).

**A5 Vouching for admin revokes.** X revokes admin N (r1); B received it; H revokes X listing nothing (rH). Wanted: N out, so B vouches (v). Other world: N honestly revokes B (r2); a hostile party with X's and B's keys backdates r1 and v. In the first world N, hostile, can sign r2. Both worlds hold {r1, rH, v, r2} and want opposite answers. From notes/revoking.md (Nothing vouches for a role write); checked against its text, hand world roles-model `a_removal_the_remover_did_not_hold_is_undone`.
Below admin the target cannot contest the witness. Writes on grants never given admin cannot change who is admin: admin paths use only admin hops, and a lowering puts in question only parts resting on its own hop. So two layers (admins by lists alone, then the rest with admin witnesses) need no fixpoint. Argued, not modelled; may-grant, multi-part commits (which fall together) and timed grants are unexamined.

**A6 Cover window.** V snapshots a body carrying X's write w, then goes away. Run 1: V received w before revoke R. Run 2: w is backdated and V received it after R was made but before R reached V. Same snapshot bytes, opposite wishes. A snapshot stating receipt times separates the runs for an honest V, so this is a price, not an impossibility. A lying V can write w's content itself.

**A7 Grants.** A once held a role on T and lost it; a kept write w on T was made by S through A. A newcomer must tell w from a write by F falsely naming a path through A. With own verification and evidence in the clear, it learns whether S was on A's grants, which now gives no role on T. "Gives or gave" allows it. Relative to evidence in the clear: a proof hiding who acted was not studied. 

**A8 Writer not told.** A writer that has not received a revoke has the view of one where no revoke exists, and must be able to write offline. So "no new content" can only bind a node that knows, as spec/keys.md says.

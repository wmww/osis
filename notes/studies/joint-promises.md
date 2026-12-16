# Which promises conflict
> Summary: Study, not a design: the four combinations of promises that cannot all hold, what the removal-list rule leaves open (rings of three), what each weakening saves.

**Short answer.** Four combinations cannot all hold. Three are settled already (forks, deletion, marks left by deletion). The fourth is reading at once versus never reading on an ended role: osis reads at once.

**Proved** = a short argument. **Checked** = run on a model at a stated size. **Guess** = neither. Details: appendix.md, beside this file.

## The promises

| promise | from |
|---|---|
| No coordinator; offline for any time; everything completes alone | vision |
| Same commits read alike (per side, in a fork) | vision |
| Admins are equal and can remove each other | vision |
| A removed party has no power and reads no new content, once the removal (and its rotation) is known | you; vision is silent |
| Its earlier writes count only if the removal's list names them or, for plain content, a party still holding the role vouches | you |
| Roles and reading reach through things | vision |
| Removed is never held, except until a node has seen the removal | you |
| Deletion is prompt and permanent | vision |
| Blind stores keep and serve without reading | vision; that they *judge* is agents' |
| Readers see the rosters that give a role, no others | agents; waits on you |
| Work in proportion to change | you; vision asks for scaling |

## What cannot all hold

**1. Equal admins + no coordinator + a removal is final + everyone can read. Proved.** Alice removes Mallory; Mallory signs a removal of Alice with an earlier date. Swap who is honest and the commits are the same, so a newcomer getting both must wait or may choose wrong. Sides and the pending state are the price. Ranking admins does not escape it: one admin handing over can still sign two histories.

**2. Reading at once + never reading, even briefly, on a role that has ended. Proved and checked.** Carol's new phone joins her account and receives only a document's record, which gives the account a role. Perhaps that role ended and the phone hasn't been told. If it reads, it may be wrong; if it waits for a peer, it can't read offline. osis reads at once, and waits for a pass only before it forgets.

**3. Prompt deletion + a removal undoes what the removed party did. Proved.** Bob's node deletes on Mallory's request, then learns she was removed first. If his was the last copy, it is gone. Vision accepts this.

**4. Deleted stays deleted + offline for any time + no trace kept. Proved.** A phone returns with an old message. A node that forgot the deletion can't tell it from a new one. Something must be remembered, though perhaps one entry per author rather than one per deletion.

## What the list rule leaves open

**Is the mutual removal the only undecided case? No.** I checked every set of up to 3 removals among 3 admins and up to 4 among 4:
- **Rings of three.** Alice removes Mallory, Mallory removes Carol, and Carol, not having heard, removes Alice. No outcome satisfies the list rule. The dates decide, and **no fork is shown** (all 12 such worlds with 3 admins). In one order Mallory is the only one of the three left. This is a smallest case of something the notes already accept as rare. I would at least show it.
- **Two removals of the same admin with different lists.** Carol knew Alice had removed Mallory and Dave did not; both remove Alice. If Dave's is dated first, Mallory is back, and no fork is shown.

**Must role changes and deletes go without vouching?**
- *Removals of admins:* yes, proved. The party being vouched against can sign a removal of the witness.
- *Deletes:* no. A fix is already modelled (issues/addenda-gaps.md). Today, if Alice's laptop deletes a message and is then removed by someone who hadn't heard, the message can return.
- *Grants and removals below admin:* probably not (guess). An admin who lies when vouching gains only what it could do itself. The cost today: Alice's laptop removes Mallory as a reader, Bob sees it, Dave removes the laptop unaware, and Mallory reads again with nobody told.

**Who can still let a removed party in?**
- *Someone colluding:* only content they could write themselves, shown under the removed party's name.
- *Someone who hasn't heard:* if Bob compacts Mallory's late write before hearing, it stays for good. Either each snapshot says when its contents were received, or Bob's node replaces its snapshot once it hears, which helps only if Bob comes back (issues/snapshot-keeps-late-removed-write.md). Until Bob hears, he also seals new content where Mallory can read it. No design avoids that.

## Which weakenings are worth it

| change | saves |
|---|---|
| Allow a brief read before the removal is seen | **Most**; taken |
| Let witnesses vouch for deletes | Little code, but fixes a real loss |
| Roster promise: "gives *or gave* a role" | Almost nothing, but the strict wording can't be met while readers verify old writes themselves |
| Reads on until the actor's rotation arrives | Left-out records and re-keys; taken (notes/keys.md, Sealing to actors) |
| Rank admins | Less than it looks: handovers still fork |

**Only expensive, not impossible:** removal lists, one box per holder per rotation, and hiding later role changes from a removed party. **No conflict found** between blind stores and the rest; their leaks come from how delivery works.

## Open
- What choosing a side would mean in a ring of three.

# Detail

All paths below are under /tmp/claude-1003/s/092525769461/scratchpad/joint-properties/ unless they start with a repo directory. Throwaway tests: branch `joint-properties` (worktree /home/ai/osis/.worktrees/wt3, commit d29c967644), local only.

## A. Arguments
View: what a node holds, with its own receipt order. Two runs with one view at a node get one answer there.

**A1 Fork.** Promises: admins equal; no coordinator; a removal R by an honest admin, once held, leaves its target nothing its list omits; a reader with a role reads. Run 1: A honestly writes r1 = remove B, list without r2; B, hostile, signs r2 = remove A, list without r1, stamp of its choice. Run 2: B honestly writes r2; A, hostile, signs r1. Commits are equal, since stamps and lists are the choice of whoever signs. Node C takes both in one batch: run 1 demands B out, run 2 demands A out. So C errs or waits. Convergence is not a premise: giving it up (sides) helps only nodes that have an order, and a hostile party can pick the order by delivering first. Each premise is needed: an irremovable top admin, a consensus order, or waiting (pending) each removes the conflict. One admin handing over twice is the same argument with equality replaced by transfer (notes/rank-design.md, Why not).

**A2 Read at once vs never on an ended role.** N reads M; T's record names M admin. Run 1: nothing else exists. Run 2: the record grant was lowered, the lowering has not reached N. N holds the record alone in both, its source then goes away. "Completes with no other node online" demands a read in run 1; `Bound` (NeverHeld.tla: N never reads on a role its sources had ended before it joined) forbids it in run 2. notes/principles.md (Removed is never held) has no such demand: it excepts a node that has not yet seen the removal.

**A3 Deletion.** A node V holds the only copy of x and takes purge p by B. Run 1: p stands. Run 2: a removal of B not listing p exists and arrives later. Same view at p's arrival. Prompt deletion drops x; run 2 then needs x. The same argument covers a node dropping a thing on its own removal when that removal later falls. Vision concedes it (Deletion).

**A4 No trace.** Run 1: V held x, deleted it, kept nothing. Run 2: V never saw x. A long-offline honest node brings x. Same view; "stays deleted" and "a write counts" differ. So V's state must differ. The lower bound is one distinction, not one per deletion: a per-source context compresses honest contiguous counters. That it is safe against hostile sources once bodies are dropped is doubtful (notes/removal.md, Frontier encoding).

**A5 Vouching for admin removals.** X removes admin N (r1); B received it; H removes X listing nothing (rH). Wanted: N out, so B vouches (v). Other world: N honestly removes B (r2); a hostile party with X's and B's keys backdates r1 and v. In the first world N, hostile, can sign r2. Both worlds hold {r1, rH, v, r2} and want opposite answers. From notes/removal.md (Nothing vouches for a role write); checked against its text, hand world roles-model `a_removal_the_remover_did_not_hold_is_undone`.
Below admin the target cannot contest the witness. Writes on grants never given admin cannot change who is admin: admin paths use only admin hops, and a lowering puts in question only parts resting on its own hop. So two layers (admins by lists alone, then the rest with admin witnesses) need no fixpoint. Argued, not modelled; may-grant, multi-part commits (which fall together) and timed grants are unexamined.

**A6 Cover window.** V snapshots a body carrying X's write w, then goes away. Run 1: V received w before removal R. Run 2: w is backdated and V received it after R was made but before R reached V. Same snapshot bytes, opposite wishes. A snapshot stating receipt times separates the runs for an honest V, so this is a price, not an impossibility. A lying V can write w's content itself.

**A7 Roster.** A once held a role on T and lost it; a kept write w on T was made by S through A. A newcomer must tell w from a write by F falsely naming a path through A. With own verification and evidence in the clear, it learns whether S was on A's roster, which now gives no role on T. "Gives or gave" allows it. Relative to evidence in the clear: a proof hiding the member was not studied. 

**A8 Writer not told.** A writer that has not received a removal has the view of one where no removal exists, and must be able to write offline. So "no new content" can only bind a node that knows, as spec/keys.md says.

## B. Removals among admins (test paths::tests::jp_rings, jp_cases, roles-model)
Every ordered set of up to 3 distinct removals among 3 equal admins and up to 4 among 4, every stamp order, every list of earlier removals by the target that does not unmake its author. "Cuts": r cuts r' when r's target wrote r' and r does not name it. A reading fits the list rule when a removal applies exactly where no applied removal cuts it. No cuts ring: one fitting reading. An even ring alone: two. An odd ring alone: none (each would have to differ from the next).

| shape | result |
|---|---|
| 3 admins, mutual pair deciding | 78 worlds, fork shown in all |
| 3 admins, ring of three | 12 worlds, no fitting reading, fork shown in none |
| 4 admins, 3 removals, ring of three | 48 worlds, same |
| 4 admins, 4 removals, ring, no pair, no fitting reading | 1,152 worlds, fork shown in none |
| ring of four (two readings, no pair) | 144 worlds, fork shown in all |
| 4 admins, mutual pairs, two readings, not shown | 96 worlds, not studied (both readings may leave the same admins) |

By hand (jp_cases, four admins): ring in stamp order Alice, Mallory, Carol leaves Mallory and Dave; Mallory, Alice, Carol leaves Mallory, Carol, Dave; Carol, Alice, Mallory leaves Alice, Dave. Two removals of Alice: Carol's (listing Alice's removal of Mallory) first leaves Carol, Dave, and Dave's removal shows as a fork; Dave's first leaves Mallory, Carol, Dave with no fork.
The class is known: notes/reference-models.md, paths 34 to 36 (idle writes decide forks, accepted). New here: the ring as its cause, the smallest size, and that no reading fits. The walk judges a removal of someone already out as taking nothing, so in some worlds with two removals of one party the abstract reading and the walk differ by design; such rows are not counted as faults. Nodes were judged with an empty trust set; receipt-order defaults were not enumerated.

## E. Weakenings checked against the notes
- Read on until the actor's next rotation: taken (notes/keys.md, Sealing to actors).
- Rank: notes/rank-design.md. No sides between ranks, but the drops, `keeps` and passes stay, equal ranks cannot remove each other, and self-equivocation remains.
- Purge vouching: issues/addenda-gaps.md item 1; modelled there, not rerun here.
- Removal lists: a hash root would make a removal constant in size and move a proof to every kept write (notes/removal.md, Rejected encodings). Expensive, not impossible.

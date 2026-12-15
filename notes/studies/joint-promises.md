# Which promises conflict
> Summary: Study, not a design: the four combinations of promises that cannot all hold, what the removal-list rule leaves open (rings of three), mutual holders, what each weakening saves.

**Short answer.** Four combinations cannot all hold. Three are settled already (forks, deletion, marks left by deletion). The fourth, reading at once versus never reading on an ended role, is what forces the part of *Removed is never held* that failed to build. *Removed is never held* does not need that part as you worded it. I found no conflict behind mutual holders: reading can work both ways, at a cost in boxes.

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

**2. Reading at once + never reading, even briefly, on a role that has ended. Proved and checked.** Carol's new phone joins her account and receives only a document's record, which gives the account a role. Perhaps that role ended and the phone hasn't been told. If it reads, it may be wrong; if it waits for a peer, it can't read offline. This is the important one (next section).

**3. Prompt deletion + a removal undoes what the removed party did. Proved.** Bob's node deletes on Mallory's request, then learns she was removed first. If his was the last copy, it is gone. Vision accepts this.

**4. Deleted stays deleted + offline for any time + no trace kept. Proved.** A phone returns with an old message. A node that forgot the deletion can't tell it from a new one. Something must be remembered, though perhaps one entry per author rather than one per deletion.

## Why the never-held build failed

Your hypothesis is partly right. The traced failures sit where the model stopped: reading through a holder that is itself undecided, a link join that uses its role at once, and a wait for peers that are away. The rule itself is not contradictory. About 17 tests still fail untraced, so I can't say the same of those.

The common cause is one step: *take no secret until a pass has judged the roster*. The model demanded it through a property stricter than yours, "never reads on an ended role, even briefly". Your wording allows that until the node has seen the removal.

**Alternative:** a node takes and loses secrets at once, from what it holds, and waits for the pass only before *forgetting* the leftovers. In the existing model, with that one property dropped, every other property holds, including no endless loop and the same end state as a node never granted (5 entries; looping checked at 4).

- **What you would notice:** Carol's phone might briefly show the document as it was before her account lost it. It gets nothing written after the rotation, and a modified phone could do this under either rule.
- **What it saves:** the gated first read, and with it special handling in links, stranded reports and waiting for away peers. That is most of what the paused branch adds.
- **What stays:** the check that every role entry opens, forgetting at the end of a pass, and serving a stub only up to the holder's end.
- **Not shown:** that it builds. The model has one thing and one holder. You chose the wait when it looked like the only way to stop the loop, so this is yours to reopen.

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

## Mutual holders

X holds read on Y, and Y holds read on X.
- **Judging is fine.** Refusing to name a thing twice loses no role (argued).
- **Reading works one way only. Confirmed in the engine.** With X's grant first, Bob on X reads both; Carol on Y reads only Y. Swap the grants and it swaps. With write grants too, Carol cannot write X. So "a role reaches through things" is broken here, and notes/promises.md lists it as holding.
- **A design that works both ways.** Things that read each other never box each other. Each boxes everyone outside the group who reads any of them, and a departure from one counts as a departure from all. The usual objection, that a thing must not look inside its holders, falls away: whoever rotates X already reads Y.

**Checked** in a small model, read role only: in nine set-ups (a departure from either side, two at once, a ring of three, a group joined from below or above, a second admin, a join, a split), everyone with a role reads both ways and a removed party reads nothing new. In a tenth, where the two grants are made at the same time as a removal, it leaks in the same way as today's rule: a granter who hasn't heard of the removal lets the party in.

- **Cost:** two teams of 100 sharing both ways means about 200 boxes per rotation instead of about 100, for each thing, and a departure rotates every thing in the group.
- **Saves:** the order of grants for keys, keyless grants, tainted keysets, and the refused keyless writer. It adds group membership and departures named across things, so expect a fair trade, not a big cut.

## Which weakenings are worth it

| change | saves |
|---|---|
| Allow a brief read before the removal is seen | **Most**: the gate that stalled the build |
| Let witnesses vouch for deletes | Little code, but fixes a real loss |
| Roster promise: "gives *or gave* a role" | Almost nothing, but the strict wording can't be met while readers verify old writes themselves |
| Reads on until the holder's rotation arrives | Left-out records and re-keys; you have already declined it |
| Rank admins | Less than it looks: handovers still fork |

**Only expensive, not impossible:** removal lists, one box per holder per rotation, and hiding later role changes from a removed party. **No conflict found** between blind stores and the rest; their leaks come from how delivery works.

## Open
- Whether the alternative survives several things, holders of holders and links. Extend the model before building.
- Whether a blind store can serve a stub only up to a holder's end.
- The mutual-holder design with mixed roles, forks and grants without history.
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

**A7 Roster.** A once held a role on T and lost it; a kept write w on T was made by S through A. A newcomer must tell w from a write by F falsely naming a path through A. With own verification and evidence in the clear, it learns whether S was on A's roster, which now gives no role on T. "Gives or gave" allows it. Relative to evidence in the clear: a proof hiding the member was not studied. The other faces of issues/roster-shown-past-promise.md are not forced by this.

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

## C. Never held, taking at once (tla/NeverHeldE.tla)
Copy of core/test/tla/keys/NeverHeld.tla with rule `eager`: N's secrets are what its role over the entries it opens gives, at any moment, gain or loss; at a pass end it is judged as `fix` (All: every entry opens, every epoch reached) and, giving nothing, N trims its entries to what it is served without reading-only secrets and stops proving with those until a new entry. No whole forget. Narrow coverage, copies, ProveRO.

| cfg | setting | result | distinct states |
|---|---|---|---|
| E4 | 4 entries, 12 steps, first read within 0 passes | QSecrets QHeld QOpens Old Latency Live pass | 1,776,782 |
| E4_lag | `Lag` settled, 22 steps | pass | 4,988,329 |
| E4_naive | `Lag` naive (pass ends heard out alone), 22 steps | pass | 5,177,191 |
| E5 | 5 entries, no Live | pass | 11,982,325 |
| E4_bound | `Bound` | fails, as meant | 5,527 |
| E4_noall | 5 entries, without All | fails QSecrets (as NHC_fix_noall) | 7,238,470 |
| E4_noro | without ProveRO, no Live | pass | 767,808 |

`Old`: every read secret held is of an epoch no later than one at which some role of N stood. A first version trimmed by the secrets held before the judgement and failed Live; the trim must use those left after it. `NoLoop` counts whole forgets, which `eager` never makes: looping is checked by Live, at 4 entries only.
The model has one thing, one holder H taken as readable, no away peers, links, forks or invalid boxes. E4_naive suggests the pass need not wait for the open exchange under this rule: 4 entries only.

**Against the failed build** (issues/removed-holds-what-never-held-lacks.md). Traced causes outside the model: a box to a holder itself undecided; `redeem` and `redeemable` using a role at once; the wait for away peers (NHC_timeout); Stranded while undecided. Each comes from gating the take, so should not arise under `eager`: inferred, not built. Needed still: forgetting at the pass end, the reach check, claims and derivation proving for reading only, per-entry stub service, and an answer for invalid boxes (seal rows). The untraced failures were not looked into.

## D. Mutual holders
**Engine** (role_paths::mutual_holders_who_reads_what; output mutual.log). Accounts Bob on X, Carol on Y, each holding both things by strongs. X's grant on Y first, read: Bob reads X and Y; Carol reads Y, and on X has `role_on` None, no read epoch, class Stub, write `NotHeld`. Grants swapped: mirrored. Write grants: Bob writes both; Carol on X `NotHeld`. The public grant call does not tell the granter the grant is keyless as far as the code read here shows (`flows/grants.rs` computes it); not checked at the API.
**Paths** (paths.py): best role along any walk equals best along paths naming nothing twice: all 3-thing grant graphs and 200,000 random 5-thing ones. Dropping a loop drops grants from a minimum, so it holds for any size at one point in time; fewer hops also means fewer cuts. Not run against osis-perm.

**Candidate `comp`** (cycles.py). At role r, a group is the things reaching each other by grants at r or above. An epoch of r of X is boxed to every holder of r outside the group on any of its things, never to a group member, and names the departures from every thing in the group. Why it can look inside: a node that may rotate r of X holds at least r on X, and X holds r on each group member, so it opens their rosters.

| set-up | today | comp |
|---|---|---|
| mutual, departure from X or from Y | one way unread | both read, no leak |
| a departure from each side at once | one way unread | both read, no leak |
| group below another thing; another thing below the group | one way unread | both read, no leak |
| ring of three; a joiner | one way unread | both read, no leak |
| a split | no leak, all read (no ring is left at the end) | no leak, all read |
| second admin of Y | leak, one way unread | both read, no leak |
| both grants and a removal at once, 8 epochs | leak, one way unread | same leak, both read |

The second-admin leak under `today` is this model's, not osis's: y leaves X out, and v, not told, re-seals it at an old keyset. osis stops that with left-out records, which are not modelled.
Control `edge` (members box each other, no rule) leaks with two departures at once. The shared leak: y grants X on Y at X's old keyset, not knowing x removed d. Runs in the last row hit the epoch bound (557,003 times for comp), so settling there is not shown. Not modelled: other roles, derived epochs, names not arrived, reader boxes, floors, forks, stores, left-out records, rotators through holders.
**Would go:** tenure order and key access (spec/keys.md §2), taint (§5), blocking by a box past key access (§11), their left-out causes (§12), issues/keyless-writer-refused-while-blocked.md. **Would come:** groups per role, names and coverage over group members, boxes to holders with no grant on the thing, one rotation per member when a group forms or splits.

## E. Weakenings checked against the notes
- Read on until the holder's knowing rotation: notes/keys.md (What forces the key machinery) says it removes left-out records, the re-key and most of blocked through holders, and keeps names, covers, carried lowerings and key access. notes/priorities.md lists it under Not to build.
- Rank: notes/rank-design.md. No sides between ranks, but the drops, `keeps` and passes stay, equal ranks cannot remove each other, and self-equivocation remains.
- Purge vouching: issues/addenda-gaps.md item 1; modelled there, not rerun here.
- Removal lists: a hash root would make a removal constant in size and move a proof to every kept write (notes/removal.md, Rejected encodings). Expensive, not impossible.

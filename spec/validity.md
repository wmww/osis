# Validity
> Summary: How a node judges which held parts are valid: the walk over grant-class parts and lowerings' lists, content along its stated path (cuts, addenda, re-grant, snapshots), the evidence of a commit, invalid deltas and what a node keeps; forks apart in §5.

**Principle:** validity is a function of the held commits: the walk orders grant writes, and a lowering's list keeps what it names.

## Properties
- **Determined**: which parts a node judges valid is a function of the commits it holds and its trust set (§5.1), whatever order they came in. Nodes holding the same commits under the same trust set judge alike.
- **Stated path**: a part is judged along the path its commit states for its thing (spec/permissions.md §1.4); judging needs no key.
- **A lowering keeps what it names**: of what rested on a lowered hop before the lowering and needs more than the lowering leaves it, what stays valid is what its list names (§1.7), plain content another writer had received by its `ts` (§2.3), what a valid snapshot carries (§2.6), and what a re-grant restores (§2.5). Every node judges the rest invalid.
- **A side is local**: a node's side in a fork changes nothing outside what the forked thing reaches (§5).
- **No lowering unmakes itself**: a lowering whose list keeps what would take its own authority is void at every node.

## 1. The walk
The walk orders every held grant-class part, applies each where its path allows it, and lets a lowering drop the earlier parts resting on its hop that its list does not name.

### 1.1 Terms
- **Grant-class parts**: grant writes (spec/permissions.md §2) and closing parts (spec/permissions.md §1.5 Close). The walk is one computation over every thing's grant-class parts. Every other role part (`secrets.0`, `keys.0`) is judged as content (§2), by the role it needs (spec/keys.md §1).
- A grant write is **on** the grant (actor, target) it writes: its **hop**.
- A value **gives** at a `ts` its role, or none where its `until` is at or before that `ts`. It **lets grant** what it gives where that is admin or the value carries the may-grant flag, else nothing (spec/permissions.md §2.3 Path's may-grant).
- **Rests on**: a grant-class part rests on each grant of its stated path, the key hop first (spec/permissions.md §1.4); a self-removal also on the hop it lowers.
- **Lowering**: a grant write in a commit with a list, no self-removal (spec/permissions.md §2.3), whose value gives below admin at its own `ts`: no grant, a role below admin, or an `until` at or before its `ts`.
- **Grant as restored**, of hop h at a point of a pass: what h gives and lets grant there, each raised to the highest that the values h took in the pass since the last explicit write on it give and let grant (that write's value and the may-grant grants' since), each read with its `until` disregarded. A self-removal or a finalize leaves it as it was. A record grant (spec/permissions.md §1.3) that no explicit write in the pass has set is admin in both.
- A write **takes h down** where what its value gives or lets grant at its `ts` is below what h as restored gives or lets grant; it **would raise** h where either is above.
- A lowering's **list** (§1.7) **names** a part whose commit's ID is in it. Nothing else speaks for a grant-class part a list does not name.

### 1.2 Order
Every held grant-class part, over every thing, is ordered by (`ts`, thing signed as, commit ID); its position is its **key**.
- Within one commit: first its parts on no hop of a path it states, then those on such a hop: its key hop (a key actor lowering its own grant), or a grant of the path it states for any thing it writes, with that thing as the path's last member (a self-removal of the path's last thing, the record grant a descent ends with).
- Within each group: by thing (tid, bytewise); on one thing its grant writes to things and the public by tid, then those to key actors by ID, bytewise, then its closing part.

### 1.3 Passes
The walk is a run of passes, each taking the parts in key order and skipping the drop set D.
- Each pass starts before every part, with each thing's record grant in force and no other hop set.
- D and the **verdict** (applied or void) of each lowering judged carry from pass to pass; nothing else does. D starts as the trust set gives it (§5.1 Seeds; empty for an empty trust set).
- A commit's parts take effect one at a time, each judged with the earlier ones in effect.
- A part whose members name a thing twice, or whose marks are invalid (spec/permissions.md §1.4 Direct mark), applies nowhere.
- Any other part, a lowering with no verdict or a void one, **applies** at its point where, each hop read as it gives at the part's `ts`:
  - never, where it would apply as explicit, take the grant as restored down and is no lowering (§1.1);
  - **by admin**: every grant of its path, the key hop included, gives admin. A grant write that is no self-removal and no finalize then applies as **explicit**; a self-removal applies where it lowers (spec/permissions.md §2.3 Self-removal); a closing part closes its thing;
  - **as a may-grant grant**: a grant write that does not apply by admin, where spec/permissions.md §2.3 May-grant grant holds;
  - **as a finalize**: where spec/permissions.md §2.3 Finalize holds.
- A lowering with verdict **applied** applies as an explicit write, whatever its path gives, where it would not raise h as restored in this pass; where it would, only where every grant of its path, the key hop included, gives admin. It is judged no more and puts nothing in question.

### 1.4 Judging a lowering
A lowering L of hop h with no applied verdict that applies by admin in a pass and takes h down is judged there.
- L **puts in question** every held grant-class part of another commit, ordered before L, that rests on h, is not in D, and either is a self-removal of h or has a need at h that the hop as restored met and L's value at L's `ts` does not.
- A part's **need** at h is what it applied by in this pass: admin by admin, for a may-grant grant its role as what h lets grant, write for a finalize. A part the pass has not applied needs the least it could apply by: a may-grant grant's need for a grant write adding a grant (no self-removal or finalize, its value giving a role at its `ts`), write for a finalize, admin for any other.
- A self-removal's need at the grant it lowers is that the grant give more than its value leaves the actor: a higher role, or more that it lets grant (a value with an `until` leaves nothing). It decides only where the self-removal applies (spec/permissions.md §2.3): whatever it needs, L puts it in question, so only L's list keeps one ordered before L, and a leave L does not name undoes nothing L keeps.
- L's **drops**: the parts it puts in question that its list does not name, each with every other grant-class part on the same thing of the same commit that is not in D (a commit's grant-class parts on a thing fall together).
- L is **void** iff `keeps(L)` fails (§1.5): its drops would take its authority. A void lowering does not apply and drops nothing.
- Otherwise its verdict is **applied**: L applies and its drops join D at once. Where it has any, the pass ends once L's commit has taken effect, and the next pass replays the parts before the earliest drop unchanged.
- A lowering that applies without taking h down, applies as a may-grant grant, or does not apply gets no verdict there and puts nothing in question; a later pass that applies it by admin, taking h down, judges it, and judges a void one again. An applied verdict holds for the rest of the walk.
- An `until` passing, a self-removal, a finalize or a close puts nothing in question. The next explicit write on that hop is judged with its list against the hop as restored.

### 1.5 Keeps
`keeps(W)`, for the lowering L being judged or a part W the pass applied before L, holds iff every hop e that W rests on by its path keeps admin for W. Of the parts the pass applied on e ordered before W, latest first:
- pass over L's drops and each drop made in this pass by an earlier part of L's commit;
- a self-removal is passed over where its value gives admin at W's `ts`; one giving less decides that e does not keep admin;
- a part that is no lowering and no self-removal (a grant, a finalize) for which `keeps` fails is passed over;
- the first one left decides: e keeps admin iff its value gives admin at W's `ts`. With none left, e keeps admin iff it is a record grant.

Each step reads only parts ordered before the one it checks, in the pass as it stood at L; nothing is walked again.

### 1.6 The timeline
- **Settling**: a pass that adds nothing to D ends the walk: the **settled walk**. Nothing is ever undropped. D and the verdicts hold within one walk only.
- The **role timeline** is the settled walk. Every rule that reads whether a grant-class part applies, or the roles at a point, reads it. The roster is its final state.

### 1.7 List
A role commit with lowerings made as explicit writes carries one list for all of them: the commits resting on any hop they lower that its writer's node A had received as of the commit's `ts` T, as commit IDs, never counters. Below, R is such a lowering and h its hop.
- A commit **rests on h** when a part of it does: content, purge requests, addenda and snapshots among them. For a key hop (k, S): every commit k signed as S.
- A commit is listed whether A still holds its body, dropped it or compacted it. A received commit with a `Split` entry A cannot open (spec/wire.md §4) is listed.
- Left out: the commits with grant-class parts the list leaves out (§1.8), and those the bound leaves out (below).
- A commit making no such lowering carries no list (the writer's rule: a receiver checks only that a list sits on a role commit, spec/commits.md §4 Header faults). A commit with a list makes such lowerings alone, as any write in it that gives below admin is read as one: a grant or raise goes in a commit of its own (the writer's rule).
- Nothing is exempt and nothing is read as absent: besides R's own commit, R's list alone decides which parts resting on h before R are kept, whatever R's own path rests on.
- **Received**: A decrypted the commit's header and verified its signature, whether or not it holds, applies or stores its deltas; relaying is not receiving. A commit forgotten at A (spec/history.md §12 Forgetting) is not received, nor an ephemeral commit A restarted since receiving or forgot (spec/sync-compaction.md §2); other ephemeral commits are listed as durable ones (spec/commits.md §2).
- The list MUST NOT hold a commit A had not received as of T.
- **Own cover**: a commit A no longer holds cannot be listed. Before R, for each aspect where a live write of such a commit stands in A's state only through a cover (its commit forgotten at A, or never received there), A writes a snapshot of the aspect from its whole state, marked as its **own cover** (spec/wire.md §4 field 12, bit 0) and stamped before R, and R's list names it. An aspect A may not snapshot gets none. Only the node that wrote an own cover drops a held body as covered under it (spec/history.md §5 Covered), whether or not R is held.
- **Bound**: where the list would pass `MAX_LIST_BYTES`, A leaves out as few as fit: first the plain content commits (§2.3) it received last, which its own addenda name instead (§2.4); then the purge-request commits it received last, each then purging nothing. A list over the bound without them is refused, so a lowering whose commits with grant-class parts alone pass the bound cannot be written.
- A list above `CHUNK_THRESHOLD` is a chunked large value referenced by link (spec/commits.md §1). It is part of R's commit: every copy of R carries it whole.

### 1.8 The list
Every node reads a list as written; what it names is its writer's choice, which no reader checks.
- A writer names the commits it received resting on a lowered hop, but none whose grant-class parts would, in its own walk, void its lowering or end its own authority sooner (the procedure: notes/write-path.md, L3).
- A lowering is stamped at once with what its writer had received. A client that wants to keep more MAY first sync, for as long as it chooses, the units of the things the lowered hop gave write on.

### 1.9 What could have applied
A part of a role commit **could have applied** where some held grant write once gave its author enough, whatever became of that grant since. Whatever a node reads as applied, in any pass and on any side, could have applied at every node holding as much.
- A part whose members or marks are invalid (§1.3) could not. Any other could where each grant of its stated path, the key hop included, is a record grant or has a held grant write on it, ordered before the part, that could itself have applied and whose value alone, its `until` disregarded, meets the part's need.
- **Need** is the least the part could apply by (§1.4): for a grant write adding a grant, that the hop let grant its role, or give admin; write for a finalize; admin for any other grant-class part. A part that is not grant-class needs the role it is judged by as content (spec/keys.md §1), a `created.0` part write.
- A self-removal needs besides that the grant it lowers is a record grant, or has such a write whose value gives and lets grant no less than the self-removal's own.
- No list, lowering, close, clock or side is read, nor whether a grant stands already: holding more only adds to what could have applied.

## 2. Content
A delta is valid where every hop of its stated path gave the role it needs at its point and every later cut of that path answers it, or where the path is granted again.

### 2.1 Cuts and answers
- **Position**: content is judged at the start of its commit's `ts`: after every grant-class part at an earlier `ts` and before every one at that `ts`, whatever things they are signed as. That position is its **key** when compared with grant-class parts' keys.
- **Content**: a delta on thing N whose commit states path P for N, needing role r (write; admin for an admin-only aspect, §2.2), is judged along P's **hops**: P's grants, the key hop first.
- A delta whose members name a thing twice, or whose marks are invalid (spec/permissions.md §1.4 Direct mark), is invalid. Any other is valid iff it is upheld, or P is re-granted for r (§2.5).
- A **cut** of P below r is a lowering the timeline applies as an explicit write on a hop e of P, whose value gives below r at its `ts` and which takes e from r or above as restored (§1.1).
- The delta is **upheld** where, for each hop e of P, every cut of e below r ordered after the delta answers it, and either e gives at least r just before the delta's key (each `until` judged at the delta's `ts`), or the last part the timeline applies on e before that key is a cut answering the delta and e's value just before that cut gives at least r at the delta's `ts`.
- A cut **answers** a delta where its list names the delta's commit, whatever their order, a counting addendum vouches for the delta against the cut (§2.3), or a later cut of the same hop answers it and e gave at least r with no `until` just before that later cut (it took down a re-grant).
- A delta is valid as if the cuts answering it had not cut it, every other cut of its path still refusing it. No list gives a role the path never gave.

### 2.2 Admin-only aspects
- A delta of an **admin-only** aspect (AK marker `^`, spec/data-model.md §2) is judged by §2.1 with admin in place of write: its path giving admin on N, cuts below admin, addenda whose path gives admin (§2.3). Every node judges it so from the AK alone, on an ephemeral part and a snapshot's delta too.
- A writer that does not hold admin on N MUST NOT write one.
- A `retention^.0` delta (spec/history.md §3 The setting) is judged as an admin-only delta; no other delta's validity depends on it.

### 2.3 Addenda
An addendum vouches, against a cut, for plain content its writer had received.
- An **addendum** is an entry of `addenda.0` on N (spec/data-model.md §9) that its delta creates (each entry of a delta creating several is one, spec/crdt.md §5.6 `put_new`; a write into an entry it did not create says nothing), keyed by a removal's commit ID and holding a list of commit IDs. An addendum written by a role commit is no addendum.
- **Plain content**: a delta of a commit that is no snapshot and carries no purge request, on an aspect that is neither role-class nor `addenda.0`.
- An addendum A, its commit signed as W, keyed by commit R, **vouches for** a delta on N stated along path P **against** R when all hold:
  - R (any of its parts) is a cut of P below the role the delta needs, ordered after the delta's commit and before A, and A lists the delta's commit;
  - every hop of the path A states for N gives write just before A's key, and admin where the delta needs admin;
  - the delta's commit is not signed as W;
  - the delta is plain content;
  - A is valid by §2.1-§2.2 (it is no plain content, so no addendum vouches for it).
- An addendum's list counts while its body is held. Without its body (dropped, purged) it is still a write at its key, listing nothing; its body is fetched again once it is valid.
- A cut answers for every commit its list names, and an addendum answers its removal for the commits ordered before that removal, however many removals and re-grants follow; a later cut of the path needs its own answer.
- Nothing checks when W received what it lists.
- Addenda are kept as role commits are (fixed retention, spec/history.md §2) and never compacted.

### 2.4 Writing addenda
A node writes addenda unasked, for what it had received before a cut that the cut's list left out.
- For each cut R of a hop h applied in its view, taking h below write or below admin, and each thing N in its node closure (spec/sync-set.md §2 Writing), a **candidate** is a commit not made by the node with a plain-content delta on N (§2.3) stated along a path with hop h, ordered before R, received in R's **window** (by R's `ts`, and at an earlier millisecond than the node received R, both by its wall clock; Received, §1.7), and not named by R's list.
- Whenever its current view shows a candidate that an addendum it wrote now would vouch for and that no counting addendum of its own vouches for, the node writes one addendum on N keyed by R's commit, listing every candidate, whether or not it would vouch for it now.
- It writes them whatever brought the candidate into view: applying R, holding the role again, a switched side. A node that cannot write on N yet writes once it can.
- One addendum per thing. R's writer writes them too, for what its list left out (§1.7 Bound).

### 2.5 Re-grant
- A path P is **re-granted** for r when every hop of P gives at least r in the timeline's final state, every grant with an `until` counted as removed, and every hop has a first point. Each delta stated along P needing r and ordered after P's **first point** is then valid again, those in the gap and those a cut's list left out included. Grant-class parts in the gap stay dropped.
- P's first point is the latest of its hops' first points. A hop's first point is the key of the first part the settled walk applies setting it at r or above (its role read with its `until` disregarded); a record grant's is the start.

### 2.6 Snapshots
- A snapshot S's delta of an aspect is judged as a delta of that aspect along S's stated path (§2.1), at S's key, needing the strictest role a write it could carry needs: admin for admin-only aspects, else write. `created.0` is always valid.
- **Own cover**: S marked as an own cover (§1.7) is also valid when every hop of its path gave the role S needs just before S's key, and a lowering R the timeline applies as an explicit write (whatever it takes from its hop at the reading node), signed as the thing S is signed as and ordered at or after S, has a list naming S's commit. It then stands while R applies, whatever cuts its path later.
- A valid S vouches for every write it carries: no carried write is judged along its own commit's path. An invalid S gives nothing: its body joins nothing and covers nothing (spec/history.md §5).
- **A write's own commit** is the one holding it on that aspect: for a session-form write, the commit whose range holds its dot; for a commit-form one (source `Commit(C)`), C.
- **Copies**: a valid snapshot speaks for current state alone. A list (a lowering's or an addendum's) naming a snapshot names the commits it carries, for the deltas of the snapshot's thing and aspect it carries copies of: those with a write it holds, judged as live writes are (spec/history.md §1). A snapshot never carries a role commit, so no list names one through a snapshot; a snapshot the node does not hold names nothing.
- Its writes join like any write (spec/crdt.md §4.1), wherever held, also where the receiver holds the write's own delta: a copy differing from the delta is never compared with it, and copies join by the copy order. A node attributes a write's author and time only to a commit it holds and verified.
- **A snapshot that turns invalid, or whose body drops**, gives nothing and vouches no more: the state is the join of the bodies held (spec/crdt.md §4.6).
  - Each body of that aspect dropped as covered (spec/history.md §5, spec/sync-compaction.md §1) whose covers (the held valid snapshots that covered it when it dropped) none carries any more counts as never received from then on (spec/history.md §10 Never received) and joins as a late part (spec/commits.md §4) when it arrives again. A coverer carries it if it is held with its body and valid and has lost no copy to a strip since it covered it (spec/history.md §8 Effect), or dropped as covered under covers one of which carries it; a forgotten one (spec/history.md §12) as the covers it dropped under do.
- **A cover is its writer's edit**: a cut of its path whose list does not name it makes it invalid (no addendum vouches for a snapshot, §2.3), and the live writes only it carried are lost wherever no node still holds their bodies; a re-grant brings them back only from a node holding them (spec/history.md §10 Invalid deltas).

### 2.7 Ephemeral parts
- A part of an ephemeral commit (spec/commits.md §2) is judged as the durable part of its kind, at the commit's key, along its stated path, needing the aspect's role: a session-form part as content, a snapshot part as a snapshot's delta.
- Lists and addenda name ephemeral commits as durable ones. An ephemeral snapshot vouches, turns invalid and leaves the bodies it covered never received as a durable one does (§2.6).

## 3. Evidence of a commit
A commit's evidence is what a node needs to judge its paths: the grant writes and records they rest on, a function of what the node holds now.
- **Evidence of a commit** for a thing T it writes, at a node: the least set of what the node holds containing
  - every grant write on the commit's key hop, on each grant of the path it states for T (a descent's record grants included) and on the grant a finalize of it ends, whose `until` it is judged by: every kind, whatever its validity or order, each whole (its list inside it), each with the other grant writes of its commit on the same thing;
  - every closing part of the actor of each grant above, each with the other grant-class parts of its commit on that thing;
  - the creation records of the thing signed as, of every member of that path and of T, and those up their record chains (record blobs, spec/wire.md §3; never a copy of the minting commit);
  - and closed: the evidence of each grant-class part in the set, for the thing it writes, along the path its own commit states.
- **Of a signature**: a stamp and a delete (spec/sync-store.md §4) each state a path, and the evidence of each is that of a commit stating it.
- Nothing else: no `keys.0` or `secrets.0` part, and no grant of a path the commit does not state.
- A commit whose evidence has not arrived is pending (spec/commits.md §4 Unjudgeable).
- **Where it is**: every thing of a path but the last is an actor, or was. So a node judging T holds the evidence in T's roster and in the permissions units T reaches (spec/sync-judgement.md §2), and a node that does not hold an actor reads its timeline from its permissions unit as one that holds it does.
- A key actor's public keys come with the grant or record that names it, so the evidence of a commit holds what its signature is checked with.
- A node keeps another thing's records and grant writes only as that thing's permissions unit, while it syncs it, and as certificates under a kept unit (spec/sync-judgement.md §2 Inside a kept unit).

## 4. Invalid deltas
An invalid delta influences nothing; a node keeps of invalid content only what the valid needs, and every role commit whole (What gives).
- A delta's writes count while it is valid. A delta that becomes invalid is un-merged (spec/crdt.md §4.6); the held valid snapshots' copies of its writes stay, as the snapshots' writes with the payload they carry (a copy of a deleted text element's creation without its char never gives the char).
- Every read is a function of the valid writes held: an invalid delta influences nothing, a sequence's order included (an element it created does not exist for ordering, spec/crdt.md §6.1), so holding its body or not changes no read.
- A record carrying no `ts` (a tombstone) carries no write.
- One dot names one write: two commits of one session with overlapping ranges on one aspect are both invalid (spec/commits.md §4).
- A signal's deltas join no state, so a validity change on one changes only which of them count (spec/history.md §7 Signals).
- **What gives**: of grant writes, the least set holding those some pass applies of a walk a node's reading reads (the settled walk, §1.3, §1.6; each walk redone before it and each with the other failing writes untrusted, §5.1 Seeds) and the contested writes of other sides (§5.2 Another side's writes), closed under what it holds names:
  - on a thing T, a role commit that a giving one reaches by what it names (spec/commits.md §2 Basis, Held beside), one whose `keys.0` or `secrets.0` part is valid and not spent, and one that records a tip (spec/keys.md §9).
- Every other role commit gives nothing. A node holds every role commit it took (spec/sync-store.md §3) whole, whatever it gives (spec/history.md §12 Kept); a reader logs a role commit only where it gives (spec/sync-judgement.md §3 may-hold), so what a reader logs carries what its giving writes name.

## 5. Forks
A fork is two lowerings each cutting the other off, neither author having seen the other. Nothing signed orders them, so each node reads by its own **trust set**: roles come from the walk with the trust set (§5.1), which keys are current from what that reading finds valid (§5.4), and nothing below the walk feeds back into it. Sides are never merged and no side is picked for everyone: each node reports its forks (§5.3) and its user may choose a side (§5.2).

### 5.1 Trust set
- A **contested lowering** is a held lowering carrying a list, of a hop whose actor is not the thing it is signed as (a key actor never is).
- **Trust set**: the contested lowerings a node records as trusted (§5.2), an input of its walk. It is the node's own: kept across restarts, carried by nothing on the wire, and shared with no other node, one of the same account included.
- **Seeds** of a trusted write R on hop h: each held grant-class part of another commit, ordered before R, that rests on h, that R's list does not name, that is no self-removal of h, and whose least need at h (§1.4) R's value at R's `ts` does not meet; each with every other held grant-class part on the same thing of its commit ordered before R.
- D (§1.4) starts, before the first pass, at the seeds of every trusted write. A trusted write the settled walk does not apply **fails**: its seeds then also take each held self-removal of its hop ordered before it that its list does not name, with its commit's other parts on that thing, and the walk is redone. Of the writes still failing, each that the walk does not apply with the other failing ones untrusted is **void**; where none is, every one is. Void writes lose their seeds and the walk is redone from scratch, which writes fail read again, until none fails.

### 5.2 Sides
- A **fork** is a contested lowering R and a held seed of R (§5.1, read as if R were trusted). Here and in §5.3–5.4 R's seeds are those, never the self-removals a failing R takes nor their commits' other parts. A lowering **cannot stand beside** R when R's seeds take it, its seeds take R, or it is ordered before R and lowers a hop R rests on.
- **The counter-removal is a side**: a contested lowering that R's seeds take is the side, in R's fork, of the actor R lowers, not a fork of its own: R not trusted lets it apply as the walk orders it.
- **Recorded side**: per fork, keyed by R's commit and the actor R lowers, a node records R trusted, not trusted, or nothing. Recording R trusted drops the side recorded for every lowering that cannot stand beside R. A recorded side stays until the user chooses again or the node no longer holds R.
- A **batch** is what a node takes in handling one input (a message received, a call, a timer). The rules below read the node's reading before and after a batch, never partway through one; neither `ts`, IDs nor arrival order within one batch orders anything.
- **Its own**: a node records trusted each contested lowering it makes that its walk does not apply as a may-grant grant, and not trusted each R one of whose seeds it made. Its own are the commits it made, not those its key signed: one reaching it from outside is another party's.
- **Held first**: where a batch brings another party's commit that is a seed of a lowering R held before the batch, the reading before the batch applied R other than as a may-grant grant, and neither R nor any lowering that cannot stand beside R has a recorded side, the node records R trusted. Seeds are read over what it holds after the batch.
- **No order, no side**: where the node held a seed of R before R, or took both in one batch, it records nothing.
- **A side is an answer**: a choice of the node's user records the side it names. A choice moves the trust set, an input of every judgement letting a part in (spec/commits.md §4 Judged again): the node reads as one holding what it holds under the new trust set, and fetches what is now valid and missing like anything newly valid.
- **Sides decide together**: the recorded sides trusting an R a seed of which is held, not yet reported, are judged together after every batch and choice, over everything the node holds under its trust set. While trusting none of them would change the node's reading, each whose trust alone, beside the rest of the trust set without them, changes that reading decides, or every one of them where none does. A side also decides where choosing a counter-removal of its R (trusted, every trusted lowering that cannot stand beside it dropped) would change the reading. The node reports each side that decides, once, keyed as its fork. No side is judged against the others still trusted.
- **Another side's writes**: of the grant writes another side applies, only the R of each fork the node recorded (reported, or with a side) gives (§4 What gives), while R is held, so the fork can be listed and chosen.
- **Sides of its forks** at a thing T: the node's reading under each assignment of trust to the R of the forks reaching T (T in the forked thing's reach), on top of the rest of its trust set, whose trusted R the walk all applies. A node reads by its own trust set; it judges a thing it keeps in a blind store, pending ones among them, by these sides (spec/sync-store.md §3 Readings).
- **Own writes**: every commit a node writes unasked (addenda, rotations, re-seals, covers, snapshots) it writes on its reading after a batch.
- **Pending**: a node holds pending each thing reached from an open fork (§5.3) it has recorded no side for, whose forked thing it reads (read or above, in its reading or on some side of the forks reaching it): the forked thing, and each thing a pending thing holds a role on (its record grant among them) in its reading or on some side of the forks reaching that thing; never an own thing (spec/permissions.md §1.2). It keeps a pending thing as one kept in a blind store (spec/sync-set.md §2), its role there the best any side of the forks reaching it gives, and keeps its keys. It writes, rotates and re-seals nothing there, and every API read or write of it fails as pending, until a side is recorded.

### 5.3 Open forks
- An **open fork** is a contested lowering R, no self-removal, not in the trust set, not dropped by a trusted write (its seeds or its drops), not applied as a may-grant grant by the walk with R trusted, and whose trust would change the node's reading: which grant-class parts apply, which deltas are valid (§2), or the final roles, read with R added to the trust set.
- **Reach-back**: where two or more lowerings meeting every clause but the last each drop, in the node's reading, a held lowering of a hop whose actor is not the thing it is signed as, each of them not applied as a may-grant grant with them all trusted is also an open fork where that reading differs from the one with all of them but it trusted.
- A node reports each open fork once, keyed by (R, the actor it lowers). The walk reads the trust set alone.

### 5.4 Keys on a side
- Every rule of spec/keys.md is read in the node's own reading. So each side has its own keys, of the forked thing and of all it reads (spec/keys.md §1, §4), and what came under another side's keys waits for that side (spec/keys.md §10 Another side's). A node that takes a side rotates as at any removal it learns of.
- A node of one side holds and hands on the other side's role commits that give (§4).

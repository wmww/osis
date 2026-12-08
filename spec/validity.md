# Validity
> Summary: How a node judges which held parts are valid: the walk over grant-class parts with frontiers and lists, content along its stated path (cuts, addenda, re-grant, snapshots), the evidence of a commit, invalid deltas and what a node keeps; forks apart in §5.

**Principle:** validity is a function of the held commits: the walk orders grant writes, and a lowering's list keeps what it names.

## Properties
- **Determined**: which parts a node judges valid is a function of the commits it holds and its trust set (§5.1), whatever order they came in. Nodes holding the same commits under the same trust set judge alike.
- **Stated path**: a part is judged along the path its commit states for its thing (spec/permissions.md §1.4); judging needs no secret.
- **A lowering keeps what it names**: of what rested on a lowered hop before the lowering and needs more than the lowering leaves it, what stays valid is what its list names (§1.7), plain content another writer had received by its `ts` (§2.3), what a valid snapshot carries (§2.6), and what a re-grant restores (§2.5). Every node judges the rest invalid.
- **No lowering unmakes itself**: a lowering whose list keeps what would take its own authority is void at every node.

## 1. The walk
The walk orders every held grant-class part, applies each where its path allows it, and lets a lowering drop the earlier parts resting on its hop that its list does not name.

### 1.1 Terms
- **Grant-class parts**: grant writes (spec/permissions.md §2) and closing parts (spec/permissions.md §1.5 Close). The walk is one computation over every thing's grant-class parts. Every other role-class part (`secrets.0`, `keys.0`) is judged as content (§2), by the role its aspect needs (spec/permissions.md §1.1, spec/keys.md §4 Boxes).
- A grant write is **on** the grant (holder, target) it writes, a thing's or a key's: its **hop**.
- A value **gives** at a `ts` its role, or none where its `until` is at or before that `ts`. It **lets grant** what it gives where that is admin or the value carries the may-grant flag, else nothing (spec/permissions.md §2.3 Path's may-grant).
- **Rests on**: a grant-class part rests on each grant of its stated path, the key hop first (spec/permissions.md §1.4); a self-removal also on the hop it lowers.
- **Lowering**: a grant write, no self-removal and no finalize (spec/permissions.md §2.3), whose value gives below admin at its own `ts`: no grant, a role below admin, or an `until` at or before its `ts`.
- **End**: an explicit write whose value gives admin at its `ts` with a later `until`. It is no lowering, whatever its hop held: it applies as a grant and carries no list.
- **Grant as restored**, of hop h at a point of a pass: what h gives and lets grant there, each raised to the highest that the values h took in the pass since the last explicit write on it give and let grant (that write's value and the may-grant grants' since), each read with its `until` disregarded. A self-removal or a finalize leaves it as it was. A record grant or record's key (spec/permissions.md §1.3) that no explicit write in the pass has set is admin in both.
- A write **takes h down** where what its value gives or lets grant at its `ts` is below what h as restored gives or lets grant; it **would raise** h where either is above.
- A lowering's **list** is its frontier (§1.7); it **names** a part whose commit's ID is in it. Nothing else speaks for a grant-class part a list does not name.

### 1.2 Order
Every held grant-class part, over every thing, is ordered by (`ts`, thing signed as, commit ID); its position is its **key**.
- Within one commit: first its parts on no hop of a path it states, then those on such a hop: its key hop (a key lowering its own grant), or a grant of the path it states for any thing it writes, with that thing as the path's last member (a self-removal of the path's last thing, the record grant a descent ends with).
- Within each group: by thing (tid, bytewise); on one thing its grant writes by holder tid, then those on a key's grant by key, bytewise, then its closing part.

### 1.3 Passes
The walk is a run of passes, each taking the parts in key order and skipping the drop set D.
- Each pass starts before every part, with each thing's record grant in force, each record's key at admin and no other hop set.
- D and the **verdict** (applied or void) of each lowering judged carry from pass to pass; nothing else does. D starts as the trust set gives it (§5.1 Seeds; empty for an empty trust set).
- A commit's parts take effect one at a time, each judged with the earlier ones in effect.
- A part whose members name a thing twice, or whose marks are invalid (spec/permissions.md §1.4 Direct mark), applies nowhere.
- Any other part with no verdict **applies** at its point where, each hop read as it gives at the part's `ts`:
  - **by admin**: every grant of its path, the key hop included, gives admin. A grant write that is no self-removal and no finalize then applies as **explicit**; a self-removal applies where it lowers (spec/permissions.md §2.3 Self-removal); a closing part closes its thing;
  - **as a may-grant grant**: a grant write that does not apply by admin, where spec/permissions.md §2.3 May-grant grant holds;
  - **as a finalize**: where spec/permissions.md §2.3 Finalize holds.
- A lowering with verdict **applied** applies as an explicit write, whatever its path gives, where it would not raise h as restored in this pass; where it would, only where every grant of its path, the key hop included, gives admin. It is judged no more and puts nothing in question.
- A lowering with verdict **void** is skipped.

### 1.4 Judging a lowering
A lowering L of hop h with no verdict that applies by admin in a pass and takes h down is judged there.
- L **puts in question** every held grant-class part of another commit, ordered before L, that rests on h, is not in D, is not void, and whose need at h the hop as restored met and L's value at L's `ts` does not.
- A part's **need** at h is what it applied by in this pass: admin by admin, for a may-grant grant its role as what h lets grant, write for a finalize. A part the pass has not applied needs the least it could apply by: a may-grant grant's need for a grant write adding a grant (no self-removal or finalize, its value giving a role at its `ts`), write for a finalize, admin for any other.
- L's **drops**: the parts it puts in question that its list does not name, each with every other grant-class part on the same thing of the same commit that is not in D and not void (a commit's grant-class parts on a thing fall together).
- L is **void** iff `keeps(L)` fails (§1.5): its drops would take its authority. A void lowering does not apply and drops nothing.
- Otherwise its verdict is **applied**: L applies and its drops join D at once. Where it has any, the pass ends once L's commit has taken effect, and the next pass replays the parts before the earliest drop unchanged.
- A lowering that applies without taking h down, applies as a may-grant grant, or does not apply gets no verdict there and puts nothing in question; a later pass that applies it by admin, taking h down, judges it. A lowering gets a verdict at most once.
- An `until` passing, a self-removal, a finalize or a close puts nothing in question. The next explicit write on that hop is judged with its list against the hop as restored.

### 1.5 Keeps
`keeps(W)`, for the lowering L being judged or a part W the pass applied before L, holds iff every hop e that W rests on by its path keeps admin for W. Of the parts the pass applied on e ordered before W, latest first:
- pass over L's drops and each drop made in this pass by an earlier part of L's commit;
- a self-removal is passed over where its value gives admin at W's `ts`; one giving less decides that e does not keep admin;
- a part that is no lowering and no self-removal (a grant, an end, a finalize) for which `keeps` fails is passed over;
- the first one left decides: e keeps admin iff its value gives admin at W's `ts`. With none left, e keeps admin iff it is a record grant or a record's key.

Each step reads only parts ordered before the one it checks, in the pass as it stood at L; nothing is walked again.

### 1.6 The timeline
- **Settling**: a pass that adds nothing to D ends the walk: the **settled walk**. Nothing is ever undropped. D and the verdicts hold within one walk only.
- The **role timeline** is the settled walk. Every rule that reads whether a grant-class part applies, or the roles and the keys' grants at a point, reads it. The roster and the keys' grants are its final state.

### 1.7 Frontier
Every lowering R of hop h made as an explicit write carries a **frontier**: the commits resting on h that its writer's node A had received as of R's `ts` T, as commit IDs, never counters.
- A commit **rests on h** when a part of it does: content, purge requests, addenda and compaction snapshots among them. For a key hop (k, S): every commit k signed as S.
- A commit is listed whether A still holds its body, dropped it or compacted it. A received commit with a `Split` entry A cannot open (spec/wire.md §4) is listed.
- Left out: the commits with grant-class parts the list leaves out (§1.8), and those the bound leaves out (below).
- No self-removal, may-grant grant, finalize or end carries a frontier, nor does any write but such a lowering (the writer's rule: a receiver checks only that a frontier sits on a role commit, spec/commits.md §4 Header faults).
- Nothing is exempt and nothing is read as absent: besides R itself, R's list alone decides which parts resting on h before R are kept, whatever R's own path rests on.
- **Received**: A decrypted the commit's header and verified its signature, whether or not it holds, applies or stores its deltas; relaying is not receiving. A commit forgotten at A (spec/history.md §12 Forgetting) is not received, nor an ephemeral commit A restarted since receiving or forgot (spec/sync-compaction.md §2); other ephemeral commits are listed as durable ones (spec/commits.md §2).
- A frontier MUST NOT list a commit A had not received as of T.
- **Own cover**: a commit A no longer holds cannot be listed. Before R, for each aspect where a live write of such a commit stands in A's state only through a cover (its commit forgotten at A, or never received there), A writes a compaction snapshot of the aspect from its whole state, marked as its **own cover** (spec/wire.md §4 field 13, bit 0) and stamped before R, and R's frontier names it. An aspect A may not snapshot gets none. Only the node that wrote an own cover drops a held body as covered under it (spec/history.md §5 Covered), whether or not R is held.
- **Bound**: where a frontier would pass `MAX_LIST_BYTES`, A leaves out as few as fit: first the plain content commits (§2.3) it received last, which its own addenda list instead (§2.4); then the purge-request commits it received last, each losing its right. A frontier over the bound without them is refused, so a lowering whose commits with grant-class parts alone pass the bound cannot be written.
- A frontier above `CHUNK_THRESHOLD` is a chunked large value referenced by link (spec/commits.md §1). It is part of R's commit: every copy of R carries it whole.

### 1.8 The list
A writer chooses which received commits with grant-class parts resting on h it names; no reader checks the choice, and every node reads the list as written.
- R's **end**, read in A's own walk over what it had received as of T and R, with R trusted: nothing where R does not apply; else the earliest `ts`, at or after T, at which a hop R rests on by its path stops giving admin (an `until` passing, or a write stamped by then setting it below); else no end. Ends are ordered: nothing, then each `ts` by value, then no end.
- Where R's end with everything received named is no end, A names all of it.
- Otherwise A names the received commits resting on h without grant-class parts, and takes those with grant-class parts one at a time in the order it received them, naming each where R's end with it named is not nothing and no earlier than without it.
- A lowering is stamped at once with what its writer had received. A client that wants to keep more MAY first sync, for as long as it chooses, the units of the things the lowered hop gave write on.

## 2. Content
A delta is valid where every hop of its stated path gave the role it needs at its point and every later cut of that path answers it, or where the path is granted again.

### 2.1 Cuts and answers
- **Position**: content is judged at the start of its commit's `ts`: after every grant-class part at an earlier `ts` and before every one at that `ts`, whatever things they are signed as. That position is its **key** when compared with grant-class parts' keys.
- **Content**: a delta on thing N whose commit states path P for N, needing role r (write; admin for an admin-only aspect, §2.2), is judged along P's **hops**: P's grants, the key hop first.
- A delta whose members name a thing twice, or whose marks are invalid (spec/permissions.md §1.4 Direct mark), is invalid. Any other is valid iff it stands, or P is re-granted for r (§2.5).
- A **cut** of P below r is a lowering the timeline applies as an explicit write on a hop e of P, whose value gives below r at its `ts` and which takes e from r or above as restored (§1.1).
- The delta **stands** where, for each hop e of P, every cut of e below r ordered after the delta answers it, and either e gives at least r just before the delta's key (each `until` judged at the delta's `ts`), or the last part the timeline applies on e before that key is a cut answering the delta and e's value just before that cut gives at least r at the delta's `ts`.
- A cut **answers** a delta where its list names the delta's commit, whatever their order, or a counting addendum vouches for the delta against the cut (§2.3).
- An answer speaks for its own cut alone: a delta is valid as if the cuts answering it had not cut it, every other cut of its path still refusing it. No list gives a role the path never gave.

### 2.2 Admin-only aspects
- A delta of an **admin-only** aspect (AK marker `^`, spec/data-model.md §2) is judged by §2.1 with admin in place of write: its path giving admin on N, cuts below admin, addenda whose path gives admin (§2.3). Every node judges it so from the AK alone, on an ephemeral part and a snapshot's delta too.
- A writer that does not hold admin on N MUST NOT write one.
- A `retention^.0` delta (spec/history.md §3 The setting) is judged as an admin-only delta; no other delta's validity depends on it.

### 2.3 Addenda
An addendum vouches, against a cut, for plain content its writer had received.
- An **addendum** is an entry of `addenda.0` on N (spec/data-model.md §9) that its delta creates (each entry of a delta creating several is one, spec/crdt.md §5.6 `put_new`; a write into an entry it did not create says nothing), keyed by a removal's commit ID and holding a `frontier` of commit IDs. An addendum written by a role commit is no addendum.
- **Plain content**: a delta of a commit that is no compaction snapshot and carries no purge request, on an aspect that is not role-class.
- An addendum A, its commit signed as W, keyed by commit R, **vouches for** a delta on N stated along path P **against** R when all hold:
  - R (any of its parts) is a cut of P below the role the delta needs, ordered after the delta's commit and before A, and A lists the delta's commit;
  - every hop of the path A states for N gives write just before A's key, and admin where the delta needs admin;
  - the delta's commit is not signed as W;
  - the delta is plain content;
  - A is valid, judged as a plain delta on N along its own path by §2.1-§2.2, vouched for by other addenda or not.
- Validity with addenda is the least fixpoint over every commit at once: the addenda valid without any addendum count first, then those they vouch for, until nothing changes.
- An addendum's list counts while its body is held. Without its body (dropped, purged) it is still a write at its key, listing nothing: a later addendum may vouch for it, and its body is fetched again once it is valid.
- A cut answers for every commit its list names, and an addendum answers its removal for the commits ordered before that removal, however many removals and re-grants follow; a later cut of the path needs its own answer.
- Nothing checks when W received what it lists.
- Addenda are kept as role commits are (fixed retention, spec/history.md §2) and never compacted.

### 2.4 Writing addenda
A node writes addenda unasked, for what it had received before a cut that the cut's list left out.
- For each cut R of a hop h applied in its view, taking h below write or below admin, and each thing N in its node closure (spec/sync-set.md §2 Writing), a **candidate** is a commit, no compaction snapshot and not made by the node, with a delta on N stated along a path with hop h, ordered before R, received in R's **window** (by R's `ts`, and at an earlier millisecond than the node received R, both by its wall clock; Received, §1.7), and not named by R's list.
- Whenever its current view shows a candidate that an addendum it wrote now would vouch for and that no counting addendum of its own vouches for, the node writes one addendum on N keyed by R's commit, listing every candidate, whether or not it would vouch for it now.
- It writes them whatever brought the candidate into view: applying R, holding the role again, a switched side. A node that cannot write on N yet writes once it can.
- One addendum per thing. R's writer writes them too, for what its frontier left out (§1.7 Bound).

### 2.5 Re-grant
- A path P is **re-granted** for r when every hop of P gives at least r in the timeline's final state, every grant with an `until` counted as removed, and every hop has a first point. Each delta stated along P needing r and ordered after P's **first point** is then valid again, those in the gap and those a cut's list left out included. Grant-class parts in the gap stay dropped.
- P's first point is the latest of its hops' first points. A hop's first point is the key of the first held grant-class part setting it at r or above (its role read with its `until` disregarded) that is made by right; a record grant's and a record's key's is the start.
- A held grant-class part is **made by right** iff its members name no thing twice, it is no self-removal and no finalize, and, each hop read just before its key in the settled walk and each `until` at its `ts`, either every grant of its path, the key hop included, gives admin, or it is a grant write adding a grant (its value giving a role at its `ts`) whose path gives may-grant at its role (spec/permissions.md §2.3). Applied or dropped alike: a grant a later removal drops still counts.

### 2.6 Compaction snapshots
- A compaction snapshot S's delta of an aspect is judged as a delta of that aspect along S's stated path (§2.1), at S's key, needing the strictest role a write it could carry needs: admin for `keys.0`, `secrets.0` and admin-only aspects, else write. `created.0` is always valid.
- **Own cover**: S marked as an own cover (§1.7) is also valid when every hop of its path gave the role S needs just before S's key, and a lowering R the timeline applies as an explicit write (whatever it takes from its hop at the reading node), signed as the thing S is signed as and ordered at or after S, has a list naming S's commit. It then stands while R applies, whatever cuts its path later.
- A valid S vouches for every write it carries: no carried write is judged along its own commit's path. An invalid S gives nothing: its body joins nothing and covers nothing (spec/history.md §5).
- **A write's own commit** is the one holding it on that aspect: for a session-form write, the commit whose range holds its dot; for a commit-form one (source `Commit(C)`), C.
- **Copies**: a valid snapshot speaks for current state alone. A list (a frontier or an addendum's) naming a snapshot names the commits it carries, for the deltas of the snapshot's thing and aspect it carries copies of. A snapshot never carries a role commit, so no list names one through a snapshot; a snapshot the node does not hold names nothing.
- Its writes join like any write (spec/crdt.md §4.1), wherever held, also where the receiver holds the write's own delta: a copy differing from the delta is never compared with it, and copies join by the copy order. A node attributes a write's author and time only to a commit it holds and verified.
- **A snapshot that turns invalid, or whose body drops**, gives nothing and vouches no more: the state is the join of the bodies held (spec/crdt.md §4.6).
  - Each body of that aspect dropped as covered (spec/history.md §5, spec/sync-compaction.md §1) whose covers (the held valid snapshots that covered it when it dropped) none carries any more counts as never received from then on (spec/history.md §10 Never received) and joins as a late part (spec/commits.md §4) when it arrives again. A coverer carries it if it is held with its body and valid and has lost no copy to a strip since it covered it (spec/history.md §8 Effect), or dropped as covered under covers one of which carries it; a forgotten one (spec/history.md §12) as the covers it dropped under do.
- **A cover is its writer's edit**: a cut of its path whose list does not name it makes it invalid (no addendum vouches for a snapshot, §2.3), and the live writes only it carried are lost wherever no node still holds their bodies; a re-grant brings them back only from a node holding them (spec/history.md §10 Invalid deltas).

### 2.7 Ephemeral parts
- A part of an ephemeral commit (spec/commits.md §2) is judged as the durable part of its kind, at the commit's key, along its stated path, needing the aspect's role: a session-form part as content, a snapshot part as a compaction snapshot's delta.
- A part on a core aspect (spec/data-model.md §9) is invalid.
- Frontiers and addenda name ephemeral commits as durable ones. An ephemeral snapshot vouches, turns invalid and leaves the bodies it covered never received as a durable one does (§2.6).

## 3. Evidence of a commit
A commit's evidence is what a node needs to judge its paths: the grant writes and records they rest on, a function of what the node holds now.
- **Evidence of a commit** for a thing T it writes, at a node: the least set of what the node holds containing
  - every grant write on the commit's key hop, on each grant of the path it states for T (a descent's record grants included) and on each grant its own grant writes on T set (the creations a removal's resets name among them, spec/permissions.md §2.1): every kind, whatever its validity or order, each whole (its frontier inside it), each with the other grant writes of its commit on the same thing;
  - every closing part of the holder of each grant above, each with the other grant-class parts of its commit on that thing;
  - the creation records of the thing signed as, of every member of that path and of T, and those up their record chains (record blobs, spec/wire.md §3; never a copy of the minting commit);
  - and closed: the evidence of each grant-class part in the set, for the thing it writes, along the path its own commit states.
- Nothing else: no other `keys.0` commit, and no grant of a path the commit does not state.
- A commit whose evidence has not arrived is pending (spec/commits.md §4 Unjudgeable).
- A node that does not sync a thing applies the evidence it holds of it; its timeline for that thing runs over those grant writes.
- A node keeps another thing's records and grant writes only while evidence it holds needs them, and its key commits only as keys (spec/history.md §12 What a held thing needs).

## 4. Invalid deltas
An invalid delta influences nothing; a node keeps of the invalid only what the valid needs.
- A delta's writes count while it is valid. A delta that becomes invalid is un-merged (spec/crdt.md §4.6); the held valid snapshots' copies of its writes stay, as the snapshots' writes with the payload they carry (a copy of a deleted text element's creation without its char never gives the char).
- Every read is a function of the valid writes held: an invalid delta influences nothing, a sequence's order included (an element it created does not exist for ordering, spec/crdt.md §6.1), so holding its body or not changes no read.
- A record carrying no `ts` (a tombstone) carries no write.
- One dot names one write: two commits of one session with overlapping ranges on one aspect are both invalid (spec/commits.md §4).
- A signal's deltas join no state, so a validity change on one changes only which of them count (spec/history.md §7 Signals).
- **What a node keeps** of grant writes is the least set holding those some pass of its settled walk applies (§1.3, §1.6; a dropped lowering's drops and a verdict stand past the pass that made them, and a part no pass applies sets no hop, so the walk without it reads alike) and the contested writes of other sides (§5.2 Another side's writes), closed under what the kept writes are read through and what it holds names:
  - a role commit creating an entry whose creation a kept role commit's grant writes wait for (spec/permissions.md §2.1 Waiting) is kept with it;
  - a commit **named** by a thing M, one that a held valid `keys.0` body of M names (a keyset it writes carries it or records it as a left-out cause, or a left-out record it writes records it as a cause: spec/keys.md §5 Held keyset, Left-out records), is kept while named, whatever its own verdict, with the things its parts are on (spec/history.md §12 What a held thing needs).
- Every other grant write gives nothing (spec/sync-store.md §5 Peer budget). A held role commit of another's whose every part gives nothing has its bytes dropped once no store entry keeps it, never its header while an entry of it is known (spec/history.md §12 Forgetting): whether it gives needs its body, so it counts missing, and is fetched and judged again, whenever a role on a thing it has a part on moves, a held body comes to name it, or a side is chosen in a dispute whose thing reaches one it has a part on.

## 5. Forks
The fork rules are being redesigned (notes/forks-principle.md); this section holds them as they stand, apart from the walk, which reads only the trust set's seeds (§1.3).

### 5.1 Trust set
- **Trust set**: a node's walk takes one more input, its trust set: held lowerings carrying a frontier that it sides with. Nodes holding the same commits under the same trust set read alike. Which writes a node trusts is its own, kept across restarts, carried by nothing on the wire. Admins are equals, and a fight between them has no right answer: both sides go on working, each node sides by its trust set, reports the dispute and lets its user switch. Sides are never merged, no side is picked for everyone, and a side changes nothing outside what the disputed thing reaches. The same holds between the nodes of an account.
- **Seeds** of a trusted write R on hop h: every held grant-class part of another commit ordered before R that rests on h, that R's list does not name, and whose least need at h (§1.4, as for a part a pass has not applied) R's value at R's `ts` does not meet; and with each every other held grant-class part on the same thing of the same commit ordered before R.
- D starts, before the first pass, at the seeds of every trusted write. A trusted write the settled walk does not apply is **void**: every void write loses its seeds at once, and the walk is redone from scratch without them, until none is void.

### 5.2 Sides
- A **fight** is a held lowering R carrying a frontier and a seed of R. A lowering **cannot stand beside** R when R's seeds take it, its seeds take R, or it is ordered before R and lowers a hop R rests on.
- **Its own**: a node records as trusted every lowering carrying a frontier that it makes, when it makes it. Its own are the commits it made, not those its key signed: one that reaches it from outside is another party's.
- **Held first**: when the commits a node takes in between two readings bring it a commit of another party that is a seed of a held lowering R, no recorded lowering is R or cannot stand beside R, and the node's reading before them applied R (other than as a may-grant grant; whether or not R took its hop down there), the node records R as trusted. The seeds are read over what the node now holds; the reading is the one it already had.
- **No order, no side**: where the node held the seed before R, or first held both after the same reading, it records nothing. Nothing else orders the two: not their `ts`, not their IDs, not their place among the commits taken in together.
- **A side is an answer**: a recorded side stays until the node's user chooses again, or until the node no longer holds R (its record goes with R; holding R again, the node judges as one that never held it). **Choosing R** records R as trusted and drops the record of every lowering that cannot stand beside R.
- **Another side's writes**: a node keeps only what it judges valid on its own side (§4 What a node keeps). Of another side it keeps the contested write alone: the lowering R of every dispute it has told or recorded a side in, while it holds R, so it can list the dispute and offer the choice. Choosing a side fetches what that side makes valid like anything newly valid: what the node dropped as giving nothing on the disputed thing and on every thing it is, transitively, a mint admin or a holder on counts missing (§4 What a node keeps), and the node reads that side's writes as they arrive; a side nobody holds has nothing to fetch.
- **The counter-removal is told**: where a recorded lowering's seeds take a held lowering carrying a frontier of a hop whose holder is not the thing it is signed as, the node reports that one beside its disputes for as long as it holds both and choosing it would change its reading.

### 5.3 Disputes
- A **dispute** is a held lowering R of a hop whose holder is not the thing R is signed as (a key never is), no self-removal and not one the walk with R trusted applies as a may-grant grant, not in the trust set and not dropped by a trusted write (its seeds or its drops), whose trust would change the node's reading: which grant-class parts apply, which deltas are valid (§2), or the roles and the keys' grants in the final state, read with R added to the trust set.
- Where two or more lowerings meeting every clause but the last each drop, in the node's reading, a held lowering of a hop whose holder is not the thing it is signed as (**reach-back** lowerings), a reach-back R not applied as a may-grant grant with them all trusted is also a dispute where that reading differs from the one with every reach-back lowering but R added.
- Disputes are keyed by (R, holder) and reported; the walk acts on the trust set alone.

### 5.4 Foreign keysets
- **Foreign**: a held valid keyset k of role r of thing M is foreign at a node when a commit writing k's keyset records, in that commit, a box at epoch k (§5.5; in a compaction snapshot, a record and the keyset written by one commit, by their stamps) naming a keyset held invalid or foreign there. As an epoch of M it is established as its body says, supersedes nothing (spec/keys.md §1 Epochs, Supersedes), makes no rotation due (spec/keys.md §13 Before encrypting), is never the newest (spec/keys.md §9 Established and current), and is blocked by that box (stale where the keyset it names is held invalid; through the box clause where it is foreign); it is current where no rotation that is not foreign supersedes it, so holders are re-sealed into it, and a rotation of M carries it in its history box and lists it nowhere in its keyset. To a thing M holds a role on, a foreign keyset is a held valid keyset for Descends, Stale and Left out (its list keeps what it lists stale), but no anchor and no candidate (spec/keys.md §12 Seal); a keyset Seal gives that is stale is blocked by a box.

### 5.5 Box records
- **Box records**: a rotation of A records each box it writes to a holder M in A's `keys.0`, keyed as the box, naming the keysets of M the box names (`sealed`, spec/wire.md §7); its records replace those of the roles it rotates, as its keysets replace theirs. A record counts only where written with the keyset of its epoch, by the commit writing that keyset (§5.4; spec/keys.md §9 Established and current); a grant and a re-seal record nothing.

# Validity
> Summary: How a node judges which held parts are valid: which grants and removals stand, each by its reasons, and the loops that are forks; the role timeline; a lowering's list; content by the same rule (cuts, addenda, re-grant, snapshots); the evidence of a commit; invalid deltas and what a node keeps; trust, choosing a side and what a node may do beside an open fork in §5.

**Principle:** a part stands by its reasons: what it rests on was given by something that stands, and nothing that stands has taken it away.

## Properties
- **Determined**: which parts a node judges valid is a function of the commits it holds and its trust set (§5.1), whatever order they came in. Nodes holding the same commits under the same trust set judge alike.
- **Stated path**: a part is judged along the path its commit states for its thing (spec/permissions.md §1.4); judging needs no key.
- **What a remover had received stands, what nobody had falls**: of what was done by a grant before a lowering of it, and needs more than that leaves, what stays is what the lowering's list names (§1.7), plain content another writer had received by its `ts` (§2.3), what a valid snapshot carries (§2.6), and content a re-grant restores (§2.5). Of several lowerings of one grant, each asks for itself.
- **No date decides between admins**: where removals take away each other's ground, in a loop of any length, that is a fork (§5), and it is shown. Where none does, there is no fork.
- **A removed party gains nothing**: at a node where its removal stands, whatever it makes up by the grant it lost changes no reading, then or after any later batch in which a standing removal still takes it down, but by leaving a fork open; however many removed parties work together. Beside a user's choice that cannot defend itself (§1.5) this holds of the reading at that point alone.
- **A side is local**: a node's side in a fork changes nothing outside what the forked thing reaches (§5).

## 1. Grants and removals

### 1.1 Terms
- **Grant-class parts**: grant writes (spec/permissions.md §2) and closing parts (spec/permissions.md §1.5 Close). Every other role part is judged as content (§2), by the role it needs: `secrets.0` and `keys.0` as spec/keys.md §1 says, `actor.0` written true admin.
- A grant write is **on** the grant (actor, target) it writes.
- A value **gives** at a `ts` its role, or none where its `until` is at or before that `ts`. It **lets grant** what it gives where that is admin or the value carries the may-grant flag, else nothing.
- **Act**: what one grant-class part gives, or what it takes. A part that does both is two acts. Each act is judged alone, whatever becomes of the others of its commit.
  - A **giving**: a grant write, no self-removal and no finalize (spec/permissions.md §2.3), whose value gives a role at its own `ts`.
  - A **taking**: a lowering, a self-removal, a closing part, or a grant write giving admin at its own `ts` until an `until`.
  - A finalize is an act that is neither.
- **Lowering**: a grant write in a commit with a list (§1.7), no self-removal, whose value gives below admin at its own `ts`. One with no list only gives.
- **Rests on**: a part rests on each grant of its stated path, the key hop first (spec/permissions.md §1.4); a self-removal also on the grant it lowers.

### 1.2 Order
Grant-class parts are ordered by their **key**, (`ts`, thing signed as, commit ID): **earlier** and **later** mean this order. The parts of one commit are neither to each other: none gives to, or strikes, another.

### 1.3 Needs
What an act needs of each grant it rests on:
- a giving, that it let grant the role given;
- a taking, that it give admin; but a self-removal, of the grant it lowers, that it give more than the write leaves: a higher role, or more that it lets grant (a value with an `until` leaves nothing);
- a finalize, that it give write.

A finalize also stands only where the grant it is on gives nothing (§1.6) just before it, at its `ts`. So does a **may-grant grant**: a giving below admin that does not stand as an admin's word, which it does where its lowering stands, or, with no list, where an act needing admin in its place would.

### 1.4 What stands
> **An act stands if each grant it rests on was given by a standing act earlier than it, and no standing act since then strikes it. What this leaves open goes round in a loop, and that loop is a fork.**

- **Given**: by a giving on the grant whose value, at the act's `ts`, meets the act's need. A record grant (spec/permissions.md §1.3) is given admin before every part.
- **Strikes** the act, for a grant it rests on, since that was given:
  - an earlier taking on the grant whose value at the act's `ts` does not meet the need;
  - a later lowering on the grant whose value at its own `ts` does not meet the need and whose list (§1.7) does not name the act's commit, also where the grant gave nothing any more;
  - for a self-removal, every later lowering of the grant it lowers whose list does not name it, whatever that leaves: a leave a remover had not received undoes nothing the remover names.
- **Close**: the close of a thing (spec/permissions.md §1.5), by a closing part that stands or by its record, strikes every act of a greater `ts` that rests on a grant the thing holds, also on one given since: a close is final.
- **Making**: a grant a thing holds gives nothing to an act with no earlier making of that thing that could have applied (§1.9). The making need not stand: removing whoever made an actor leaves its roles.
- A part that could not have applied (§1.9) is read as not held.

### 1.5 Loops
Acts are **settled** in any order: as standing, once each grant an act rests on has a standing giver and all that would strike the act since then has fallen; as fallen, once every giver of one of them has fallen or has a standing strike since. The conditions of a finalize and a may-grant grant settle it alike. When nothing more settles, the other acts are **undecided**.
- An undecided act **waits on** each undecided act that would give it a grant it rests on, with no standing strike since; each that would strike it since such a giver or a standing one; and, while its condition is undecided, each its condition waits on in the same way. A **loop** is a set of undecided acts each waiting, directly or through others of it, on every other, and none on an undecided act outside it.
- Each loop is worked out by itself:
  1. Each taking in it that falls even with no other undecided act striking anything or failing a condition falls: it takes away its own ground.
  2. Where there is none, of the takings in it that the node trusts (§5.1):
     - all stand, where trust is **at rest** there: with them read as standing and settling gone on from there with nothing trusted, each taking that stands in the loop, or strikes an act of it or an act that gives to one, directly or through others, is trusted;
     - else the greatest set of them that **defends itself** stands: each of it stands even where every act strikes but those that the set, with what stands already, takes down, and where nothing gives that the trusted takings alone would take down. It is found by leaving out all that do not, until none is left out.
  3. Where none stands so, it is an **open fork** (§5): its acts, and all that wait on them, stay undecided.
- After 1 or 2, settling goes on, until every loop left is an open fork. An undecided act counts for nothing in a reading.

### 1.6 The role timeline
- A grant **gives** role r, or **lets grant** it, at a point (a key and a `ts`) where a standing giving on it earlier than the point, or the record grant, does at the `ts`, no standing taking since leaves less, and the thing holding it has a making before the point and no close before its `ts` (§1.4 Close, Making).
- The **role timeline** is what every grant gives at every point; the **roster** is what each gives in the end.
- A grant write or closing part **applies** where an act of it stands. The grant write **in force** at a point is the last earlier one on its grant that applies. A grant's `floor`, `retain` and `keys` are those of the last standing giving on it.
- **Every `until` disregarded**: values are read as if they had none, and a finalize that stands takes what its grant gave before it.

### 1.7 List
A role commit with lowerings made as explicit writes (spec/permissions.md §2.3) carries one list for all of them: the commits resting on any grant they lower that its writer's node A had received as of the commit's `ts` T, as commit IDs, never counters. Below, R is such a lowering and h its grant.
- A commit **rests on h** when a part of it does: content, purge requests, addenda and snapshots among them. For a key hop (k, S): every commit k signed as S.
- A commit is listed whether A still holds its body, dropped it or compacted it. A received commit with a `Split` entry A cannot open (spec/wire.md §4) is listed.
- Left out: what its writer leaves out (§1.8), and what the bound does (below).
- A commit making no such lowering carries no list (the writer's rule: a receiver checks only that a list sits on a role commit, spec/commits.md §4 Header faults). A commit with a list makes such lowerings alone: a grant or raise goes in a commit of its own. A write that is to take anything of a grant below admin, an `until` put on it included, carries a list (the writer's rule).
- R's list alone speaks for R: nothing is exempt from it for being what R's own path rests on.
- **Received**: A decrypted the commit's header and verified its signature, whether or not it holds, applies or stores its deltas; relaying is not receiving. A commit forgotten at A (spec/history.md §12 Forgetting) is not received, nor an ephemeral commit A restarted since receiving or forgot (spec/sync-compaction.md §2); other ephemeral commits are listed as durable ones (spec/commits.md §2).
- The list MUST NOT hold a commit A had not received as of T.
- **Own cover**: a commit A no longer holds cannot be listed. Before R, for each aspect where a live write of such a commit stands in A's state only through a cover (its commit forgotten at A, or never received there), A writes a snapshot of the aspect from its whole state, marked as its **own cover** (spec/wire.md §4 field 12, bit 0) and stamped before R, and R's list names it. An aspect A may not snapshot gets none. Only the node that wrote an own cover drops a held body as covered under it (spec/history.md §5 Covered), whether or not R is held.
- **Bound**: where the list would pass `MAX_LIST_BYTES`, A leaves out as few as fit: first the plain content commits (§2.3) it received last, which its own addenda name instead (§2.4); then the purge-request commits it received last, each then purging nothing. A list over the bound without them is refused, so a lowering whose commits with grant-class parts alone pass the bound cannot be written.
- A list above `CHUNK_THRESHOLD` is a chunked large value referenced by link (spec/commits.md §1). It is part of R's commit: every copy of R carries it whole.

### 1.8 What a list leaves out
Every node reads a list as written; what it names is its writer's choice, which no reader checks.
- A writer names no commit whose acts all fell in its reading, but a self-removal that stands as an end (spec/commits.md §2 Basis). So what fell there falls everywhere, and an admin on one side of a fork who removes a party of the other ends the fork at every node.
- On each grant its own path rests on, it names no standing taking, and no close of the grant's actor, that would strike the lowering were it named: one with no standing giving after it that gives admin at the lowering's `ts`. Nor one that ends sooner what the grant gave before it, by an `until`, unless its commit is an end too.
- Every other act it had received it names, one that once took from its path among them: a lowering of it that a later grant stands over.
- A lowering is stamped at once with what its writer had received. A client that wants to keep more MAY first sync, for as long as it chooses, the units of the things the lowered grant gave write on.

### 1.9 What could have applied
A part of a role commit **could have applied** where some held grant write once gave its author enough, whatever became of that grant since. Whatever stands at a node, on any side, could have applied at every node holding as much.
- A part whose members name a thing twice, or whose marks are invalid (spec/permissions.md §1.4 Direct mark), could not; nor could a grant write whose actor is its target. Any other could where each grant of its stated path, the key hop included, and the one a self-removal lowers, is a record grant or has a held grant write on it whose value alone, its `until` disregarded, meets the part's need, and each thing holding one of these grants has a held making (spec/permissions.md §1.5). Each such write and making is earlier than the part and could itself have applied.
- **Need** is the least that one of its acts needs (§1.3), admin where a grant write has none. A part that is not grant-class needs the role it is judged by as content (§1.1, §2), a `created.0`, `keys.0` or `secrets.0` part write: keys added by read alone stand beside a grant write that applies (spec/keys.md §1 Who adds).
- A grant part that waits for pages, or for its commit's list, needs what the least of grant writes does: that each grant of its path once gave some role. So a role commit of one who never had a grant is refused with its pages or its list held back as with them, but where its aspect list goes by link too: that one waits.
- No list, lowering, close, clock or side is read, nor whether a grant stands already: holding more only adds to what could have applied.

## 2. Content
Content is judged as an act is (§1.4), by the role it needs. Three clauses are its own: a writer's addendum (§2.3), a path granted again (§2.5) and snapshots (§2.6).

### 2.1 Cuts and answers
- **Position**: content is judged at the start of its commit's `ts`: later than every grant-class part of an earlier `ts` and earlier than every one of that `ts`. That position is its **key**.
- A delta on thing N whose commit states path P for N needs role r (write; admin for an admin-only aspect, §2.2) of each of P's **hops**: P's grants, the key hop first. One whose members name a thing twice, or whose marks are invalid (spec/permissions.md §1.4 Direct mark), is invalid.
- Any other is valid where each hop was given r by a standing giving earlier than it and nothing standing since strikes it, both as for an act (§1.4); or where P is re-granted for r (§2.5).
- A **cut** of P below r is a lowering that stands, on a hop of P, whose value gives below r at its own `ts`.
- **Answered**: a cut later than the delta does not strike it where the cut's list names the delta's commit, or a counting addendum vouches for the delta against the cut (§2.3). Where the hop gave r, with no `until`, just before that cut, no act on the hop earlier than the cut strikes the delta either: its writer read the delta valid by a re-grant.
- Each other cut still strikes. No list gives a role the path never gave.

### 2.2 Admin-only aspects
- A delta of an **admin-only** aspect (AK marker `^`, spec/data-model.md §2) is judged by §2.1 with admin in place of write, its addenda too (§2.3). Every node judges it so from the AK alone, on an ephemeral part and a snapshot's delta too.
- A writer that does not hold admin on N MUST NOT write one.
- A `retention^.0` delta (spec/history.md §3 The setting) is judged as an admin-only delta; no other delta's validity depends on it.

### 2.3 Addenda
An addendum vouches, against a cut, for plain content its writer had received.
- An **addendum** is an entry of `addenda.0` on N (spec/data-model.md §9) that its delta creates (each entry of a delta creating several is one, spec/crdt.md §5.6 `put_new`; a write into an entry it did not create says nothing), keyed by a removal's commit ID and holding a list of commit IDs. An addendum written by a role commit is no addendum.
- **Plain content**: a delta of a commit that is no snapshot and carries no purge request, on an aspect that is neither role-class nor `addenda.0`.
- An addendum A, its commit signed as W, keyed by commit R, **vouches for** a delta on N stated along path P **against** R when all hold:
  - a lowering of R is a cut of P below the role the delta needs, later than the delta and earlier than A, and A lists the delta's commit;
  - every hop of the path A states for N gives write just before A's key, and admin where the delta needs admin;
  - the delta's commit is not signed as W;
  - the delta is plain content;
  - A is valid by §2.1-§2.2 (it is no plain content, so no addendum vouches for it).
- An addendum's list counts while its body is held. Without its body (dropped, purged) it is still a write at its key, listing nothing; its body is fetched again once it is valid.
- Nothing checks when W received what it lists.
- Addenda are kept as role commits are (fixed retention, spec/history.md §2) and never compacted.

### 2.4 Writing addenda
A node writes addenda unasked, for what it had received before a cut that the cut's list left out.
- For each cut R of a hop h in its reading, below write or below admin, and each thing N in its node closure (spec/sync-set.md §2 Writing), a **candidate** is a commit not made by the node with a plain-content delta on N (§2.3) stated along a path with hop h, earlier than R, received in R's **window** (by R's `ts`, and at an earlier millisecond than the node received R, both by its wall clock; Received, §1.7), and not named by R's list.
- Whenever its reading shows a candidate that an addendum it wrote now would vouch for and that no counting addendum of its own vouches for, the node writes one addendum on N keyed by R's commit, listing every candidate, whether or not it would vouch for it now.
- It writes them whatever brought the candidate up: applying R, holding the role again, a switched side. A node that cannot write on N yet writes once it can.
- One addendum per thing. R's writer writes them too, for what its list left out (§1.7 Bound).

### 2.5 Re-grant
- A path P is **re-granted** for r when every hop of P gives r in the end, every grant with an `until` counted as removed. Each delta stated along P, needing r and later than P's **first point** is then valid again, one made in the gap or left out by a cut's list included. No act comes back so.
- P's first point is the latest of its hops' first points: a hop's is the key of the first standing giving on it of r or above, its `until` disregarded; a record grant's is the start.

### 2.6 Snapshots
- A snapshot S's delta of an aspect is judged as a delta of that aspect along S's stated path (§2.1), at S's key, needing the strictest role a write it could carry needs: admin for admin-only aspects, else write. `created.0` is always valid.
- **Own cover**: S marked as an own cover (§1.7) is also valid when every hop of its path gave the role S needs just before S's key, and a lowering R that stands, signed as the thing S is signed as and not earlier than S, has a list naming S's commit. It then counts while R stands, whatever cuts its path later.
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
  - every grant write on the commit's key hop, on each grant of the path it states for T (a descent's record grants included) and on the grant a finalize of it ends, whose `until` it is judged by: every kind, whatever its validity or order, each whole, its list inside it;
  - every making and closing part of the actor of each grant above;
  - the creation records of the thing signed as, of every member of that path and of T, and those up their record chains (record blobs, spec/wire.md §3; never a copy of the minting commit);
  - and closed: the evidence of each grant-class part in the set, for the thing it writes, along the path its own commit states.
- **Of a signature**: a stamp and a delete (spec/sync-store.md §4) each state a path, and the evidence of each is that of a commit stating it.
- Nothing else: no `keys.0` or `secrets.0` part, and no grant of a path the commit does not state.
- A commit whose evidence has not arrived is pending (spec/commits.md §4 Unjudgeable).
- **Where it is**: every thing of a path but the last is an actor, or was. So a node judging T holds the evidence in T's roster and in the permissions units T reaches (spec/sync-judgement.md §2), and a node that does not hold an actor reads its timeline from its permissions unit as one that holds it does.
- A key actor's public keys come with the grant or record that names it, so the evidence of a commit holds what its signature is checked with.
- A node keeps another thing's records and grant writes only as that thing's permissions unit, while it syncs it, and as certificates under a kept unit (spec/sync-judgement.md §2 Inside a kept unit).

## 4. Invalid deltas
An invalid delta influences nothing; a node keeps of invalid content only what the valid needs, and every role commit whole.
- A delta's writes count while it is valid. A delta that becomes invalid is un-merged (spec/crdt.md §4.6); the held valid snapshots' copies of its writes stay, as the snapshots' writes with the payload they carry (a copy of a deleted text element's creation without its char never gives the char).
- Every read is a function of the valid writes held: an invalid delta influences nothing, a sequence's order included (an element it created does not exist for ordering, spec/crdt.md §6.1), so holding its body or not changes no read.
- A record carrying no `ts` (a tombstone) carries no write.
- One dot names one write: two commits of one session with overlapping ranges on one aspect are both invalid (spec/commits.md §4).
- A signal's deltas join no state, so a validity change on one changes only which of them count (spec/history.md §7 Signals).
- **Role commits**: a node holds whole every role commit it took (spec/sync-store.md §3), whether or not a part of it applies or is valid, but for parts that are spent (spec/keys.md §9). Every unit that carries its thing's role commits carries it (spec/sync-judgement.md §2).

## 5. Forks
A **fork** is a loop of takings (§1.5) with none that takes away its own ground: people who cut each other off, none having seen the others. Nothing signed settles it, so each node reads by its own **trust set**: roles come from the rule with the trust set, which keys are current from what that reading finds valid (§5.5), and nothing below the rule feeds back into it. Sides are never merged and no side is picked for everyone: each node reports its open forks and its user may choose (§5.2).

### 5.1 Trust set
- The **trust set** is the takings a node trusts. It is the node's own: kept across restarts, carried by nothing on the wire, and shared with no other node, one of the same account included.
- A **batch** is what a node takes in handling one input (a message received, a call, a timer). What fell due while a node was closed is a batch once it opens, after all it held. After each batch the node reads all it holds under the trust set it had before it. Neither `ts`, IDs nor arrival order within one batch orders anything.
- The trust set then becomes the takings that stand in that reading. So a node's side of a fork is what it read before the fork reached it. It has none where both sides came in one batch, nor where what it read cannot defend itself against what came, as in a ring of three.
  - What fell is trusted no more: else it would stand again in a later loop beside what took it down.
  - A giving is never trusted, the giving of a trusted grant write included: else a removal would stand on the very grant it takes.
- **Own writes**: every commit a node writes unasked (addenda, rotations, re-seals, covers, snapshots) it writes on its reading after a batch.

### 5.2 Choosing
- A node reports each open fork, once per taking in it, and for each taking who would hold a role were it chosen. It lists these, and the forks its trust settled, while it holds them.
- A choice of its user names a taking of a fork, open or settled by trust. The node reads again, and where that taking is in what would be an open fork, it stands, whatever strikes it, and settling goes on; the trust set then becomes the takings that stand (§5.1). Where no open fork held it, the node first stops trusting every taking of the forks its trust settled that hold it. So an answer in an open fork withdraws no earlier one, and the asking ends. A choice is an input of every judgement letting a part in (spec/commits.md §4 Judged again): the node reads as one holding what it holds under the new trust set, and fetches what is now valid and missing like anything newly valid.
- **Its own**: the takings in a commit the node makes are chosen by making it, all as one choice. Its own are the commits it made, not those its key signed: one reaching it from outside is another party's.

### 5.3 On some side
What a node owes every side it reads from the rule worked out with nothing trusted, the **open reading**.
- An act that stands there stands on every side, and one that falls there on none; an undecided one **may** stand.
- A grant **may** give r, and a content part **may** be valid, where it does with each undecided act read as helps it, at each place a rule reads the act: a giving as standing; a taking or a finalize as fallen where it takes or strikes, but a lowering as standing where it answers an earlier act (§2.1) or upholds an own cover (§2.6). It **surely** does where it does with each read the other way. A path does by its grants; the re-grant (§2.5) and addenda (§2.3) are read so too.
- **Two and two**: acts that never stand together give nobody a role. A grant is **contested** where a record or a standing giving gives it, an undecided taking is on it, and an undecided taking rests on it; so is the close of a thing holding one, as if a grant of its own. On each side either one of the undecided takings on it stands, or none does. So what is asked **may** be only where, for each contested grant, it may in one of these two cases, asked whole there: a path all its grants together, a role by whole paths.
- Such a case is the open reading, settled on (§1.5) from what the case says, but:
  - a taking does not fall for being struck, as trust alone may hold it up (§1.5, 2). Only of two that strike each other, each whatever gives to the other, does one fall where the other stands;
  - a taking that strikes an act its own grants come from is not settled as standing, as it could have fallen for that;
  - where one of several takings stands, not known which, what each of them would fell falls, and what each of them would take is taken;
  - a case in which an act both stands and falls, or all those takings fall though one stands, is no side.
- This may still be wider than the sides are, and never narrower. A role read so from sides that differ in more than one contested grant is possible.
- A node judges by this a thing it keeps in a blind store (spec/sync-store.md §3 Readings), and which keys are spent (spec/keys.md §9).

### 5.4 Pending
- A node holds **pending** each thing it reads, by its reading or by what may be (§5.3), on which an act is undecided in its reading, and each thing on which a pending thing holds, or may hold, a role (its record grant among them); never an own thing (spec/permissions.md §1.2).
- It keeps a pending thing as one kept in a blind store (spec/sync-set.md §2), its role there the best it may have, and keeps its keys. It writes, rotates and re-seals nothing there, and every API read or write of it fails as pending, until no act that made it so is undecided.

### 5.5 Keys on a side
- Every rule of spec/keys.md is read in the node's own reading. So each side has its own keys, of the forked thing and of all it reads (spec/keys.md §1, §4), and what came under another side's keys waits for that side (spec/keys.md §10 Another side's). A node that takes a side rotates as at any removal it learns of.
- A node of one side holds and hands on the other side's role commits as its own (§4).

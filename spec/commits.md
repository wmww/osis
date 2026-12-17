# Commits
> Summary: What a commit is and how a node takes it in: the header, the kinds (content, role, snapshot, ephemeral, relay-only), dot forms, verification, judging each delta alone, pending and its storage, unjudgeable commits and parts outside the node closure, applying, order independence, acts on a verdict.

**Principle:** a commit is one signed, atomic set of deltas, each judged alone.

## Properties
- **Each delta alone**: a fault of one delta never refuses another or the commit's header.
- **Nothing waits for a part**: a part a node lacks or cannot read yet holds back neither the header nor the other parts.
- **Bounded by its sources**: what a peer makes a node keep pending is bounded per source, never by evicting another source's.

## 1. Header
A commit is a signed header listing one delta per aspect it touches. Encoding: spec/wire.md §4.
- Fields:
  - format version (spec/versioning.md §1);
  - the **author**: the tid of the thing the commit is signed as, and the ID of the key actor that signs it where it is not the one that thing's creation record names (spec/permissions.md §1.2);
  - the **paths**: for each thing it writes, the path it is written along, and its one purge author (spec/history.md §2). One path in the clear where every thing's is read off it, else the split form: the purge author in the clear and each thing's path sealed to the nodes that judge that thing (spec/wire.md §4 field 2). A write is never refused or split for its paths: one commit may write things its author reaches through different holders;
  - kind, content or role (§2), and whether it is a snapshot;
  - `ts` (spec/crdt.md §2.2) and the dot form, commit or session (§3);
  - the aspect list: per touched `(tid, ak)`, its counter range `[lo, hi)`, purge-by (spec/history.md §2), optional `expires` (spec/history.md §9), the delta hash of its one delta and, for a durable signal's delta, optionally the fire it `replaces` (spec/history.md §7);
  - for a role commit, its basis and what it holds beside it (§2), the keys it supersedes (spec/keys.md §1), its ends: the actors whose grants it may take down, and whether it closes its thing, the marks of the grants it writes and, for a leave, what it opens (§2);
  - optional purge request (spec/history.md §8) and optional `undoes: commit ID` (spec/history.md §14);
  - a 16-byte random blind (spec/crypto.md §4 Path entry);
  - for a role commit lowering by an explicit write, its list (spec/validity.md §1.7 List);
  - whether it is ephemeral or relay-only (§2);
  - for a snapshot, the own-cover mark (spec/validity.md §1.7 Own cover);
  - the signature (spec/crypto.md §2).
- **One path**: where every thing's path reads off one `Path` (spec/wire.md §4 field 2), a writer MUST use that form, unless it would tell a reader of one thing written a fact of another's roster (spec/permissions.md, Who sees the roster). It would for a thing T one hop past the path's last listed thing, unless every reader of each other thing W written reads T's last grant already: T's key derives from W's (spec/keys.md §2), or T's last hop is by record grants and W's record chain holds T. Otherwise it uses the split form.
- The **header lists** (the aspect list, the purge list and a lowering's list) are each inline, or a link to a chunk tree of their canonical bytes when above `CHUNK_THRESHOLD` (spec/data-model.md §6); those blobs go under every unit the commit's blob goes under (spec/sync-judgement.md §1). A writer refuses a commit whose aspect list would go by link while it carries a `created.0` delta on its author.
- **Commit ID** = BLAKE3 of the canonical header without the signature; the signature is over the commit ID (spec/crypto.md §2).
- **Delta** bytes: spec/crdt.md §3. **Delta hash** = `kdf("delta", dedup secret of tid, delta bytes)` (spec/crypto.md §5).
- **Size**: a delta pages (spec/crdt.md §8; a relay-only commit's never do, §2); each header list is at most `MAX_LIST_BYTES`; the whole commit, its paged deltas' roots included, would fit one blob of `MAX_BLOB` (spec/data-model.md §6), or the writer refuses it.

## 2. Kinds
A commit is of one kind; a commit spanning several is bad input (§4 Header faults).
- **Content commit**: no delta on a role aspect (spec/data-model.md §9).
- **Role commit**: deltas on role aspects only.
  - No delta of a role commit has an `expires`; their retention is fixed (spec/history.md §2), and no purge request names them.
  - A role commit whose one part is a `keys.0` that adds nothing is a **statement**: it changes nothing and shows that the things of its path are used on its thing (spec/sync-judgement.md §2 Logs). It names no role commit, in either list below, and none names it.
  - A role commit writes **one thing**. Role changes on several things are several commits, made together in one transaction at the writer and arriving one by one; each stands without the others. A node holding only some of them reads the roles those give.
  - It carries any number of grant writes, each judged alone (spec/validity.md §1), and at most one list, that of every lowering it makes (spec/validity.md §1.7 List).
  - **Basis**: it names role commits of its thing that its writer held: those valid in the writer's reading, and resting on ends that all stand there, that no other such commit's basis reaches.
    - A commit **rests on** the ends among itself and the commits its basis reaches. An **end** is a commit whose header names an end or says it closes. It **stands** in a reading that applies each of these, or in which one applies nothing only because the grant gave no more than it leaves already: two ends of one grant both stand.
    - **Held beside**: it also names the role commits of its thing with a grant-class part applied in its writer's reading that its basis may not reach, one of them resting on an end that fell: those that nothing it names, in either list, reaches by either list. A commit rests on nothing through this list.
    - **Its ends are in its header**: the header names each actor whose grant the commit may take down (a removal, a lowering, a finalize, a self-removal) and says whether it closes its thing. The header ends them, with or without the `roles.0` part: each is judged as its kind (spec/validity.md §1.3) from the header, its path and the grants held: a self-removal where the path ends at the actor, explicit where the commit carries a list, else a finalize. The part says only what a lowering leaves: while it is not held the actor is read as holding nothing, and nothing is erased on it (spec/keys.md §13).
    - A write on the grant of an actor the header does not name ends nothing: where it would take that grant down in a reading, it applies nothing there.
    - **Marks**: the header carries one mark for each grant its `roles.0` part puts, `kdf("grant mark", m, the header's blind, the actor as `roles.0` keys it)`, `m = kdf("mark secret", the grant's secret)` (spec/permissions.md §2.2 `secret`), in ascending order. It binds the actor: a secret is known to every reader of the thing, and by itself would let any of them claim a grant. A removal's entry that says retain (spec/permissions.md §2.2) puts no grant and has no mark. A mark shows nothing to a node that lacks the secret; one that holds a grant part of an actor knows by it every role commit of the thing that writes a grant of that actor, held with its part or without. Marks of one actor in different commits do not link.
      - A commit **may have put** what it marks, as far as headers say, where every grant of the path it states lets grant just before it (spec/validity.md §1.1) and it is valid judged as content (spec/validity.md §2) that needs admin where its path gave that, else sync: nothing one removed dates back may have.
    - **Opens**: a **leave** is a self-removal that removes its grant. Its header carries each mark secret `m` of that grant that opens a mark it reaches and, where a key actor leaves, that actor's public keys, which hash to the ID it ends. It carries no mark: one that does is bad input. A self-removal that leaves a grant carries none of this and is a role commit as any other, judged by its parts, its key actor shown as any that signs one (spec/sync-judgement.md §2 Logs).
      - A secret **opens** a mark that is made of it, the marked header's blind and the actor ended, of a role commit of the thing that the leave reaches by what each names, in either list, and that is ordered before it. A leave is pending while one of its secrets opens none.
      - A leave is judged by headers alone, at a node holding the thing as at one following it. A key actor's key hop is held where it opens a mark, whatever the marked commit's part grants. A thing's leave is judged besides by the path it states.
      - It leaves the grant of the last commit it opens a mark of that may have put it, and where there is none ends nothing and gives nothing. It gives (spec/validity.md §4) where no held end of that actor lies between that commit and the leave. The commit that carries the mark may itself name the actor as an end: a lowering by another leaves a grant to leave.
      - So nobody's leave gives that no granter's header named, nor one whose granter's removal leaves that header out; a party leaves once per grant written to it, and a leave shows nobody what the actor held.
    - A `roles.0` part that removes an actor its header does not name, or that writes nothing of one it names, and an `actor.0` part that writes false where the header does not say it closes, or true where it does, is bad input; the header's ends stand all the same. A part that puts a grant whose mark its header lacks puts nothing.
    - So a role commit held without its part stops nobody. One naming no end is known to end nobody: it grants, and whom it grants is not boxed yet. One naming ends says whom.
    - A node hands a role commit on only with what both lists name (spec/sync-judgement.md §2), and one received, whatever carries it, is pending until that is held. So whoever holds a key record holds every removal its writer held applied, whatever that removal rests on.
  - A grant of read or above carries the grantee's boxes; a write taking an actor below read carries a rotation where its author may make one (spec/keys.md §5). Other rotations and re-seals change no grant.
- **`created.0`** is carried by a thing's first durable commit, of either kind. A commit whose only deltas are `created.0`, none expiring, is a role commit. A snapshot or ephemeral commit never carries it. A durable commit's `created.0` part MUST be exactly one minting of the record (a write setting the thing's record, typed by the `creation` struct, spec/data-model.md §9), nothing else; otherwise that delta is bad input (§4).
- **Snapshot**: a content commit marked so, whose deltas each stand for an aspect's state (spec/crdt.md §8), with no writes of its own and empty counter ranges (spec/sync-compaction.md §1).
  - Its writer may write the aspect; a receiver judges it as any delta of its author, and a snapshot failing that gives nothing (spec/validity.md §2).
  - No role aspect is snapshotted: the role timeline walks every grant write (spec/validity.md §1), and keys go as they are spent (spec/keys.md §9).
- **Ephemeral commit**: a content commit marked so, writing ephemeral value aspects (`+`, spec/data-model.md §2). It holds its author's own writes (§3), or is a snapshot of one aspect.
  - Such a snapshot's delta is the writer's state of the aspect, every author's writes under their stamps, with the tables over the sources in it. It carries no write of a delta with an `expires` (spec/crdt.md §8).
- **Relay-only commit**: a commit marked so, writing ephemeral signals (`+~`) in commit form, its deltas laid out as a snapshot's with empty tables. Its deltas never page (each must fit a blob alone; one linking a page is bad input), and it carries no `undoes` and no delta with an `expires`.
- Both of these:
  - carry no creation record: their things' records come in durable commits, and a part on a thing whose record is not held waits for it (§4);
  - give every delta purge-by `writer`, carry no purge request and no list by link; their large values are chunk trees (spec/data-model.md §6), and an ephemeral commit's deltas page as a durable commit's (spec/crdt.md §8);
  - never join durable state: an ephemeral commit is held in memory only (spec/sync-compaction.md §2 Holding), a relay-only one is delivered and never held (spec/sync-compaction.md §2 Relay-only commits);
  - are verified, judged and applied as the durable commit of their kind (§4).
- **Markers and kinds**: every part's AK has the markers (spec/data-model.md §2) its commit takes: `+.` in an ephemeral commit, `+~` in a relay-only one, no `+` in any other (a **durable** commit), and no `~` in a durable snapshot. Only a durable signal's part, in a durable commit, has a `replaces`. A writer MUST NOT write any other part, and a receiver drops one alone (§4 Judged alone).

## 3. Dot forms
A commit's writes take dots in one of two forms.
- **Commit form**: dots `(commit ID, index)`, unlinkable across commits. Any content commit may use it. A commit signed by a key actor more than one party may hold (a link's) or as a thing with several key actors MUST use it, and every role commit and every snapshot MUST use it.
- **Session form**: dots `(Session(author, nonce), counter)` (spec/crdt.md §2.1), counters per (aspect, session), contiguous from 1; the header carries the 16-byte nonce. A session is its author's whatever paths its commits state. Other content commits with own writes use it, durable and ephemeral alike; on any other kind it is bad input.

## 4. Verification and application
A node verifies a commit's header once, then judges, holds and applies each delta on its own.

### Verification
- A commit's signature MUST verify under the key of the key actor the `author` field names, else its author's record's, as the grant or record naming it holds it. Receivers dedup by commit ID.
- Each **delta** is judged on its own, along the path its commit states for its thing (spec/permissions.md §1.4 Path, spec/validity.md §2). An invalid delta is un-merged alone (spec/crdt.md §4.6); the commit's other deltas stand.
- Two commits of one session whose counter ranges on one aspect overlap are both invalid, but for their `created.0` deltas.
- A commit blob whose clear prefix disagrees with its header (its class, the expiry of the deltas it lists, spec/wire.md §5) is bad input; while the header's lists are not resolved its expiry is not judged (Copies).

### Judged alone
A fault of the header or signature refuses the commit, in any copy; each delta is judged by itself, from the signed header, its bytes and held data, and its fault never refuses another delta.
- **Header faults**: besides its layout's own (spec/wire.md §4), a header is bad input when it holds:
  - a role aspect in a content commit, or any other but `created.0` in a role commit (§2);
  - `created.0` in a snapshot, an ephemeral or a relay-only commit;
  - a snapshot of a role aspect;
  - a role commit writing more than one thing, or naming an end or carrying a mark without a `roles.0` aspect, or a close without an `actor.0` one;
  - a role, `addenda.0` or `purge.0` aspect whose purge-by is not its fixed one (spec/history.md §2 Fixed retention), or `expires` on one;
  - an `expires` not after the commit's `ts`;
  - a content snapshot's delta without fixed retention whose purge-by is not `writer`;
  - purge on replace on a delta of a snapshot or role commit, of a signal or of an aspect of fixed retention;
  - `expires` or a purge item on a role commit;
  - a purge item naming a thing on which the commit has no `purge.0` delta;
  - a purge item naming a role aspect;
  - a purge item on `created.0` by commit;
  - a lowering's list outside a role commit.
- **Path entries**: a split commit's entry for a thing T (spec/wire.md §4 `Split`) that its committed key does not open, whose plaintext is no padded path list, whose list breaks a `Path`'s rules, lists T other than last, or whose members leave out the purge author, leaves T's parts holding nothing, as bytes not matching their delta hash, at every reader of T alike.
- Bytes that do not match the header's delta hash, or a part index naming no aspect, are not that delta: dropped, and any copy matching the hash is taken as if they never came. A blob holding nothing else is bad input.
- A part whose markers its commit does not take (§2 Markers and kinds) is dropped as bytes not matching their header entry.
- A delta that matches may itself be bad input. It never applies, and nothing marks it, so it is judged again if it comes again. It is bad input when:
  - it does not decode;
  - a `created.0` delta that is not one minting of its record, or that does not expire at its record's `expires` (spec/history.md §11);
  - a `roles.0` write inside an entry it did not create, or an entry it creates that is no grant of the form spec/data-model.md §9 gives; a `keys.0` or `secrets.0` part that does anything but add (spec/keys.md §1);
  - a value held unchunked that spec/data-model.md §6 chunks;
  - a page not framed for the delta: another salt than its link bears, another expiry than the delta's or another class than its commit's (spec/wire.md §5);
  - a carried write stamped after its commit.
- A blob holding only such deltas, none of its parts waiting for a page or parked, is bad input, but for a role commit naming an end: it is taken as its header alone. A delta waiting for a page or parked, or whose commit pends, is judged when that wait ends.

### Pending
A commit is **pending**, not applied and counted as not received, while it cannot yet be judged as a whole.
- It is pending exactly while:
  - it is parked (spec/versioning.md §2);
  - its `ts` is more than `MAX_DRIFT` ahead (spec/crdt.md §2.2);
  - a header list given by link is not resolved;
  - it is unjudgeable (Unjudgeable);
  - it is a role commit that lacks one its basis names, or one it holds beside (§2 Basis): a name of a commit held that is no role commit of its thing is of one lacking;
  - it is set aside (Set aside).
- It is judged again exactly when an input of what keeps it pending moves (Apply, Judged again): what it awaits arriving or becoming known, the clock reaching its `ts` less `MAX_DRIFT` or a delta's expiry, what is gone on a thing it writes, or the node's store being opened (an upgrade may read a parked one; one set aside is judged again only then).
- A pending commit is as if it had not arrived: a deletion decided meanwhile stands, and the deleted body counts as never received (spec/history.md §10) until fetched again. Each part of it past its expiry goes as a waiting part past its expiry (spec/history.md §9).
- A node's own commit never pends once applied: a part of it that turns unjudgeable there counts as its own invalid part (spec/history.md §10).
- **Copies**: a pending commit's deltas are checked against their hashes before it is stored, except while its header lists are not resolved. It keeps the first copy of each delta it could not check and of a signature it could not verify. A copy that proves not to match goes, and the node judges again the copies it holds as blobs; this brings back no delta counting as never received. A copy of a part that hashes to its entry, under its thing's record held or the record the part carries, replaces a stored first copy of that slot that does not.
- A node holding a blob it opened before the header's lists resolved opens it again once they do; until then it carries no part of the commit.

### Pending storage
A pending commit, or a held part that waits, is kept exactly while a carrier the node holds would bring it again.
- A commit's **carriers** carry each of its parts that a unit the node syncs may require (Outside the node closure), whether the commit pends or applied. They are:
  - an entry under a unit in the node's store whose blob opened as the commit, from when the commit is taken from it until it leaves the store;
  - a blob that opened as the commit, while a source's stream shows an entry of it (spec/sync-judgement.md §4 What a source holds) and serves that entry's unit whole: not one whose showing stands still on a connection up (the unit left there and not joined again, spec/sync-opens.md §5 Positions), its deletions untold;
  - the node's own write, while it holds it; the memory lane, for a memory commit.
- A pending commit nothing carries at the end of a storage transaction counts as never received until a carrier brings it again: a copy taken from no carrier, one whose last carrier went, a part that waits again once its entry left.
- A waiting part its commit's carriers do not carry counts as never received once every pass under way as it came to wait, or as the minting that left it uncarried arrived, has ended (spec/history.md §12 Judged at the end of the pass).
- **Records**: a record a record blob carries (spec/wire.md §3) is learned only while something awaits it (a commit or part pending for it, a strong to it from a thing of the node closure, spec/sync-set.md §2, or a locator being redeemed naming it, spec/sync-set.md §4), or while it is on the record chain of one learned so. A record blob's other records pend with the entry as their carrier.

### Unjudgeable
A commit or part is **unjudgeable** while its evidence (spec/validity.md §3 Evidence of a commit) has not arrived; it is never judged invalid for missing evidence.
- A commit is unjudgeable while: the `created.0` record of the thing it is signed as is unknown; its key hop (spec/permissions.md §1) is neither that record's nor has a grant write on it, its part held, ordered before the commit (spec/validity.md §1), nor is opened by its own header (§2 Opens); a secret it opens opens no mark; or every held part of it is unjudgeable.
- A held part is unjudgeable while its thing's path entry (a split commit's) opens under no key the node holds; while its thing's record, a record on its thing's chain (spec/permissions.md §1), or the record of a thing its stated path lists or one up that thing's record chain is unknown; or while a grant of its stated path is no record grant and no held grant write on it, not itself unjudgeable, is ordered before the part.
- **A path ends** where it gives nothing. The records and grants of a stated path are waited for in its order, from its key hop. At the first thing listed (the thing signed as among them) on which the path so far gives no role just before the commit, in the node's reading and on every side of a fork it holds, the part waits for nothing more: it is judged with what there is, and is invalid. A path gives a role on a thing where a part on it needing no more than sync would be valid (spec/validity.md §2). So neither what pends nor what is served says whether a grant exists that the author had no role to reach. The part is judged again when what it ended on moves, and may then wait for the rest.
- An unjudgeable commit pends with its unjudgeable parts and its signature's verdict, and is judged again when what it awaits arrives; it may then await the next. A part of an applied commit that is unjudgeable waits alone, under Pending storage, counted as not received.
- **Undecided**: a part, or an end, is undecided while a role commit held without its `roles.0` part may change how it is judged:
  - one that fails, by an end, no finalize, that applies on a grant of its path, where that end's header carries a mark: one with none leaves nothing;
  - one that fails, or a finalize, or a may-grant grant that applies, by a commit on a thing of its path, ordered before it, that carries a mark (§2 Marks) of the actor of a grant of the path, of the grant a finalize ends or of the actor a may-grant grant adds: where that commit may have put it (§2 Marks), or is itself undecided so.
  A commit that carries no mark of those actors is no reason: a grant nobody has used leaves nothing undecided.

  It applies nothing meanwhile, but is not judged invalid: its body is kept and no entry of it deleted, and the keys its commit makes are frozen (spec/keys.md §1).
- The node opens the boxes of a role commit whatever its verdict, for reading alone (spec/keys.md §12).

### Outside the node closure
Content applies only on things the node holds whole.
- A node holds a thing **whole** when it holds it read in the node closure, or is leaving it (spec/sync-set.md §2-§3), or holds a retained copy (spec/keys.md §13 Retain); not kept in a blind store.
- On a thing not held whole only its roster and evidence apply (spec/history.md §12 What a held thing needs). Content on a thing the node does not read applies nothing, whatever opened it.
- A received part of any other aspect on such a thing is unjudgeable until the node holds the thing whole: it waits under Pending storage, counted as not received, and applies once it does.
- It is carried only while a unit the node syncs may require it as the node judges that set (spec/sync-judgement.md §3 must-hold). Once the node holds the thing's minting, a thing neither held whole nor kept in the node closure in a blind store (a fork pending among them, spec/validity.md §5.2) is in the scope of no unit it syncs, so nothing carries the part, whatever carries its commit (Pending storage). Until then it is carried as its commit is.
- Within a storage transaction the node closure is judged as the transaction leaves it: what comes to be held whole wakes its waiting parts, judged again in that transaction until nothing more enters.
- A node's own commits apply at once: one writing outside the node closure as the transaction leaves it refuses the transaction (spec/sync-set.md §2 Writing).

### Apply
A node applies in one storage transaction every part it holds that does not wait, and fires listeners after.
- A held **part waits** while a page of it is not held (spec/crdt.md §8), or it is parked (spec/versioning.md §2). No part waits for a key record or a role: what a node opened it judges.
- Nothing waits for a part, the header included. A waiting part waits alone, counts as not received and joins when its wait ends. A delta the node does not hold (stripped, in a section it does not open, never come) is absent: the commit reads as one without that body. Chunk blobs of large values are not waited for.
- A commit with no part held, or whose every held part waits, applies as its header alone, counting as a commit on each aspect its header lists; one whose every held part is unjudgeable pends.
- A delta of an applied commit arriving later (a blob holding more parts than the node applied) is joined on arrival; a blob holding fewer changes nothing.
- Role commits are applied before content.
- **Order independence**: which parts apply is a function of the data held, never of arrival order.
- **Judged again**: every judgement letting a part in (Unjudgeable, Outside the node closure, its waits, its validity) is judged again whenever an input it reads moves, an input becoming known included: a part let in leaves once its judgement turns, as it would wait or be refused arriving then. An unknown input reads as absent (a record not known leaves what needs it unjudgeable) until it is known. Which parts apply is the least set closed under these rules, whatever came first.
- A transaction that fails or is refused leaves the node as it was, waits included: nothing comes due for what only it brought.
- **No local error from peer bytes**: whatever bytes a peer sends, a node applies them by these rules or judges them bad input or invalid (each a function of the held set), and goes on.
- **Set aside**: a node's own failure to read or apply (a damaged store, a bug) is never a judgement on the commit. A received commit whose application fails so, other than by a failing store read or write (the transaction is tried again), is set aside: kept pending, judged again only at the next open, and reported to the app. It never fails another commit's application, even one bringing what it waited for, which applies without it. Other work failing so (a timer, a record learned) is likewise left until the next open and reported.

### Acts on a verdict
A verdict is a function of what the node holds, so it may change as evidence arrives; nothing tells partial evidence from complete.
- Taken at once: applying and reading, logging, relaying, listeners, dropping a body judged invalid, dropping its own body as covered, and compacting.
- Taken only at the end of a complete pass of each unit the verdict's inputs are under (spec/sync-status.md §1), begun after the verdicts it rests on last turned: a delete at a peer resting on a verdict (spec/sync-judgement.md §4 Deletes). An input moving that turns no verdict holds back no act.

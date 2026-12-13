# Commits
> Summary: What a commit is and how a node takes it in: the header, the kinds (content, role, snapshot, ephemeral, relay-only) and storage classes, dot forms, verification, judging each delta alone, pending and its storage, unjudgeable commits and parts outside the node closure, applying, order independence, acts on a verdict.

**Principle:** a commit is one signed, atomic set of deltas, each judged alone.

## Properties
- **Each delta alone**: a fault of one delta never refuses another or the commit's header.
- **Nothing waits for a part**: a part a node lacks or cannot read yet holds back neither the header nor the other parts.
- **Bounded by its sources**: what a peer makes a node keep pending is bounded per source, never by evicting another source's.

## 1. Header
A commit is a signed header listing one delta per aspect it touches. Encoding: spec/wire.md §4.
- Fields:
  - format version (spec/versioning.md §1);
  - the **author**: the tid of the thing the commit is signed as, and the signing key where it is not the one that thing's creation record holds (spec/permissions.md §1);
  - the **paths**: for each thing it writes, the path it is written along, and its one purge author (spec/history.md §2). One path in the clear where every thing's is read off it, else the split form: the purge author in the clear and each thing's path sealed to the nodes that judge that thing (spec/wire.md §4 field 2). A write is never refused or split for its paths: one commit may write things its author reaches through different holders;
  - kind, content or role (§2), and the compaction-snapshot marker;
  - `ts` (spec/crdt.md §2.2) and the dot form, commit or session (§3);
  - optional `expires` (spec/history.md §9);
  - the aspect list: per touched `(tid, ak)`, its counter range `[lo, hi)`, purge-by (spec/history.md §2), the delta hash of its one delta and, for a durable signal's delta, optionally the fire it `replaces` (spec/history.md §7); per thing written (by a role commit: whose `keys.0` or `secrets.0` it writes), the write epoch its section there is sealed under (spec/wire.md §4 field 7);
  - optional purge request (spec/history.md §8) and optional `undoes: commit ID` (spec/history.md §14);
  - a 16-byte random blind (spec/keys.md §6 Names, spec/crypto.md §4 Path entry);
  - for a role commit lowering by an explicit write, the frontier (spec/validity.md §1.7 Frontier);
  - optional ephemeral marker: ephemeral or relay-only (§2);
  - for a compaction snapshot, the own-cover mark (spec/validity.md §1.7 Own cover);
  - the signature (spec/crypto.md §2).
- **One path**: where every thing's path reads off one `Path` (spec/wire.md §4 field 2), a writer MUST use that form, unless it would tell a reader of one thing written a fact of another's roster (spec/permissions.md, Who sees the roster). It would for a thing T one hop past the path's last listed thing, unless every reader of each other thing W written reads T's last grant already: T's current read epochs derive from W's (W on their derivation list, spec/keys.md §3 Derived epochs), or T's last hop is by record grants and W's record chain holds T. Otherwise it uses the split form.
- The aspect list, purge list and frontier are each inline, or a link to a chunk tree of their canonical bytes when above `CHUNK_THRESHOLD` (spec/data-model.md §6); those blobs go under every unit the commit's blob goes under (spec/sync-judgement.md §1). A writer refuses a commit whose aspect list would go by link while it carries a `created.0` delta on its author.
- **Commit ID** = BLAKE3 of the canonical header without the signature; the signature is over the commit ID (spec/crypto.md §2).
- **Delta** bytes: spec/crdt.md §3. **Delta hash** = `kdf("delta", dedup secret of tid, delta bytes)` (spec/crypto.md §5).
- A commit may touch any things, of any reader sets.
- **Size**: a commit is one blob (spec/sync-judgement.md §1). A delta pages (spec/crdt.md §8; a relay-only commit's never do, §2); each header list is at most `MAX_LIST_BYTES`; the whole commit, its paged deltas' roots included, fits `MAX_BLOB` (spec/data-model.md §6), or the writer refuses it.

## 2. Kinds
A commit is of one kind; a commit spanning several is bad input (§4 Header faults).
- **Content**: deltas on aspects that are not role-class.
- **Role**: deltas only on role-class aspects (spec/data-model.md §9).
  - Role commits MUST NOT carry `expires`; their retention is fixed (spec/history.md §2), and no purge request names them.
  - A role commit carries any number of grant writes, each judged alone (spec/validity.md §1), on things whose paths all read off its one `Path` (a `Split` is bad input there, spec/wire.md §4 field 2), and at most one frontier, the list of every lowering it makes (spec/validity.md §1.7 Frontier).
  - A grant carries the grantee's `secrets.0` boxes; a lowering carries the rotation it requires where its author may rotate (spec/keys.md §13 Rotation duties). Other rotations, re-seals and `keys.0` writes change no grant; any of them may cover many things.
- **`created.0`** is carried by a thing's first durable commit, of either kind. A commit whose only deltas are `created.0` and that does not expire is a role commit. A compaction snapshot or ephemeral commit never carries it. A durable commit's `created.0` part MUST be exactly one minting of the record (a write setting the thing's record, typed by the `creation` struct, spec/data-model.md §9), nothing else; otherwise that delta is bad input (§4).
- **Compaction snapshot**: content or role kind with the compaction-snapshot marker, snapshot deltas (spec/crdt.md §8), no own writes and empty counter ranges (spec/sync-compaction.md §1).
  - Its writer may write the aspect (admin for `keys.0` and `secrets.0`); a receiver judges it as any delta of its author, and a snapshot failing that gives nothing (spec/validity.md §2).
  - `roles.0` is never snapshotted: the role timeline walks every grant write (spec/validity.md §1).
- **Ephemeral commit**: a commit with the ephemeral marker, writing ephemeral (`+`) aspects (spec/data-model.md §2). It is a content commit of its author's own writes (§3), or an **ephemeral snapshot**: a compaction snapshot of one `+` aspect.
  - An ephemeral snapshot's delta is the writer's state of the aspect, every author's writes under their stamps, with the tables over the sources in it. It carries no write of a delta with an `expires` (spec/crdt.md §8), and, of `secrets.0`, no record at an epoch its writer has not verified (spec/keys.md §9 Established and current).
- **Relay-only commit**: a commit with the relay marker, writing ephemeral signal (`+~`) aspects in commit form, as snapshot deltas with empty tables. Its deltas never page (each must fit a blob alone; one linking a page is bad input), and it carries no `expires` and no `undoes`.
- Both ephemeral forms:
  - carry no creation record: their things' records come in durable commits, and a part on a thing whose record is not held waits for it (§4);
  - give every delta purge-by `writer`, carry no purge request and no list by link; their large values are chunk trees (spec/data-model.md §6), and an ephemeral commit's deltas page as a durable commit's (spec/crdt.md §8);
  - never join durable state: an ephemeral commit is held in memory only (spec/sync-compaction.md §2 Holding), a relay-only one is delivered and never held (spec/sync-compaction.md §2 Relay-only commits);
  - are verified, judged and applied as the durable commit of their kind (§4).
- **Storage class**: an aspect's storage class is given by its AK's markers (spec/data-model.md §2), alike at every node. A part is on the wrong class when it is on:
  - an AK that is not an ephemeral aspect (`+` and `.`) in an ephemeral commit that is not relay-only;
  - an AK that is not an ephemeral signal (`+` and `~`) in a relay-only commit;
  - an AK with `+` in a durable commit;
  - a signal AK in a compaction snapshot that is not relay-only;
  - an AK other than a durable signal (`~` without `+`), or a commit with an ephemeral marker, with `replaces`.

  For such a part: a writer MUST NOT write one, and a receiver drops it alone (§4 Judged alone).

## 3. Dot forms
A commit's writes take dots in one of two forms.
- **Commit form**: dots `(commit ID, index)`, unlinkable across commits. Any content commit may use it. A thing whose keys more than one party may hold (a link key, a thing with several key grants) MUST use it, and every role commit and every compaction snapshot MUST use it.
- **Session form**: dots `(Session(author, nonce), counter)` (spec/crdt.md §2.1), counters per (aspect, session), contiguous from 1; the header carries the 16-byte nonce. A session is its author's whatever paths its commits state. Other content commits with own writes use it, durable and ephemeral alike; on any other kind it is bad input.

## 4. Verification and application
A node verifies a commit's header once, then judges, holds and applies each delta on its own.

### Verification
- A commit's signature MUST verify under its signing key (the key the `author` field names, else its author's record's key). Receivers dedup by commit ID.
- Each **delta** is judged on its own, along the path its commit states for its thing (spec/permissions.md §1.4 Path, spec/validity.md §2). An invalid delta is un-merged alone (spec/crdt.md §4.6); the commit's other deltas stand.
- Two commits of one session whose counter ranges on one aspect overlap are both invalid, but for their `created.0` deltas.
- A commit blob whose clear prefix disagrees with its header (its expiry, spec/sync-store.md §1) is bad input.

### Judged alone
A fault of the header or signature refuses the commit, in any copy; each delta is judged by itself, from the signed header, its bytes and held data, and its fault never refuses another delta.
- **Header faults**: besides its layout's own (spec/wire.md §4), a header is bad input when it holds:
  - an aspect of the wrong class for its kind (§2; `created.0` fits either kind);
  - `created.0` in a kind without own writes or with the ephemeral marker;
  - a role compaction snapshot of `roles.0`;
  - a role-class, `addenda.0` or `purge.0` aspect whose purge-by is not its fixed one (spec/history.md §2 Fixed retention), or `expires` beside such an aspect;
  - a content compaction snapshot's delta without fixed retention whose purge-by is not `writer`;
  - `expires` or a purge item on a role commit;
  - a purge item naming a role-class aspect;
  - a purge item on `created.0` by commit or by author;
  - more than `MAX_AUTHOR_ITEMS` purge items by author;
  - a frontier outside a role commit.
- **Path entries**: a split commit's entry for a thing T (spec/wire.md §4 `Split`) that its committed key does not open, whose plaintext is no padded path list, whose list breaks a `Path`'s rules, lists T other than last, or whose members leave out the purge author, leaves T's parts holding nothing, as bytes not matching their delta hash, at every reader of T alike.
- Bytes that do not match the header's delta hash, or a part index naming no aspect, are not that delta: dropped, and any copy matching the hash is taken as if they never came. A blob holding nothing else is bad input.
- A part on the wrong storage class (§2) is dropped as bytes not matching their header entry.
- A delta that matches and is **bad by itself** never applies; nothing marks it, so it is judged again if it comes again. Bad by itself means:
  - it does not decode;
  - a `created.0` delta that is not one minting of its record, or whose commit does not expire at its record's `expires` (spec/history.md §11);
  - a `roles.0` write inside an entry it did not create, or an entry it creates that is no well-formed grant (spec/data-model.md §9); a `keys.0` write of a keyset recording a keyset left out with no cause (spec/wire.md §7 Left out);
  - a value held unchunked that spec/data-model.md §6 chunks;
  - a page not framed for the delta: another salt than its link bears, or another expiry or class than its commit's (spec/wire.md §5);
  - a carried write stamped after its commit.
- A blob holding only such deltas, none of its parts waiting for a page or parked, is bad input. A delta waiting for a page or parked, or whose commit pends, is judged when that wait ends; its write epoch not taken in holds back no such judgement, which reads the delta alone.

### Pending
A commit is **pending**, not applied and counted as not received, while it cannot yet be judged as a whole.
- It is pending exactly while:
  - it is parked (spec/versioning.md §2);
  - its `ts` is more than `MAX_DRIFT` ahead (spec/crdt.md §2.2);
  - a header list or frontier given by link is not resolved;
  - it is unjudgeable (Unjudgeable);
  - it is set aside (Set aside).
- What its parts wait for never holds its header (Apply).
- **Examined again**: a pending commit is judged again whenever an input of what keeps it pending moves (Apply, Judged again): what it awaits arriving or becoming known, the clock reaching its `ts` less `MAX_DRIFT` or its expiry, what is gone on a thing it writes. An open is such a move for every pending commit (an upgrade may read a parked one; one set aside is examined again only then). Nothing else examines it.
- A pending commit is as if it had not arrived: a deletion decided meanwhile stands, and the deleted body counts as never received (spec/history.md §10) until fetched again. Each part of it past its expiry goes as a waiting part past its expiry (spec/history.md §9).
- A node's own commit never pends once applied: a part of it that turns unjudgeable there counts as its own invalid part (spec/history.md §10).
- **Copies**: a pending commit's deltas are checked against their hashes before it is stored, except while its header lists are not resolved. It keeps the first copy of each delta it could not check and of a signature it could not verify. A copy that proves not to match goes, and the node judges again the copies it holds as blobs; this brings back no delta counting as never received. A copy of a part that hashes to its entry, under its thing's record held or the record the part carries, replaces a stored first copy of that slot that does not.
- A node holding a blob it opened before the header's lists resolved opens it again once they do; until then it carries no part of the commit.

### Pending storage
A pending commit, or a held part that waits, is kept only while something the node holds carries it.
- A commit's **carriers** carry each part of it but one that no unit the node syncs may require (Outside the node closure). They are:
  - an entry under a unit in the node's store whose blob opened as the commit; it goes when it leaves the store;
  - a blob that opened as the commit, while a source's stream shows an entry of it (spec/sync-judgement.md §4 What a source holds) and serves that entry's unit whole: not one whose showing stands still on a connection up, the unit told outdated there (spec/sync-streams.md §4 Outdated members) or left there and not joined again served whole (spec/sync-opens.md §6 Positions), its deletions untold;
  - a stranded report taken from a Stranded message (spec/wire.md §11.2), the newest per unit, while the holder it names is a current holder of the unit's thing and the node holds that thing, whose holder keys carry the commit (spec/sync-status.md §4 Stranded). It goes when a newer one on its unit is taken, or its holder or that thing goes.
- Each carrier is a fact for as long as it holds, whether the commit pends or applied: an entry from when the commit is taken from it until it leaves the store, a showing until no such source shows the blob. A commit the node wrote is carried by that while it holds it, and a memory commit by the memory lane.
- A pending commit nothing carries at the end of a storage transaction counts as never received, until a carrier brings it again: a copy taken from no carrier, one whose last carrier went, a part that waits again (excluded, or for an epoch an arrival made it need) once its entry left. A waiting part its commit's carriers do not carry counts so once every pass under way as it came to wait, or as the minting that left it uncarried arrived, has ended (spec/history.md §12 Judged at the end of the pass).
- **Records**: a record a record blob carries (spec/wire.md §3) is learned only while something awaits it (a commit or part pending for it, a strong to it from a thing of the node closure, spec/sync-set.md §2, or a locator being redeemed naming it, spec/sync-set.md §4), or while it is on the record chain of one learned so. A record blob's other records pend with the entry as their carrier.

### Unjudgeable
A commit or part is **unjudgeable** while its evidence (spec/validity.md §3 Evidence of a commit) has not arrived; it is never judged invalid for missing evidence.
- A commit is unjudgeable while: the `created.0` record of the thing it is signed as is unknown; its key hop (spec/permissions.md §1) is neither that record's key nor has a held grant write on it ordered before the commit (spec/validity.md §1); or every held part of it is unjudgeable.
- A held part is unjudgeable while its thing's path entry (a split commit's) opens under no key the node holds; while its thing's record, a record on its thing's chain (spec/permissions.md §1), or the record of a thing its stated path lists or one up that thing's record chain is unknown; or while a grant of its stated path is no record grant and no held grant write on it, not itself unjudgeable, is ordered before the part.
- An unjudgeable commit pends with its unjudgeable parts and its signature's verdict, and is examined again when what it awaits arrives; it may then await the next. A part of an applied commit that is unjudgeable waits alone, under Pending storage, counted as not received.
- The node reads the `secrets.0` boxes of what it opened (spec/keys.md §9 Reading-only secrets).

### Outside the node closure
Content applies only on things the node holds whole.
- A node holds a thing **whole** when it holds it read in the node closure, or is leaving it (spec/sync-set.md §2-§3), or holds a retained copy (spec/keys.md §16 Retain); not kept in a blind store, nor as a stub.
- On a thing not held whole only evidence and stubs apply (spec/history.md §12 What a held thing needs). Content on a thing the node does not read applies nothing, whatever opened it.
- A received part of any other aspect on such a thing is unjudgeable until the node holds the thing whole: it waits under Pending storage, counted as not received, and applies once it does.
- It is carried only while a unit the node syncs may require it as the node judges that set (spec/sync-judgement.md §3 must-hold). Once the node holds the thing's minting, a thing neither held whole nor kept in the node closure in a blind store (a fork pending among them, spec/validity.md §5.2) is in the scope of no unit it syncs, so nothing carries the part, whatever carries its commit (Pending storage). Until then it is carried as its commit is.
- Within a storage transaction the node closure is judged as the transaction leaves it: what comes to be held whole wakes its waiting parts, examined again in that transaction until nothing more enters.
- A node's own commits apply at once: one writing outside the node closure as the transaction leaves it refuses the transaction (spec/sync-set.md §2 Writing).

### Apply
A node applies in one storage transaction every part it holds that does not wait, and fires listeners after.
- A held **part waits** while a page of it is not held (spec/crdt.md §8), it is parked (spec/versioning.md §2), or, for a valid content part, the write epoch its header names for its thing is not taken in for writes (spec/keys.md §9; an excluded one among them, spec/validity.md §5.4): a write is taken in only with the epoch it names. A content part judged invalid waits for no epoch: it is invalid whatever epoch it names. A record proves itself by its hash and comes in record blobs under no epoch, so a creation part is taken in whatever its epoch, and a role part whatever the sync epoch its role commit names: rotating needs no secret (spec/keys.md §4).
- Nothing waits for a part, the header included. A waiting part waits alone, counts as not received and joins when its wait ends. A delta the node does not hold (stripped, in a section it does not open, never come) is absent: the commit reads as one without that body. Chunk blobs of large values are not waited for.
- A commit with no part held, or whose every held part waits, applies as its header alone, counting as a commit on each aspect its header lists; one whose every held part is unjudgeable pends.
- A delta of an applied commit arriving later (a blob holding more parts than the node applied) is joined on arrival; a blob holding fewer changes nothing.
- Role commits are applied before content.
- **Order independence**: which parts apply is a function of the parts and other data held, never of arrival order or of which parts came together.
- **Judged again**: every judgement letting a part in (Unjudgeable, Outside the node closure, its waits, its validity) is judged again whenever an input it reads moves, an input becoming known included: a part let in leaves once its judgement turns, as it would wait or be refused arriving then. An unknown input reads as absent (an epoch not known is not taken in; a record not known leaves what needs it unjudgeable) until it is known. No part counts toward letting itself in: what an epoch's wait reads (role parts and records, spec/keys.md §9) never waits for an epoch, so which parts apply is the least set closed under these rules, whatever came first.
- A transaction that fails or is refused leaves the node as it was, waits included: nothing comes due for what only it brought.
- **No local error from peer bytes**: whatever bytes a peer sends, a node applies them by these rules or judges them bad input or invalid (each a function of the held set), and goes on.
- **Set aside**: a node's own failure to read or apply (a damaged store, a bug) is never a judgement on the commit. A received commit whose application fails so, other than by a failing store read or write (the transaction is tried again), is set aside: kept pending, examined again only at the next open, and reported to the app. It never fails another commit's application, even one bringing what it waited for, which applies without it. Other work failing so (a timer, a record learned) is likewise left until the next open and reported.

### Acts on a verdict
A verdict is a function of what the node holds, so it may change as evidence arrives; nothing tells partial evidence from complete.
- Taken at once: applying and reading, logging, relaying, listeners, dropping a body judged invalid, dropping its own body as covered, and compacting.
- Taken only at the end of a complete pass of each unit the verdict's inputs are under (spec/sync-status.md §1), begun after the verdicts it rests on last turned: a delete at a peer resting on a verdict (spec/sync-judgement.md §4 Deletes) and promoting a deposit (spec/sync-deposits.md §2). An input moving that turns no verdict holds back no act.

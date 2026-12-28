# Commits
> Summary: What a commit is and how a node takes it in: how it goes from a write to every node's reading, the header, the kinds (content, role, snapshot, ephemeral, relay-only), dot forms, what refuses a commit or one delta, what waits and for how long, what applies, and when a judgement is made again or acted on.

**Principle:** a commit is one signed, atomic set of deltas, each judged alone.

## Properties
- **Each delta alone**: a fault of one delta never refuses another or the commit's header. A role commit alone is nothing without its grant writes (§2 Held whole).
- **Nothing waits for a part**: any other part a node lacks or cannot read yet holds back neither the header nor the other parts.
- **Order independence**: which parts apply is a function of what a node holds, never of the order it came in.
- **Bounded by its sources**: what a peer makes a node keep pending is bounded per source, never by evicting another source's.

## How it goes
1. **Written**: a node signs a header listing one **delta** per aspect it writes, each by its hash (§1). A delta the node holds, or lacks, is that **part** of the commit.
2. **Sent**: a blob carries the header with some or all of the parts, each thing's under that thing's key (spec/sync-judgement.md §1 Bodies). So a reader of one thing may hold the header and that thing's parts alone.
3. **Checked**: a fault of the header refuses the whole commit, one of the signature that copy, and one of a part that part (§4 Judged alone).
4. **Waiting**: the commit, or a part of it, waits while what it takes to judge it has not come (§4 Unjudgeable, Pending).
5. **Judged and applied**: each part is valid or not by the path the commit states for its thing (spec/validity.md §2). All that are ready apply in one step (§4 Apply).
6. **Judged again** whenever something it was judged by moves (§4 Judged again).

## 1. Header
Encoding: spec/wire.md §4.
- Fields:
  - format version (spec/versioning.md §1);
  - the **author**: the tid of the thing the commit is signed as, and the ID of the key actor that signs it where it is not the one that thing's creation record names (spec/permissions.md §1.2);
  - the **paths**: for each thing it writes, the path it is written along, and the commit's one purge author (spec/history.md §2). One commit may write things its author reaches by different actors, and is never refused or split for its paths;
  - its kind, content or role, and whether it is a snapshot, ephemeral or relay-only (§2);
  - `ts` (spec/crdt.md §2.2) and the dot form, commit or session (§3);
  - the aspect list: per touched `(tid, ak)`, its counter range `[lo, hi)`, purge-by (spec/history.md §2), optional `expires` (spec/history.md §9), the delta hash of its one delta and, for a durable signal's delta, optionally the fire it `replaces` (spec/history.md §7);
  - optional purge request (spec/history.md §8) and optional `undoes: commit ID` (spec/history.md §14);
  - a 16-byte random blind (spec/crypto.md §4 Path entry);
  - for a role commit, its basis and what it holds beside it (§2), the keys it supersedes (spec/keys.md §1), and the actors whose revoke in it says retain (spec/permissions.md §2.2);
  - for a role commit lowering by an explicit write, its list (spec/validity.md §1.7 List);
  - for a snapshot, the own-cover mark (spec/validity.md §1.7 Own cover);
  - the signature (spec/crypto.md §2).
- **Commit ID** = BLAKE3 of the canonical header without the signature; the signature is over the commit ID.
- **Delta** bytes: spec/crdt.md §3. **Delta hash** = `kdf("delta", dedup secret of tid, delta bytes)` (spec/crypto.md §5).
- **One path**: the paths stand in the clear as one `Path` that every thing's is read off, or in the **split** form: the purge author in the clear and each thing's path sealed to the nodes that judge that thing (spec/wire.md §4 field 2).
  - A writer MUST use the first where every thing's path reads off one `Path`, unless it would tell a reader of one thing written a fact of another's grants (spec/permissions.md, Who sees the grants).
  - It would for a thing T one hop past the path's last listed thing, unless every reader of each other thing W written reads T's last grant already: T's key derives from W's (spec/keys.md §2), or T's last hop is by record grants and W's record chain holds T.
- The **header lists** (the aspect list, the purge list and a lowering's list) are each inline, or a link to a chunk tree of their canonical bytes when above `CHUNK_THRESHOLD` (spec/data-model.md §6). Those blobs go under every unit the commit's blob goes under (spec/sync-judgement.md §1). Until they have come the lists are not **resolved**.
- **Size**: a writer refuses a commit
  - with a header list above `MAX_LIST_BYTES`;
  - whose aspect list would go by link while it carries a `created.0` delta on its author;
  - that would not fit one blob of `MAX_BLOB` (spec/data-model.md §6) whole, its paged deltas (spec/crdt.md §8) counted by their roots.

## 2. Kinds
A commit is of one kind, content or role.

### Content commits
- **Content commit**: one with no delta on a role aspect (spec/data-model.md §9).
- **`created.0`** is carried by a thing's first durable commit, of either kind, as exactly one write setting the thing's record (typed by the `creation` struct, spec/data-model.md §9). A commit whose only deltas are `created.0`, none expiring, is a role commit.
- **Snapshot**: a content commit marked so, whose deltas each stand for an aspect's state (spec/crdt.md §8), with no writes of its own and empty counter ranges (spec/sync-compaction.md §1).
  - Its writer may write the aspect, and a receiver judges it as any delta of its author (spec/validity.md §2.6).
  - Never compacted, so in no snapshot: a role aspect, as the role timeline reads every grant write (spec/validity.md §1.4) and keys go as they are spent (spec/keys.md §9); `addenda.0`, each read for itself (spec/validity.md §2.3); `purge.0`, as a request goes to a node by it (spec/history.md §8).
- **Ephemeral commit**: a content commit marked so, writing ephemeral value aspects (`+`, spec/data-model.md §2). It holds its author's own writes, or is a snapshot of one aspect: the writer's state of it, every author's writes under their stamps, but for writes of a delta with an `expires` (spec/crdt.md §8). It is held in memory only (spec/sync-compaction.md §2 Holding).
- **Relay-only commit**: a commit marked so, writing ephemeral signals (`+~`) in commit form, its deltas laid out as a snapshot's with empty tables. Its deltas never page: each must fit a blob alone, and one linking a page is bad input. It has no `undoes` and no delta with an `expires`. It is delivered and never held (spec/sync-compaction.md §2 Relay-only commits).
- Ephemeral and relay-only commits carry no `created.0`, no purge request and no list by link, and give every delta purge-by `writer`. In all else they are verified, judged and applied as the durable commit of their kind.
- **Markers and kinds**: every part's AK has the markers (spec/data-model.md §2) its commit takes: `+.` in an ephemeral commit, `+~` in a relay-only one, no `+` in any other (a **durable** commit), and no `~` in a durable snapshot. Only a durable signal's part, in a durable commit, has a `replaces`. A writer MUST NOT write any other part, and a receiver drops one alone.

### Role commits
- **Role commit**: one with deltas on role aspects only, or on `created.0` alone, or a **destruction** (spec/history.md §11). None of its deltas has an `expires`; their retention is fixed (spec/history.md §2), and no purge request names them.
- It writes **one thing**. Role changes on several things, or beside content, are several commits, made in one transaction at the writer and arriving one by one; each stands without the others.
- It carries any number of grant writes, each judged alone (spec/validity.md §1.4), and at most one list, that of every lowering it makes (spec/validity.md §1.7 List).
- **Held whole**: a role commit is held only with the `roles.0` and `actor.0` parts its header lists. A blob of one that lacks such a part, or whose such part is bad input, is bad input: the commit counts as not received. So a node reads each grant write a held commit makes, and who withholds a part withholds the commit. While such a part waits (§4 Apply), the commit pends.
- A role commit names in its header the role commits its writer held, in two lists:
  - **Basis**: of its thing's role commits, those that are valid in the writer's reading and rest only on ends that stand there, less any that the basis of another of them reaches.
    - A commit **rests on** the ends among itself and the commits its basis reaches. An **end** is a commit that holds a lowering (spec/validity.md §1.1), a self-revoke or a closing part. It **stands** in a reading in which each of these does. A self-revoke that falls only for finding nothing to lower counts as standing here: two ends of one grant both stand.
  - **Held beside**: of its thing's other role commits, those with a grant-class part that applies in the writer's reading, one resting on an end that fell among them. One that seals a key to a thing actor (spec/keys.md §6) names here too the role commits its writer held, by the same two rules, on each thing that reads its thing, directly or through others. Any that one it names reaches, by either list, is left out. A commit rests on nothing through this list.
- A node hands a role commit on only with what both lists name (spec/sync-judgement.md §2), and one received pends until that is held. So whoever holds a key record holds every revoke that applied at its writer, on the thing and on what reads it.
- What a grant or a revoke does to the thing's key goes in the same commit (spec/keys.md §5, §6).

## 3. Dot forms
A commit's writes take dots in one of two forms.
- **Commit form**: dots `(commit ID, index)`, unlinkable across commits. Any content commit may use it. A commit signed by a key actor more than one party may hold (a link's) or as a thing with several key actors MUST use it, and every role commit and every snapshot MUST use it.
- **Session form**: dots `(Session(author, nonce), counter)` (spec/crdt.md §2.1), counters per (aspect, session), contiguous from 1; the header carries the 16-byte nonce. A session is its author's whatever paths its commits state. Content commits not in commit form use it, durable and ephemeral alike; on any other kind it is bad input.

## 4. Verification and application

### Verification
- A commit's signature MUST verify under the key of the key actor the `author` field names, else its author's record's, as the grant or record naming it holds it. Receivers dedup by commit ID.
- Each **delta** is judged on its own, along the path its commit states for its thing (spec/permissions.md §1.4 Path, spec/validity.md §2). An invalid delta is un-merged alone (spec/crdt.md §4.6).
- Two commits of one session whose counter ranges on one aspect overlap are both invalid, but for their `created.0` deltas.

### Judged alone
What is **bad input** is dropped, and nothing marks it: it is judged again if it comes again.
- **The commit** is bad input, in every copy, where its header has a fault. **A blob** of it is, alone, where:
  - its signature does not verify;
  - its clear prefix disagrees with the header: its class, or the expiry of the deltas it lists (spec/wire.md §5), once the header's lists are resolved;
  - it lacks a part a role commit is held whole with (§2 Held whole), or holds a bad one;
  - it holds parts, and none of them is a delta of the commit that is good or waits.
- **Header faults**: besides its layout's own (spec/wire.md §4), a header is bad input when it holds:
  - a role aspect in a content commit, or any other but `created.0` or a destruction's `purge.0` in a role commit (§2);
  - `created.0` in a snapshot, an ephemeral or a relay-only commit;
  - a snapshot of an aspect never compacted (§2 Snapshot);
  - a role commit writing more than one thing, or naming an actor whose revoke says retain without a `roles.0` aspect;
  - a role, `addenda.0` or `purge.0` aspect whose purge-by is not its fixed one (spec/history.md §2 Fixed retention), or `expires` on one;
  - an `expires` not after the commit's `ts`, or any on a role commit;
  - a content snapshot's delta whose purge-by is not `writer`;
  - purge on replace on a delta of a snapshot or role commit, of a signal or of an aspect of fixed retention;
  - a purge item naming a thing on which the commit has no `purge.0` delta, or a `purge.0` delta on a thing no item names;
  - a purge item naming a role aspect or `purge.0`;
  - a purge item on `created.0` in any commit but a destruction, or any other in a role commit;
  - a lowering's list outside a role commit.
- **No part of the commit**: bytes that do not match the header's delta hash, a part index naming no aspect, and a part whose markers its commit does not take (§2 Markers and kinds) are dropped as if they never came. Any copy matching the hash is taken.
- **Path entries**: a split commit's entry for a thing T (spec/wire.md §4 `Split`) that its committed key does not open, whose plaintext is no padded path list, whose list breaks a `Path`'s rules, lists T other than last, or whose things leave out the purge author, makes T's parts hold nothing, at every reader of T alike, as bytes not matching their hash do.
- **A delta** that matches is bad input when:
  - it does not decode;
  - it is a `created.0` delta that is not one write of its record (§2), or that does not expire at its record's `expires` (spec/history.md §11);
  - it is a `roles.0` write inside an entry it did not create, or creates an entry that is no grant of the form spec/data-model.md §9 gives; or it does not remove, or puts again, the grant of an actor whose revoke its header says retains;
  - it is a `keys.0` or `secrets.0` part that does anything but add, or that adds nothing (spec/keys.md §1);
  - it holds a value unchunked that spec/data-model.md §6 chunks;
  - it links a page not framed for it: another salt than its link bears, another expiry than the delta's or another class than its commit's (spec/wire.md §5);
  - it holds a carried write stamped after its commit.
- **No local error from peer bytes**: whatever bytes a peer sends, a node applies them by these rules or judges them bad input or invalid (each a function of the held set), and goes on.

### Unjudgeable
A commit or part is **unjudgeable** while its evidence (spec/validity.md §3 Evidence of a commit) has not arrived; it is never judged invalid for missing evidence.
- A **commit** is unjudgeable while:
  - the creation record of the thing it is signed as is not held;
  - its key hop (spec/permissions.md §1.2) is neither that record's nor has a held grant write on it earlier than the commit (spec/validity.md §1.2);
  - or every held part of it is unjudgeable.
- A held **part** is unjudgeable while:
  - its thing's path entry (a split commit's) opens under no key the node holds;
  - the creation record of its thing, of a thing its stated path lists, or of one up the record chain (spec/permissions.md §1.3) of either is not held;
  - or a grant of its stated path is no record grant and has no held grant write on it, or a thing holding one has no held making (spec/permissions.md §1.5), that is not itself unjudgeable and is earlier than the part.
- **A path ends** where it gives nothing: at the first thing listed (the thing signed as among them) on which the path so far gives no role just before the commit, in the node's reading nor on any side (spec/validity.md §5.3). The records and grants of a path are waited for in its order, from its key hop, and past that thing for none: the part is judged with what there is, and is invalid. So whether a part waits tells nobody of a grant its author had no role to reach. When what it ended on moves it is judged again, and may then wait for the rest. A path gives a role on a thing where a part on it needing no more than sync would be valid (spec/validity.md §2).
- **Outside the node closure**: a part on a thing the node does not hold whole is unjudgeable too, but for the grants and evidence it holds of that thing (spec/history.md §12 What a held thing needs). A node holds a thing **whole** when it reads it in the node closure, or is leaving it (spec/sync-set.md §2-§3), or holds a retained copy (spec/keys.md §13 Retain); not one it keeps in a blind store.
  - The node closure is judged as the storage transaction leaves it: what comes to be held whole has its waiting parts judged in that transaction, until nothing more enters.
  - A node's own commit writing outside the node closure as the transaction leaves it refuses the transaction (spec/sync-set.md §2 Writing).
- The node opens the keys a role commit seals to it whatever its verdict, for reading alone (spec/keys.md §14).

### Pending
A commit is **pending**, not applied and counted as not received, while it cannot yet be judged as a whole.
- It is pending exactly while:
  - it is parked (spec/versioning.md §2);
  - its `ts` is more than `MAX_DRIFT` ahead (spec/crdt.md §2.2);
  - a header list given by link is not resolved;
  - it is unjudgeable;
  - it is a role commit that lacks one its basis names, or one it holds beside (§2). A name of a held commit that is no role commit, or one of a thing its own does not reach (spec/sync-judgement.md §2 Reach), is of one lacking;
  - it is a role commit whose `roles.0` or `actor.0` part waits (Apply);
  - it is set aside (Apply, Set aside).
- It is as if it had not arrived: a deletion decided meanwhile stands, and the deleted body counts as never received (spec/history.md §10) until fetched again. Each part of it past its expiry goes as a waiting part past its expiry (spec/history.md §9).
- A node's own commit never pends once applied: a part of it that turns unjudgeable there counts as its own invalid part (spec/history.md §10).
- **Copies**: a delta or signature that cannot be checked yet, for want of a record or of the header's lists, is kept as it first came. Once it is found not to match, it goes, and a copy that matches takes its place, one the node holds in another blob among them. This brings back no delta counting as never received.

### Pending storage
A pending commit, or a held part that waits, is kept exactly while a **carrier** the node holds would bring it again. So what a peer makes a node keep is bounded with what the node stores for that peer.
- The carriers of a commit are:
  - an entry under a unit in the node's store whose blob opened as the commit;
  - a blob that opened as the commit, while a source's stream shows an entry of it (spec/sync-judgement.md §4 What a source holds) and serves that entry's unit whole. One whose showing stands still on a connection up (the unit left there and not joined again, spec/sync-opens.md §5 Positions) is none, as its deletions go untold;
  - the node's own write, while it holds it, and for an ephemeral commit the memory that holds it.
- They carry each part of the commit that a unit the node syncs may require (spec/sync-judgement.md §3). A thing neither held whole nor kept in the node closure in a blind store (a fork pending among them, spec/validity.md §5.4) is in the scope of no such unit, so nothing carries a part on it. While the thing's creation record is not held, the part is carried as its commit is.
- A pending commit that nothing carries at the end of a storage transaction counts as never received until a carrier brings it again. A waiting part that nothing carries does once every pass under way as it came to wait has ended (spec/history.md §12 Judged at the end of the pass).
- **Records**: a creation record that a record blob carries (spec/wire.md §3) is taken only while something awaits it, or while it is on the record chain of one taken so. What awaits it is a commit or part pending for it, a strong to it from a thing of the node closure (spec/sync-set.md §2), or a locator being redeemed naming it (spec/sync-set.md §4). One nothing awaits pends, with its entry as its carrier.

### Apply
A node applies in one storage transaction every part it holds that does not wait, role commits before content, and fires listeners after.
- A held **part waits**, alone and counted as not received, while:
  - it is unjudgeable;
  - a page of it is not held (spec/crdt.md §8);
  - or it is parked (spec/versioning.md §2).

  No part waits for a key record or a role: what a node opened it judges, but for a part of another side of a fork (spec/keys.md §10 Another side's). Chunk blobs of large values are not waited for.
- **Without a part**: a delta the node does not hold (purged, in a section it does not open, never come) is absent, and the commit reads as one without it. A commit with no part held, or whose every held part waits but not all as unjudgeable, applies as its header alone, and counts as a commit on each aspect its header lists.
- A part of an applied commit that comes later joins on arrival. A blob holding fewer changes nothing.
- **Judged again**: every judgement letting a part in or keeping it waiting is made again whenever an input of it moves, the clock and an input becoming known among them. A part let in leaves once its judgement turns, as it would wait or be refused arriving then. Which parts apply is the least set closed under these rules, an input not known read as absent.
- A transaction that fails or is refused leaves the node as it was, waits included: nothing comes due for what only it brought.
- **Set aside**: a node's own failure to read or apply (a damaged store, a bug) is never a judgement on the commit. A received commit whose application fails so, other than by a failing store read or write (the transaction is tried again), is kept pending, judged again only when the node's store is next opened, and reported to the app. It never fails another commit's application, even one bringing what it waited for. Other work failing so (a timer, a record taken) is likewise left until the next open and reported.

### Acts on a verdict
A verdict is a function of what the node holds, so it may change as evidence arrives; nothing tells partial evidence from complete.
- Taken at once: applying and reading, logging, relaying, listeners, dropping a body judged invalid, dropping its own body as covered, and compacting.
- Taken only at the end of a complete pass of each unit the verdict's inputs are under (spec/sync-status.md §1), begun after the verdicts it rests on last turned: a delete at a peer resting on a verdict (spec/sync-judgement.md §4 Deletes). An input moving that turns no verdict holds back no act.

# Keys
> Summary: A thing's one read key and who can open it: key records, derived keys, boxes, current keys, when a rotation is due and what it writes, sealing (joint boxes, leading back), history, floors, dropping spent keys, writing and passing content on, grants without history, taking and losing keys, retained copies.

**Principle:** a thing has one read key at a time, boxed to every actor that reads it; a writer replaces it wherever adding boxes cannot bring it to what the roster asks.

## Properties
- **Removed readers stop**: once a node writing a thing holds a removal from it and has acted (§5 When), the removed party opens no current key of it. A removal inside an actor that reads the thing reaches it once a node holding that actor's permissions unit with the removal has synced with one of the thing's writers (spec/sync-judgement.md §2 Permissions units); nobody acts on a removal it has not seen. Until then the party may open content written meanwhile.
- **Nobody is locked out**: once a writer holding a current key and an actor's grant of read has acted, that actor opens it. A hostile writer can make a key its readers cannot open: the next honest writer to act that does not open it replaces it. A false box to a party that may not write is seen by that party alone, and stands until the next rotation.
- **No history without history**: an actor granted without history reads the current state and no commit written before its grant, but the purge requests among them, each with its header and nothing it wrote beside (§10 A purge request). A write concurrent with the grant reaches it once a writer holding that write syncs.
- **Lost is dropped**: a node that loses read on a thing drops its keys and content, except a read-only copy it retains.
- **Growth**: what a thing keeps of its keys grows with the number of its rotations, their headers and about a hundred bytes each, a record too for one that does not count (§9), and with its actors, never with their product, but for a key sealed to one that others have not heard of (§7): each reader granted later is boxed at it. A writer can make any number of those while it may write.

## 1. Keys and records
- The **read key** of a thing is a 32-byte secret. Its content is encrypted under it. Nothing else a role gives is secret. A rotation (§5) makes a new one; the earlier ones still open what was written under them.
- **Key record** of a key k of thing X (spec/wire.md §7), in X's `keys.0`, in the clear:
  - `suite`;
  - `n`: one more than the greatest `n` of the keys it supersedes, 1 where there are none. A record whose `n` is more than one above the number of role commits its commit's basis reaches, or more than two where that commit records a derived key too (§2 Freezing), counts for nothing: `n` is its writer's word, floors are compared by it (§8), and one at the greatest number would leave every later key the same `n`;
  - `check`: a hash of k, by which whoever opens k or its roles secret knows it;
  - `kem`: the public key of k's **actor key**, the KEM key pair derived from k (spec/crypto.md §3), to which other things' keys are boxed for X;
  - `floor` (§8);
  - `base`, only for a derived key (§2).
- **Key ID**: a hash of the check and of the rest, the record or, for a derived key, the base, with X's tid (spec/wire.md §7). So a key or roles secret is told from a false one by its ID alone, whether or not its record is still held. A record filed under another ID is bad input.
- **Names**: every key ID in a part is its writer's word. On X it names a key of X and nothing else: a node holds a secret as a key of X only where the secret, taken as X's, gives the ID, and looks up what it seals, derives or hands on by the thing as well as the ID, a thing actor's keys under that actor. A name of another thing's key counts for nothing.
- A **commit of** a key is a role commit holding its record. The one that made it names in its header the keys it **supersedes**, every current key of X (§4) its writer held. Headers are kept for good, so a key is known to be superseded however few records are left.
- A commit of a key **makes it count** at a node unless, in the node's reading, one of these holds:
  - the commit's `keys.0` part is invalid (spec/validity.md §2);
  - an end the commit rests on does not stand (spec/commits.md §2 Basis);
  - an actor the commit marks closed (§6) is not closed (spec/permissions.md §1.5);
  - a key that a box of the commit is sealed to does not count.
- A key **counts** where a commit of it makes it count. Anyone can sign a record again, and a commit that does not make its key count takes nothing from one that does. What is said of a key's commit, its author (§4) and what it rests on (§7), is said of each that makes it count.
- The keys that do not count are the least set these give: each fails for a reason that ends at an invalid part, a fallen end or a false mark. So keys sealed to each other, in a ring of readers or by a writer of both on purpose, count, and such a pair's boxes to each other open for nobody. A key whose record the node does not hold counts: nothing held says it does not, and a record goes only of one that counts (§9).
- **Frozen**: while no commit of a key makes it count and one of them pends (spec/commits.md §4), the key neither counts nor fails, and neither does one a box of whose own commit is sealed to it, or one derived from it: it supersedes nothing, no box is added at it and no history carries it, whatever names it. It opens what was written under it. So a commit that cannot be judged yet, what it needs held back or never made, gives nobody a key and stops nobody: the node rotates and writes as if it had not come.
- A box or history entry that a later part adds at a key is **there** where that part is valid and every key the box is sealed to counts. It never decides whether its key counts: no later writer unmakes a key.
- What is said below of records, boxes, history and what a header supersedes is said of keys that count and of boxes and entries that are there. So a key made on one side of a fork is nothing on the other, and neither is a key of a thing above that is sealed to it, at any height: each side has its own current keys of everything the forked actor reads, and supersedes only its own.
- **`keys.0` and `secrets.0` are only added to**: a part writes records, boxes and history entries, changes and removes none, and is read by itself, never as a merged state; anything else in one is bad input. Nothing is ever overwritten: an opener tries every box and entry there.
- **What `keys.0` says of `secrets.0`**, the keys a box is sealed to and the keys an entry carries, is its writer's word. A node that opens the key checks it: a box that does not open by the keys named, or to another key than its record's, and a secret an entry names and does not hold, are not there, and whoever may adds them as any missing one (§6 Re-seal, §7). A node that cannot open reads what is said. So a false word costs its readers a wait for the next writer's pass; a writer it keeps from a current key rotates, as for any it does not open (§4 Due).
- **Who adds**: a part on them needs write, but one needs only read where all it adds is boxes to actors that grant writes of its own commit that apply give read or above, with what Freezing (§2) adds for them.

## 2. Derived keys
A thing read only through its mint admin needs no boxes: its key follows its mint admin's.
- A thing D minted with a thing as admin M is **derived** until one of these holds at the node, whatever became of it since, and **boxed** from then on:
  - an applied grant write gave an actor other than M read or above on D;
  - M's record grant stands below read, or M is closed;
  - D is an actor (spec/permissions.md §1.1), or was;
  - D has a key record.
- A thing minted with a key actor is boxed from its first commit, which holds its first key record.
- While D is derived it has one current key per current key of M, derived from it and D's tid (spec/crypto.md §3), the **base**, and whoever opens M's key derives D's. It has no record and no rotation of its own. M is an actor, so M's keys are never derived.
- **Freezing**: a grant of read or above on a derived D records D's newest current derived key, its record naming the base, with boxes to the grantee and to M at that base and a history box; it needs no more than the grant does. From then that key is a key of D as any other, current while D has none of its own (§4). A record whose `check` or `kem` is not the derived key's counts for nothing at a node that can derive it. A grant without history (§8) on a derived D freezes too, then supersedes: the earlier content stays in reach of those granted with history later.

## 3. Boxes
- A **box** gives one key of X to one actor of X, and `keys.0` names both. A box to a thing actor M names there the keys of M it is **sealed to**; its bytes are in `secrets.0`. Forms (bytes: spec/wire.md §7):
  - to a thing actor, sealed to the `kem` of each key named, one inside the other, so that only all of them together open it: a **joint** box where there are several;
  - to a key actor, sealed to its KEM key;
  - to the public, the key itself.
- A box whose content does not match the record's `check` gives nothing.

## 4. Current keys and what the roster asks
Everything here is judged by each node in its own reading, from the role commits it holds.
- **Reading actors** of X: the actors whose grant on X gives read or above in the role timeline, the mint admin by its record grant, every `until` disregarded (spec/validity.md §1.6) (a grant past its `until` stands until a write ends it), no closed thing and no key actor whose KEM key is invalid (spec/crypto.md §1).
- **Current keys** of a boxed X: the keys with a record that nothing supersedes; a recorded derived key (§2 Freezing) only while no key of X's own counts, so that a rotation made beside its recording leaves one current key. Concurrent rotations leave several. All of them stand, every reading actor is boxed at each, and nothing rotates for their being several. The **newest** has the greatest `n`, ties to the lowest ID.
- **Asked**: at a current key k of X the roster asks for one box for each reading actor, sealed to current keys of that actor only, but for an actor left out (§6).
- **Due**: each current key's boxes are compared with what is asked. A box that is asked for and absent is added (§6 Re-seal). A rotation of X is due at a node where adding boxes cannot mend a current key k:
  - a box is there that is not asked for: its actor does not read X, or a key it is sealed to is not current. A key whose record is not held is not current, and an actor granted read whose making is not held does not read X, once a pass of X and of that actor's permissions unit has ended without it. k's author counts as boxed at k, and must still read X, by the grants of X and of the actors on the way read as here, every `until` disregarded;
  - k's floor is below that of a reading actor, so no box may be added for it;
  - the node writes X and does not open k. Any one such key, not the last: whatever is boxed to X is sealed to every current key of X;
  - or X is boxed and has no current key.

## 5. Rotation
- A **rotation** of X is a role commit by a writer or admin of X that writes a new key's record, superseding every current key of X its writer holds, its boxes (§6) and its history box (§7). It needs no earlier key.
- **When**, at a node that may rotate X:
  - A write that takes an actor below read (a removal, a lowering, a finalize) carries the rotation in its own commit, also where it closes X to its own author. A self-removal carries none.
  - Where a rotation of an actor is due, it is made when the sync pass that made it due ends (spec/sync-status.md §1 Complete pass), at once where nothing is being synced.
  - Where a rotation of any other thing is due, it is made before the node next encrypts under it.
  - A node goes on until none of the rotations above is left to it and no box is missing that it may add: after a rotation, the actors its thing reads or is read by, where it writes them. It writes these together. A thing that is no actor still waits for its next write, however many are due. Stopped part way, it finds the rest due when it next looks. So two things that read each other, one of them written only through the other, come to rest.
- A node that may not rotate X encrypts nothing under X's keys while a rotation of X is due there.
- **Making a thing an actor** writes its `actor.0` true, with a rotation where the thing is derived.

## 6. Sealing
One rule decides every box, whoever writes it and whatever for.
- **Seal**: an actor is boxed at a key k of X where k's floor is at least the actor's (§8). A thing actor M is sealed to every current key of M the writer holds, unless M is **left out** at k.
- **Left out**: M is left out of X while its current keys lead back to a key of X that is not current. A key **leads back** to the keys its boxes are sealed to, and to what those lead back to, by the records held. So two things that read each other are never sealed to keys a party removed from one of them still opens.
- **Who boxes whom**:
  - A rotation boxes every reading actor at the new key, and marks each thing with a grant of read or above on X that it leaves out as closed (spec/wire.md §7). A close may stand on one side of a fork alone, and nothing else in the key says which reading made it.
  - A grant of read or above boxes its grantee at each current key its author holds, and at each other tip its author holds (§9). It is written only where the author holds the grantee's current keys.
  - A **re-seal** does the same for a reading actor that lacks a box: one granted by a node that did not hold the key, or left out until now. A writer holding the key makes it for a thing when a pass of the thing ends.
- The records of the keys a box is sealed to reach a node by that actor's permissions unit (spec/sync-judgement.md §2).

## 7. History
- A key's **history boxes** are entries in X's `secrets.0`, each encrypted under that key and naming in the clear the earlier keys it carries. An entry holds:
  - the secrets of keys of X (a key **carries** another where an entry at it holds its secret);
  - the **roles secrets** (spec/crypto.md §3) of others, which open no content (spec/sync-store.md §2 Wraps).
- A rotation's entry carries every other key of X its writer holds that it **may** carry, and the roles secret of each whose floor alone forbids it. It may carry a key where:
  - the key's floor is at least the new key's (§8);
  - every end the key rests on is one the new key rests on, or is **void for good**: fallen on every side (spec/validity.md §5.3). Here a key rests besides on the ends of every key its own commit's boxes seal it to, a derived key on its base's, and one whose record is gone (§9) on all that any key carrying it rests on, by the records held; and a key marking an actor closed (§6) is carried only by one that marks it too. So a history never hands one side's keys to a party that side removed, from the thing or from an actor that reads it;
  - neither it nor a key it rests on through its boxes is sealed to a key the node has not heard of, one whose record is not held and that no held header supersedes: which ends that one rests on is not known;
  - the key counts, or it is not frozen (§1) and a held section names it (spec/wire.md §4): a writer that had not heard of a removal wrote under it, or one on a side that lost.
- A writer that holds a key of X that is no tip and that no tip carries adds it, when a pass of the thing ends, in an entry at the newest current key that may carry it.
- A reader opens every entry at each key it holds.

## 8. Floors
A floor keeps earlier keys from an actor granted without history.
- A **grant without history** rotates X in its own commit. The new key's floor is its own `n`, and the grant's `floor` is that `n`.
- Any other rotation's key has the greatest floor of the reading actors, left out (§6) or not.
- The **floor of an actor** on X is its grant's `floor`, 0 where it has none. A grant's floor counts as at least that of the last grant of the path its writer stated (spec/permissions.md §1.4), so an actor gives no more history than it has. Against X's keys it counts as no more than the greatest `n` of a current key of X.
- A key whose record is gone (§9) counts as having the greatest floor of a key that carries it.

## 9. Spent keys
- A **tip** of X is a current key, or a superseded one whose secret no tip of a greater `n` carries (ties to the greater ID). With no floors, and no key that §7 bars for one not heard of, the current keys are the only tips. A floor leaves a tip behind it, for those who may read from before.
- A key that does not count is a tip too where a held section names it, it may be carried but for a key not heard of (§7), and no other tip carries it.
- An actor boxed at a tip that is not current, by the key's own commit or a valid part, is boxed there no second time, whatever that box is sealed to: what it is sealed to may be held back with a removal.
- A key is **unspent** while it is a tip, or a box at an unspent key, of X or of another thing, is sealed to it; else it is **spent**.
- What is spent is judged on some side (spec/validity.md §5.3), as a blind store serves every side and a reader may take another: a key whose counting turns on an act that may stand is a tip, and it carries and supersedes nothing.
- A frozen key is unspent. A key that does not count is spent unless a held section names it and no tip carries it. A node that does not read X, a blind store among them, sees no section's key: for it one names every key of X that does not count.
- **What goes**: a node drops a role commit's `keys.0` and `secrets.0` parts once every key they write at is spent, keeps its header and its other parts, and hands it on so. But one that does not make the key it records count (§1), on some side, keeps its `keys.0`, and its `secrets.0` too where that is a derived key. So dropping makes no key count that did not.
- So a reading actor reads all it may from the tips alone: each is boxed to it, or its floor forbids it. An actor boxed by a key it does not open reads what is under that tip once a writer that heard of the key carries it.
- **What went is not looked for**: a spent key needed again, as the rotation that spent it counts no more or it counts itself again, is as a superseded one without its record. Then no current key is left, or one is lacking, and the next writer rotates (§4 Due); its nodes still hold its secret, so its history goes on. A commit whose `keys.0` went is judged by its header: it supersedes what it names while that part is valid and every end it rests on stands.

## 10. Writing and passing on
- A node **encrypts under** a key when it seals a section or a wrap under a secret derived from it (spec/crypto.md §4). It does so only under its newest current key of the thing, and not while a rotation of it is due there, nor under a derived key while one of its mint admin is: a derived key follows one key of its mint admin, where a box is sealed to them all.
- A section names the key it is sealed under. A write's validity is its author's path alone, never its key's: one whose key was made by a removed party stands.
- **Another side's**: a content part a node opened only under keys resting (§7), by their own records, on an end that fell in its reading and may stand on another side (spec/validity.md §5.3), waits: it is held, is no part of the node's reading, and is passed on to nobody. It joins once that end stands in the node's reading, or on no side.
- **Passing on**: a node encrypts another's content part under a key only where the key's floor is at most that of a key under which it opened the part; its own part only where it is at most that of the key it wrote the part under. A key of floor 0 takes any. A blob is wrapped for a unit by the same rule for each content part it holds, so that its header reaches nobody the part may not.
- **A purge request**: a `purge.0` part goes on under any key, whatever its floor, as a request binds whoever holds what it names (spec/history.md §8 Reaches every node), and an actor granted without history may hold that in a snapshot. It is a body apart from the commit's other parts (spec/sync-judgement.md §1 Bodies), so none of those goes with it. An entry of it under a key of a floor below that of the unit's newest current key is no log of it: a node logs it again under that key.
  - So an actor granted without history is given, of every commit carrying a request made at any time, its header whole (spec/wire.md §4): its author, key actor and path, its `ts`, session and signature; each thing it wrote, there or elsewhere, with each aspect's AK, counter range, purge-by, expiry, delta hash and the fire it replaces; what it undoes; and the request, each thing and aspect named, with the `ts` and source of each write named by commit. It opens no delta but the `purge.0`.
- A part that may not be passed on is left out of a fresh encryption, or goes in a held section as it came.

## 11. Granted without history: the state
- The actor reads the current state as snapshots (spec/commits.md §2). A node that may write a content aspect (no signal) of X, or of a thing whose key derives from X's, owes a snapshot of its whole state while it holds a body of the aspect whose floor (the greatest of a key it was opened under) is below that of X's newest current key and no held valid snapshot of at least that floor covers it. The granter writes them with the grant, another writer when the next pass of the thing ends.
- A snapshot carries state alone: no fires, replaced bodies or deleted text. It carries the state as the encoding holds it (spec/crdt.md §5).
- Writes that expire are left out of it. For each expiry T among the owed bodies, the node writes a snapshot ending at T of the writes that end at T, as its state reads just before T.
- An edit of a fire below the actor's floor is listed nowhere there (spec/history.md §7).
- The granter then writes X's current `retention^.0` setting again (spec/history.md §3): the actor opens no earlier one.

## 12. Taking and losing keys
- A node holds the keys of X it can open by X's boxes, history boxes or base, while its role on X is read or above (spec/sync-set.md §2 The node's role). A key that does not count opens what was written under it and is used for nothing else.
- **Lost**: a node whose role on X falls below read judges the loss again once every pass of X's units under way or begun since has ended, at once where it shares none of them. If the loss stands, it drops X's keys and content in one transaction, its own writes included, as a released thing's (spec/history.md §12), except what it retains (§13). Left with sync, it keeps X in a blind store.
- **By an `until`**: a loss only an `until` passing brought waits besides until the node's own writes on X are held elsewhere (spec/sync-status.md §2) or no peer is to be waited for (spec/sync-set.md §3), and at most `LOST_HEARD_WAIT_MS` from when the node found it. A renewal held by then ends it.
- **By its own self-removal**: a node treats a self-removal of an actor it acts through as not applied, for what it holds and shares, until the write is **out**: held elsewhere, and held by every connected peer that keeps X only through the leaving actor; or no peer is to be waited for.
- Waiting for a pass is only ever for forgetting. A node reads and writes on what it holds, at once.

## 13. Retain
A node that lost read on X keeps a read-only copy of it where one of its ways to X says retain.
- A **way** is an actor A through which the node read X: a grant of A on X at read or above that ended saying retain (spec/permissions.md §2.2), the node having read through A just before; or one still standing, where the node lost X by losing A. It counts only while the node is A, reads A, or retains A itself.
- An ended grant says what ended it: an `until` passing, or a finalize, by the grant's `retain`; any other removal by what its commit says of it (spec/permissions.md §2.2). Every other ending erases. A default set later changes no earlier ending.
- **The copy** is the state, the bodies and their timers as held at the loss. X's keys go, and what was held of X's units; the node shares, serves and writes nothing of it, and joins no later part on it. Expiry and retention go on as on any held body. Evidence of it is kept and judged as any other's.
- The node records the ways a copy hangs on. One no longer counting leaves; a copy with none is erased. A role of read again, with a key, ends the copy: the node holds X as before. The user may erase a copy at any time.

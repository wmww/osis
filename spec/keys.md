# Keys
> Summary: A thing's one read key through its life: records, derived keys, seals, current keys and when one is due to be replaced, rotation, sealing, history, floors, spent keys, writing and passing content on, grants without history, losing and retaining; last, which keys count at a node, with forks and hostile writers.

**Principle:** a thing has one read key at a time, sealed to every actor that reads it; a writer replaces it wherever adding seals cannot bring it to what the grants ask.

## Properties
- **Revoked readers stop**: once a writer of a thing holds a revoke and has acted on it (§5 When), the revoked party opens no current key of the thing. Until then it may open content written meanwhile. A revoke on an actor that reads the thing reaches the thing's writers with the actor's permissions unit (spec/sync-judgement.md §2 Permissions units).
- **Nobody is locked out**: once a writer holding a current key and an actor's grant of read has acted, that actor opens the key. A key its readers cannot open, made by a hostile writer, is replaced by the next honest writer to act that does not open it. A false seal to a party that may not write is seen by that party alone, and stands until the next rotation.
- **No history without history**: an actor granted without history reads the current state and no commit written before its grant, but the purge requests among them, each with its commit's header (§10 A purge request). A write made beside the grant reaches it once a writer holding that write syncs.
- **Lost is dropped**: a node that loses read on a thing drops its keys and content, except a read-only copy it retains.
- **Growth**: what is kept of a thing's keys grows with the number of its rotations, about a hundred bytes each and a record too for one that does not count, and with its actors, never with their product.

## How it goes
1. **Made**: a thing's first key is derived from its mint admin's (§2). Once anyone else is to read the thing it has a key of its own, whose public record stands beside its grants (§1).
2. **Sealed**: the key is sealed to every actor that reads the thing, each seal opened by that actor's own key (§3, §6).
3. **Current**: writers encrypt under it (§10), and add the seals that new grants ask for (§6).
4. **Rotated**: once somebody who opens it may not read any more, a writer makes a new key (§4, §5), which **supersedes** it.
5. **Carried**: the new key's history holds the old one, so whoever opens the new one reads what was written under both (§7), but for actors granted without history (§8).
6. **Spent**: once a later key carries it and nothing is sealed to it, its record and seals go (§9).

Read alone goes with a secret: sync, write and admin are judged by the grants.

## 1. Keys and records
- The **read key** of a thing is a 32-byte secret, from which what encrypts its content is derived (spec/crypto.md §4).
- **Key record** of a key k of thing X (spec/wire.md §7), in X's `keys.0`, in the clear:
  - `suite`;
  - `n`: one more than the greatest `n` of the keys it supersedes, 1 where there are none;
  - `check`: a hash of k, by which whoever opens k or its roles secret (§7) knows it;
  - `kem`: the public key of k's **sealing key**, the KEM key pair derived from k (spec/crypto.md §3), to which other things' keys are sealed for X;
  - `floor` (§8);
  - `base`, only for a derived key (§2).
- **Key ID**: a hash of X's tid, the check and the rest of the record, or for a derived key the base (spec/wire.md §7). A record filed under another ID is bad input.
- **Names**: a key ID in a part on X names a key of X and nothing else; in a seal to a thing actor, the keys it is sealed to are keys of that actor. A node holds a secret as a key of X only where the secret, taken as X's, gives the ID, whether or not the record is held, and looks up every key by its thing as well as its ID.
- A **commit of** a key is a role commit holding its record. Its header names the keys it **supersedes**.
- **`keys.0` and `secrets.0`** hold a thing's records, seals and history entries. A part on them only adds, else it is bad input. Each part is read by itself, never as a merged state, and an opener tries every seal and entry held.
- **Who adds**: a part on them needs write. It needs only read where all it adds is seals to actors that grant writes of its own commit give read or above, where those apply, and what Freezing (§2) adds for them.
- **Counts**: a node uses a key only where it **counts**: a commit of it stands in the node's reading. One that cannot be judged yet is **frozen**. A seal or history entry is **there** where its part is valid and it is what `keys.0` says. §14 gives the rules; all before it is said of keys that count, and of seals and entries that are there.

## 2. Derived keys
A thing read only through its mint admin needs no seals: its key follows its mint admin's.
- A thing D minted with a thing M as mint admin is **derived** until one of these holds at the node, whatever became of it since, and has a **sealed** key from then on:
  - an applied grant write gave an actor other than M read or above on D;
  - M's record grant stands below read, or M is closed;
  - D is an actor (spec/permissions.md §1.1), or was;
  - D has a key record.
- A thing minted with a key actor has a sealed key from its first commit, which holds its first key record.
- While D is derived it has one current key per current key of M, derived from that key, the **base**, and D's tid (spec/crypto.md §3). It has no record, and no rotation of its own.
- **Freezing**: a grant of read or above on a derived D records D's newest current derived key, in the grant's commit: its record, naming the base; a seal to the grantee and one to M, sealed to the base; and a history entry (§7). From then on that key is a key of D as any other. A grant without history (§8) freezes too, with no seal to its grantee, and rotates D in the same commit.

## 3. Seals
A **seal** is one key of X sealed to one actor of X (bytes: spec/wire.md §7). `keys.0` or `secrets.0` names both in the clear, and `secrets.0` holds the sealed bytes.
- To a thing actor M, the key is sealed to the `kem` of keys of M, which `keys.0` names: the keys of M it is **sealed to**. Where there are several, one is inside the other, so that only all of them together open it: a **joint** seal.
- To a key actor, it is sealed to that actor's KEM key.
- To the public, it is the key itself.

## 4. Current keys and what the grants ask
Each node judges this in its own reading, from the role commits it holds.
- **Reading actors** of X: the actors whose grant on X, the mint admin's record grant included, gives read or above in the role timeline. A closed thing is none, nor a key actor whose KEM key is invalid (spec/crypto.md §1).
- **Current keys** of an X with a sealed key: those with a record held that nothing supersedes. A recorded derived key (§2 Freezing) is current only while no key of X's own counts.
  - Rotations made apart leave several. All of them stand, each is sealed to every reading actor, and nothing rotates for their being several.
  - The **newest** has the greatest `n`, ties to the lowest ID.
- **Asked**: at each current key of X, one seal for each reading actor, sealed to current keys of that actor only, but none for an actor left out (§6).
- A seal that is asked for and absent is added (§6 Re-seal).
- **Due**: a rotation of an X with a sealed key is due where adding seals cannot mend it. That is where X has no current key, or where for any current key k of X, not the newest alone:
  - a seal is there that is not asked for: its actor does not read X, or a key it is sealed to is not current;
  - the key actor that signed a commit of k does not read X, directly or through the reading actors of X and of the actors on the way;
  - k's floor is below that of a reading actor (§8), so that no seal may be added for it;
  - the node writes X and does not open k.

## 5. Rotation
- A **rotation** of X is a role commit by a writer or admin of X. It writes a new key's record, that key's seals (§6) and its history entry (§7), and supersedes every current key of X its writer holds a record of. It needs none of the earlier secrets.
- **After the pass**, here and below: at once where nothing is being synced, else once a complete pass (spec/sync-status.md §1) has ended of the thing's units and of the permissions units of its mint admin and of each actor ever granted a role on it, begun after the newest role commit on the thing that came from another node.
- **When**, at a node that may rotate X:
  - A write that takes an actor below read (a revoke or a lowering) carries the rotation in its own commit, also where it ends its own author's read. A self-revoke carries none.
  - Any other due is made before the node next encrypts under the thing's key or one derived from it; of an actor, after the pass at the latest.
  - A rotation may make another due, or a seal missing, on the things X reads and those that read X. The node goes on until it has made all it is to make now.
- **Making a thing an actor** writes its `actor.0` true, with a rotation where the thing is derived.

## 6. Sealing
One rule decides every seal, whoever writes it and whatever for.
- **To whom**: a key k of X is sealed to a reading actor where k's floor is at least the actor's (§8). To a thing actor M it is sealed to every current key of M the writer holds a record of, together, unless M is left out.
- **Left out**: M is left out of X while a current key of M leads back to a key of X that is not current. A key **leads back** to the keys its seals are sealed to, and to what those lead back to, by the records held. A new key makes every earlier key of X not current. So of two things that read each other, neither is sealed to a key that a party revoked from the other still opens.
- **Who seals to whom**:
  - A **rotation** seals the new key to every reading actor. It also marks as closed (spec/wire.md §7) each closed thing with a grant of read or above on X.
  - A **grant** of read or above seals to its grantee each current key of X its author holds, and each other tip (§9) it holds.
  - A **re-seal** does the same for a reading actor that lacks a seal, one left out until now among them. A writer holding the key makes it at once; but where X itself reads that actor, directly or through others, after the pass (§5).

## 7. History
A key's history hands on the keys before it.
- A **history entry** in X's `secrets.0` is encrypted under one key of X, and names in the clear the earlier keys it hands on (spec/wire.md §7). It holds for each either:
  - its secret: the key **carries** that one;
  - or its **roles secret** (spec/crypto.md §3), which opens no content (spec/sync-store.md §2 Wraps).
- **Rests on**: a key rests on every end its commit rests on (spec/commits.md §2 Basis) and every close its commit marks (§6), and on what the keys that its commit seals it to rest on. A derived key rests on what its base does. One whose record is gone (§9) rests, here, on all that any key carrying it rests on.
- **May carry**: a key may carry an earlier one where all of these hold:
  - the earlier one's floor is at least its own (§8);
  - it rests on all that the earlier one rests on, ends that are **void for good** aside: those fallen on every side (spec/validity.md §5.3);
  - the earlier one counts, or it is not frozen and a held section names it (spec/wire.md §4).

  So a history never hands one side's keys to a party that side revoked, from the thing or from an actor that reads it.
- A rotation's entry carries every other key of X its writer holds that it may carry. Of one it may carry but for its floor, or but for its writer having only the roles secret, it holds the roles secret.
- **Added later**: a writer that holds a key of X that is no tip (§9) and that no tip carries adds it in an entry at the newest current key that may carry it, after the pass (§5).

## 8. Floors
A floor keeps earlier keys from an actor granted without history.
- A **grant without history** rotates X in its own commit. The new key's floor is its own `n`, and the grant's `floor` is that `n`.
- Any other rotation's key has the greatest floor of the reading actors, those left out included.
- The **floor of an actor** on X is its grant's `floor`, 0 where it has none, but:
  - at least that of the last grant of the path the grant's writer stated (spec/permissions.md §1.4), so an actor gives no more history than it has;
  - against X's keys, at most the greatest `n` of a current key of X.
- A key whose record is gone (§9) has the greatest floor of a key that carries it.

## 9. Spent keys
What a later key hands on need not be kept.
- A **tip** of X is a current key, or a superseded one whose secret no tip of a greater `n` carries (ties to the greater ID). With no floors, the current keys are the only tips. A floor leaves a tip behind it, for those who may read from before.
- A tip is sealed as a current key is (§6), with one exception: a tip that is not current is sealed to an actor no second time, where its own commit or a valid part names a seal to that actor, whatever that is sealed to.
- A key is **unspent** while it is a tip, or frozen, or a seal at an unspent key, of X or of another thing, is sealed to it. So is one known by seals or entries at it alone, with no record held, no held commit superseding it and no key carrying it: its record may come after them. So is one that does not count, while a held section names it and no tip carries it. A node that does not read X cannot see what sections name, and takes them to name every such key. Any other key is **spent**.
- **For every side**: what is spent is judged for every side of a fork at once (spec/validity.md §5.3). A key that counts on some side, but not surely on all, is taken as frozen here.
- **What goes**: once every key they write at is spent, a node drops a role commit's `keys.0` and `secrets.0` parts, keeps its header and its other parts, and hands it on so. But a commit that on some side does not make the key it records count keeps its `keys.0`, and where that is a derived key its `secrets.0` too.
- **After it went**:
  - a commit without its `keys.0` still supersedes what its header names, while that part is valid and every end it rests on stands;
  - a key whose commit's `secrets.0` went as spent, and that counts again, is read as superseded.

## 10. Writing and passing on
- A node **encrypts under** a key when it seals a section or a wrap under a secret derived from it (spec/crypto.md §4). It does so only under its newest current key of the thing, and only while no rotation is due there of the thing or, where that is derived, of its mint admin. So a node that may not make a rotation that is due writes nothing until another has.
- **Passing on**: a node encrypts a content part, its own or another's, under a key only where the key's floor is at most that of a key under which it opened or wrote the part. A blob is wrapped for a unit only where each content part it holds on the unit's thing may go so. A derived key's floor is here its base's.
- A part that may not be passed on is left out of a fresh encryption, or goes in a held section as it came.
- **A purge request**: a `purge.0` part goes on under any key, whatever its floor, as an actor granted without history may hold in a snapshot what it names (spec/history.md §8 Reaches every node). It goes as a body of its own (spec/sync-judgement.md §1 Bodies), with its commit's whole header and no other part. An entry of it under a key of a lower floor than the unit's newest current key is no log of it: a node logs it again under that key.
- **Another side's**: a content part that a node opened only under keys resting (§7), by their own records, on an end or a close that does not stand in its reading and may on another side (spec/validity.md §5.3), waits. It is held, is no part of the node's reading, and is passed on to nobody. It joins once one of those keys rests on no such end or close.

## 11. Granted without history: the state
An actor granted without history opens no body from before its grant, so writers give it the state as snapshots (spec/commits.md §2).
- **Owed**: a node that may write a content aspect (no signal) of X, or of a thing whose key derives from X's, owes a snapshot of its whole state while:
  - it holds a body of the aspect of a floor below that of X's newest current key, a body's floor being the greatest of a key it was opened or written under;
  - and it holds no valid snapshot of at least that key's floor that covers the body.
- The granter writes what it owes with the grant, another writer after the pass (§5).
- **Writes that expire** are not in that snapshot (spec/crdt.md §8 Values). For each time T at which owed bodies end, the node writes a snapshot ending at T, of the writes that end at T, as its state reads just before T.
- The granter then writes X's current `retention^.0` setting again (spec/history.md §3), as the actor opens no earlier one.

## 12. Taking and losing keys
- A node holds the keys of X it can open by X's seals, history entries or base, while its role on X is read or above (spec/sync-set.md §2 The node's role).
- **Lost**: a node whose role on X falls below read judges the loss again once every pass of X's units under way or begun since has ended, at once where it shares none of them. If the loss stands, it drops X's keys and content in one transaction, its own writes included, as a released thing's (spec/history.md §12), except what it retains (§13). Left with sync, it keeps X in a blind store.
- **By its own self-revoke**: a node takes a self-revoke of an actor it acts through as not applied, for what it holds and shares, until the write is **out**: held elsewhere (spec/sync-status.md §2), and held by every connected peer that keeps X only through the leaving actor; or no peer is to be waited for.

## 13. Retain
A node that lost read on X keeps a read-only copy of it where one of its ways to X says retain.
- A **way** is an actor A through which the node read X. It says retain where:
  - A's grant on X at read or above ended by a write that says so (spec/permissions.md §2.2), the node having read through A just before;
  - or A's grant still stands, and the node lost X by losing A.

  It counts only while the node is A, reads A, or retains A itself. Every other ending erases, and a default set later changes no earlier ending.
- **The copy** is the state, the bodies and their timers as held at the loss. X's keys go, and what was held of X's units. The node shares, serves and writes nothing of it, and joins no later part on it. Expiry and retention go on as on any held body. Evidence of it is kept and judged as any other's.
- **It ends**: the node records the ways a copy hangs on. One no longer counting leaves, and a copy with none is erased. Once the node has read on X again, with a key, it holds X as before and the copy is none. The user may erase a copy at any time.

## 14. Which keys count
A writer may be hostile, a commit may rest on what falls, and a fork gives each side its own reading. So a node uses a key only as far as a commit of it stands in the node's reading.
- **Counts**: a commit of a key **makes it count** unless one of these holds in the node's reading:
  - its `keys.0` part is invalid (spec/validity.md §2);
  - an end it rests on does not stand (spec/commits.md §2 Basis);
  - an actor it marks closed (§6) is not closed (spec/permissions.md §1.5);
  - its record's `n` is more than one above the number of role commits its basis reaches, or more than two where it records a derived key too;
  - it records a derived key whose `check` or `kem` is not that of the key the node derives at that base;
  - a key that one of its seals is sealed to does not count.
- A key counts where any commit of it makes it count, and also where the node holds no commit with its record. Where another copy of the record does not make it count, that takes nothing from it, and what is said of a key's commit is said of each that makes it count.
- The keys that do not count are the least set these rules give. So keys sealed to each other in a loop count, unless one of them fails for another reason.
- So each side of a fork has its own current keys of the forked thing and of all it reads, at any height, and supersedes only its own.
- **Frozen**: a key is frozen while no commit of it makes it count and either:
  - one of them pends (spec/commits.md §4);
  - or one of them, not failing by itself, has a seal sealed to a frozen key, whatever its other seals are sealed to.

  So is a key derived from a frozen one. A frozen key supersedes nothing, no seal is added at it, and no history carries it.
- A key that is frozen or does not count still opens what was written under it, and is used for nothing else.
- **There**: a seal or history entry is there where its part is valid, and every key the seal is sealed to counts. One that a later part adds never decides whether its key counts.
- **False words**: a node that can open a seal or entry checks what `keys.0` says of it. A seal that does not open by the keys named, or that gives another key than its record's, is not there; nor is a secret that an entry names and does not hold. Whoever may adds them as any that is missing (§6 Re-seal, §7 Added later). A node that cannot open it takes what is said.

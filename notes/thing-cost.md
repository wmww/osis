# What one thing costs
> Summary: What a thing, an actor, a grant and a small commit cost in bytes, signatures and key work, what each overhead is for, how low it could go, how states and records avoid second copies, what is open and rejected.

**Principle**: a thing costs its record, its content and what its readers need to open it, once each. A second copy of the same bytes in the store, or a commit whose only job is ordering, is a defect. Key material is paid per role a holder can hold.

## Measured
The tests print today's numbers and bound them: engine `thing_cost::`, osis `thing_cost::`, with `THING_COST=1`. They hand commits over opened, so they count neither sealed blobs nor the sync store's rows, which are about half of what a small commit really costs.

### Over real sync
By hand: `cargo test -p osis-sync --test it growth::today_table -- --ignored --nocapture`. Between a node and its account's second node:

| | sent | sent back | stored, each node |
|---|---|---|---|
| a thing with one small value | 3.5 KB | 2.1 KB | 3.2-3.7 KB |
| a 1-byte change on it | 713 B | 230 B | about 800 B |
| an actor | 16.3 KB | 1.9 KB | 16-17 KB |

- A thing made with a mint admin takes its keys from it, so it costs no key work. An actor costs 2 signatures and 4 key pairs.
- A first grant of read to another account: a commit of about 3.4 KB, mostly two sealed boxes and history boxes.
- A small commit is two signatures (its own and the stamp) and one check of each at a reader.
- Memory grows by about 60 KB per small commit over two nodes: issues/memory-per-commit.md.

## Accounts at n and 10n nodes
Engine `scale::pairing_a_node` and `removing_a_node`.
- **Pairing** is one grant of about 6.6 KB, whatever the account's size. The new node and its pairer walk the roster.
- **Removing a node** is one rotation of about 6.3 KB per node left. It should cost nothing per unshared thing, but each such thing's class is judged again (issues/plain-class-per-thing.md).
- **Claims**: 1.2 KB per box in the blob's prefix, padded to a power of two, so a rotation adds 2.4 to 4.9 KB per reader.
- **Evidence per unit** grows with the nodes that write: about 1.3 KB a writing node.

## What each cost is for
Load-bearing, though it looks removable:
- **Hash per aspect** in the header: a part can be purged alone and the header still verifies.
- **The stamp beside the commit's signature**: the signature is for readers, who must learn the author; the stamp is for stores, who must not.
- **The wrap**: one ciphertext serves several units. **The salt, the nonces and the padding**: they stop a guess from being confirmed. **The record's 32-byte nonce**: the only secret all keyed hashes of the thing rest on.

Not load-bearing: the delta hash in `ou/` rows, the salt in `bp/`, and the nonce of a `created.0` part.

**Floors**, estimated from the format: an empty thing about 80 B sent when made beside others and about 550 B alone; a small commit about 470 B sent and 600 B stored.

## States stored as their body
A state that equals one held body is stored as that commit's ID, so it costs about 70 B and not a second copy (8.4 KB per actor).
- Decided once per transaction, at its end (`Tx::settle_states`), by equality. So no writer has a case of its own, and a reference reads exactly what was cached.
- Before a body leaves its record, a state naming it is read back and stored whole (`Tx::pin_states`). So no reference names a body not held.
- Paged states are never references.

## The record in the rotation
An actor's record travels in the rotation that gives it keys (`Engine::mint_actors`), which saves a commit and two signatures.
- Not for a link's thing: its joiners read by claims and cannot open what the rotation is wrapped under.
- Holders who cannot open it (granted without history, or sync only) get the record in a record blob.
- Putting the record with the first content instead was rejected: the rotation would wait for it at every receiver.

## Open
- **Key sets**: a holder's public keys are about half of what a reader of it downloads, and are stored twice after its first grant. Storing them once saves about 6.7 KB a holder with no design change. Only those who grant to a thing need them. Tess: each is fine where it works and is worth it; measure first.
- **An actor's rotation is sealed twice** where a copy is made for a unit whose readers could open the shared blob. Deciding by what they can hold saves about 4 KB an actor.
- **Five key indexes per role** could be one row per epoch.
- **Entry rows in the sync store** take about 850 B for a thing alone.
- **Embed small data** rather than point at it: a 28 B value is named by a 32 B hash.

## Rejected
- One stamp for many entries: each then needs a proof as large as the stamp.
- One signature for commit and stamp (above).
- A 16-byte record nonce.
- Leaving history boxes out of a new actor's first rotation: every later grant would carry those secrets instead.
- One post-quantum key per thing with a classical key per role: it saves 3.5 KB and leaves the separation between roles resting on the classical key.
- Roles sharing a keyset while their holders are the same: a grant would become a split.

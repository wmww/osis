# What one thing costs
> Summary: What a thing, an actor, a grant and a small commit cost in bytes, signatures and key work, what each overhead is for, how low it could go, how states and records avoid second copies, what is open and rejected.

**Principle**: a thing costs its record, its content and what its readers need to open it, once each. A second copy of the same bytes in the store, or a commit whose only job is ordering, is a defect. Key material is paid per actor that reads.

## Measured
Osis's `thing_cost::` prints and bounds what commits cost handed over opened (`THING_COST=1`), so it counts neither sealed blobs nor the sync store's rows.

### Over real sync
By hand: `cargo test -p osis-sync --test it growth::today_table -- --ignored --nocapture`. Between a node and its account's second node, but where said:

| | sent | sent back | stored, each node |
|---|---|---|---|
| a thing with one small value | 13.3 KB | 2.2 KB | 12.5 KB |
| a 1-byte change on it | 8.4 KB | 370 B | 8.4 KB |
| the same, to a node keeping it in a blind store | 18.5 KB | 3.9 KB | 9.1 KB, there 0.9 KB beside the blob |
| a thing with an actor of its own | 36 KB | 3.0 KB | 36 KB |
| a first grant of read to another actor | 11.8 KB | 480 B | 12.5 KB |
| a revoke of it | 18.9 KB | 670 B | 8.1 KB |
| 100 things at a first sync, each | 9.8 KB | 0.8 KB | |

- **Signatures are most of a small commit.** One is 3.3 KB, and a minimal commit of a freestanding actor 3.5 KB. What is written as the actor of a thing, as all that a person writes, carries a second one, of who wrote it behind that actor, padded: 4.4 KB more. So the change above is two signatures and some 600 B. Path keys would leave one (issues/design-pass.md). A blind store also needs the stamp, 3.35 KB with its actor and key. What else could be saved: issues/signature-cost.md.
- A thing made with a mint admin takes its keys from it, so it costs no key work. An actor costs 2 signatures and 4 key pairs, some 23 KB at each node.
- A first grant of read to another actor is a commit as any, with two seals and history entries.
- Memory grows by about 24 KB per small commit and 90 KB per thing on each node: issues/memory-per-commit.md.

## What each cost is for
Load-bearing, though it looks removable:
- **Hash per aspect** in the header: a part can be purged alone and the header still verifies.
- **The stamp beside the commit's signature**: the signature is for readers, who must learn the author; the stamp is for stores, who must not.
- **The wrap**: one ciphertext serves several units. **The salt, the nonces and the padding**: they stop a guess from being confirmed. **The record's 32-byte nonce**: the only secret all keyed hashes of the thing rest on.

**Floors**, estimated from the format and beside signatures: an empty thing about 80 B sent when made beside others and about 550 B alone; a small commit about 470 B sent and 600 B stored.

## States stored as their body
A state that equals one held body is stored as that commit's ID, so it costs about 70 B and not a second copy (8.4 KB per actor).
- Decided once per transaction, at its end (`Tx::settle_states`), by equality. So no writer has a case of its own, and a reference reads exactly what was cached.
- Before a body leaves its record, a state naming it is read back and stored whole (`Tx::pin_states`). So no reference names a body not held.
- Paged states are never references.

## Open
Not load-bearing: the delta hash in `ou/` rows, the salt in `bp/`, and the nonce of a `created.0` part. Entry rows in the sync store take about 850 B for a thing alone.

## Rejected
- One signature for commit and stamp (above).
- A 16-byte record nonce.
- Leaving history out of a new actor's first rotation: every later grant would carry those keys instead.

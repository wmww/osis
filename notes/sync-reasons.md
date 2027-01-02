# Sync: design reasons
> Summary: Why spec/sync*.md and spec/wire.md are shaped as they are at their core: one kind of node, one blob for every unit, units per thing, stamps, deletes by a store's current writers, finding what is shared; rejected designs, a unit of a thing and what derives its keys from it among them; what is open.

**Principle**: there is one kind of node, and reading is a property of a node and a unit. Everything a blind store can check (stamps, deletes, the head) is fixed by bytes it holds, never by trust in a peer. Deletion: notes/sync-convergence.md.

## Nodes
- Keeping data for others is part of every node, not a separate program. Its limits are osis data too, on the thing that its node root's `settings^.0` names.
- No limit on the number of connections (Tess): a count picked from memory per connection would mislead, and refuse nodes of a thing with many grants. A node low on memory should shed load; that is not built.

## Blobs and units
- **One commit ID and one blob for every unit** (one per time its deltas end), with a random key per blob. Sharing history adds wraps and never encrypts again.
- **No commit size limit.** Values page, and long header lists go by link, so a write is atomic whatever its size. A limit would add a second, non-atomic kind of edit every app must reason about.
- **Every thing syncs under its own address.** Units overlap freely. So a commit is entered once per unit that carries it, and attaching a large thing costs in its size (issues/many-units-cost.md). Rejected: one unit for a thing and what derives its keys from it, below.
- **Entitlement, not a reference, decides what goes under a unit** (spec/sync-judgement.md §1). A reference to a thing the readers hold no role on shares nothing, and the API warns (`NotHeld`).
- Expiry is fixed by the blob ID, so nobody relaying it can change it. Content that must outlive it is encrypted again.

## Stamps and deletes
- **Stamps**: the commit's signature is inside the ciphertext, so a blind store's only proof of a writer is the stamp, signed as an actor with write and judged by the grants the store holds. Any node can pass it on.
- **A stamped entry never changes while it lives.** A blind store cannot read a wrap. If the last wrap won, one writer could hide any message from everyone lacking its key. A hostile writer that gets there first with a useless wrap only makes the entry count as lacking there, and the store gets a fresh encryption under a new ID.
- **Deletes** go by an actor's write in the grants the store holds now (spec/sync-store.md §4), on every side of a fork the entry's own stamp holds on. A delete key per blob let revoked parties keep deleting (notes/keys.md, Stores need no key).

## Wire
- Every limit is a named constant, and a message's items are counted before anything is built: one frame could otherwise build hundreds of megabytes.
- The blob prefix is a fixed layout, so a blind store needs no decoder. The encryption binds it.
- Proofs bind the other side's challenge and its key. Stamps and deletes do not, so they can be relayed.
- **Finding what is shared**: a log of changes to the held set costs about 0.7 KB at a reconnect whatever is held. Each side listing everything costs megabytes at 10^6 things. Reconciling by ranges saves only between near-identical sets.

## Rejected
- Merkle trees over aspects or the reference graph: they show its shape, and must follow a graph with cycles.
- Holding everything minted with a thing by default: it would be held wherever its mint admin is.
- Several wraps per entry, or a second logging of the same blob: any bound fills with a hostile writer's garbage.

### A unit of one thing and all whose keys derive from it
The question returns, and its answer was costly (the model: `git show 3e98c5b9a:core/test/held-model/src/unit.rs`). A unit would be one thing H with a key of its own and the things reached from it by strongs whose keys derive from H's, and a commit would be entered once, under the unit of each thing it writes. That saves an entry and a stamp per commit and enclosing unit, and attaching a thing becomes one small commit.

**Why it fails**: a thing inside such a unit has no address of its own. Its tid does not say which unit holds it, so everything reaching it from outside needs data on the side, and each piece brought a corner where it behaved unlike a thing with its own key:
- One that its unit stops referencing is lost to an outside referrer, or a unit keeps for good everything ever minted in it.
- A role held through an actor nothing references stopped counting (modelled).
- A blind store learned a stable mark per referenced thing, which anyone knowing the tid could test. Hiding a closure's shape from it (a flat list, peers telling it what to keep) failed each time.
- Giving a thing a key of its own later lost or stranded content.
- A reference written from a bare ID brought nothing.

Whatever the unit is, a reference from a thing that only syncs its target brings nothing (issues/sync-only-reference.md).

## Open
**Abuse limits**: any writer can fill a unit's cap with junk a blind store cannot tell from data. Limits per actor need keys that can be linked to one. Deferred until it is a real problem (Tess).

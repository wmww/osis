# Sync: design reasons
> Summary: Why spec/sync*.md and spec/wire.md are shaped as they are at their core: one kind of node, one blob for every unit, units per thing, stamps, deletes by a store's current writers, wire choices, opens per sharing point, finding what is shared; rejected designs; what is open.

**Principle**: there is one kind of node, and reading is a property of a node and a unit. Everything a blind store can check (stamps, deletes, the head) is fixed by bytes it holds, never by trust in a peer. Deletion and convergence: notes/sync-convergence.md.

## Nodes
- Keeping data for others is part of every node, not a separate program. What it keeps is osis data too: its policy sits on its account.
- No limit on the number of connections (Tess): a count picked from memory per connection would mislead, and refuse nodes of a large roster. A node low on memory should shed load; that is not built.

## Blobs and units
- **One commit ID and one blob for every unit** (one per time its deltas end), with a random key per blob. Sharing history adds wraps and never encrypts again.
- **No commit size limit.** Values page, and long header lists go by link, so a write is atomic whatever its size. A limit would add a second, non-atomic kind of edit every app must reason about.
- **Every thing syncs under its own address.** Units overlap freely. A unit made of a thing and everything minted with it was rejected: notes/sync-unit-scope.md.
- **Role keys derive from the thing's own secrets**, so each thing's unit has its own.
- **Entitlement, not a reference, decides what goes under a unit** (spec/sync-judgement.md §1). A reference to a thing the readers hold no role on shares nothing, and the API warns (`NotHeld`).
- A certificate copy is one blob across units, sealed once and wrapped per unit.
- **The head is the thing's current epochs**, judged by every holder and store from the thing's role parts. The unit's name proves nothing about who may write it.
- Expiry is fixed by the blob ID, so nobody relaying it can change it, and it cannot be extended. Content that must outlive it is encrypted again.

## Stamps and deposits
- **Stamps**: the commit's signature is inside the ciphertext, so a blind store's only proof of a writer is the unit's write key. The stamp covers the wrap, and any node can pass it on.
- **A stamped entry never changes while it lives.** Writers share one write key and a blind store cannot read a wrap. If the last wrap won, one writer could hide any message from everyone lacking its key. Letting the first stand costs nothing, since no honest node wraps an entry again.
  - What is left: a hostile writer that gets there first can put a useless wrap. The entry then counts as lacking at that store, which gets a fresh encryption under a new ID, so the race cannot repeat.
- Deposits: notes/sync-deposits.md.

## Deletes at stores
By the head's current write key alone (spec/sync-store.md §6): the only authority a store can check that ends when the role does. A delete key per blob let removed parties keep deleting (notes/write-authority.md).

## Wire
- The wire and blob crates are bytes only. Every limit is a named constant, and everything is bounded before it is built. A message's items are counted first, as one frame could otherwise build hundreds of megabytes.
- The blob prefix is a fixed layout, so a blind store needs no decoder. The encryption binds it, so a reader cannot give a blob a new expiry.
- Both sides send Hello at once, so negotiation costs no round trip. A batch may partly succeed.
- Proofs bind the other side's challenge and its key. Stamps, deposits and deletes do not, so they can be relayed.

## Carriage
- **Opens per sharing point** (spec/sync-opens.md §4): every holder of a thing reaches the first sharing point up its record chain, so one open covers everything below it, and a thing never shared costs none. Why that suffices: notes/sync-opens.md. The model failed without stubs of reached things, without asking for wanted things, and with an open per thing minted with a key.
- **Holders on rosters are followed as stubs.** Carrying a grant under the holder's unit does not work: the granter need not read the holder.
- **A lowered holder's open still covers the thing as a stub**, so whoever has the lowering can serve it. The cost: it is still served role entries after it left (issues/roster-shown-past-promise.md).
- **A claim key opens at sync only**, at one more round trip on first contact. At read it would show read units to nodes that only hold the sync secret.
- **Finding what is shared**: a log of changes to the held set costs about 0.7 KB at a reconnect whatever is held. Each side listing everything costs megabytes at 10^6 things. Reconciling by ranges saves nothing against a partial peer, only between near-identical sets.

## Rejected
- Merkle trees over aspects or the reference graph: they show its shape, and must follow a graph with cycles.
- Holding everything minted with a thing by default: it would be held wherever its mint admin is.
- Several wraps per entry, or a second logging of the same blob: any bound fills with a hostile writer's garbage.

## Open
- **Abuse limits**: any writer can fill a unit's cap with junk a blind store cannot tell from data. Limits per holder need keys that can be linked to one. Deferred until it is a real problem (Tess).
- **Near-identical sets at first contact**: the spec states the need; no mechanism is designed.
- **Holder stub bound**: a thing granted to 10,000 accounts one by one brings every reader a stub of each, and so on up. Candidate: follow a roster's holders only while one could give a higher role than the node has.

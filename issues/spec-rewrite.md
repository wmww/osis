# Spec rules that look like special cases
> Summary: Rules of the spec that look like carve-outs, each with the simpler rule one would try and why it fails or is still open. Read before simplifying the rule concerned.
> Priority: low
> Tags: spec

A simpler rule that changes behaviour is modelled first. Numbers are stable, since other files cite them.

## Open: a simpler rule to try
- **7. A list over `MAX_LIST_BYTES` cannot be written.** The bound could go: a list in linked pages is looked up by seeking (issues/revoke-list-cost.md).
- **19. Retain** (spec/keys.md §13, a fixpoint over actors): keep a copy only through the node's own grant or an actor it reads directly. Tess: it is a promised property.
- **20. Naming a forgotten commit** (spec/history.md §12): a purge names a delta by its stamp only.
- **22. "Could hold the role"** (spec/commits.md §4): forgetting could use the request's validity as judged.
- **24. Superseded ephemeral parts** (spec/sync-compaction.md §2): leave the job to snapshots, as for durable aspects (issues/content-rules.md).

### Sync
Found by writing spec/sync*.md anew; none is modelled. Heaviest first.
- **28. Pieces shared between commits** (spec/sync-compaction.md §1 Freed links, spec/sync-store.md §1 Repair). An edit of a large value links the old chunks, and a drop deletes chunks nobody links. That takes the freed set, the piece salt in prefixes and Deletes, fetching nodes to judge, and Repair with its own exceptions. Simple: a commit brings all its pieces, and they go with it. Cost: a small edit of a large file sends the whole file. Between: reuse only within what one snapshot links, and never delete a piece while its aspect lives.
- **29. Sends counted and anchors** (spec/sync-streams.md §4). A node takes a report as proof of what the peer holds, so that no entry is announced back. That takes the anchor, its waiting counts, and telling by code 14 what is not held. Simple: only the peer's own log says what it holds, and it announces back what it was sent, without bytes. Cost: about one row per entry and connection, and "held elsewhere" a round trip later. Nobody would notice but on a slow link with many small commits.
- **30. Dropped bodies fetched again** (spec/sync-judgement.md §4). Three ways back (tombstones ended and streams reread, Asked by ID, a node logging it again), each with its own end. Simple: Asked by ID alone, for whatever the node knows it lacks, and a listing from the start for a thing reached again. Cost: a request per missing body at each reader, and a body only a blind store has comes back by that listing alone.
- **31. Superseded parts**: item 24. Without them a moving cursor holds a commit per move until its expiry or the next snapshot; the compaction trigger bounds that already. An app that moves one fast with a long expiry would notice.
- **32. Record blobs** (spec/sync-judgement.md §2 Records). Each node bundles the creation records a unit needs, so bundles compete and a rule says which wins. Simple: one entry per record, its bytes a function of the record and unit, so that all nodes make the same one. Cost: an entry per thing in a kept unit. It must not show a blind store the tids.
- **33. A wanted actor** (spec/sync-set.md §2 Wanted). A node asks for an actor it does not hold only for the seals to it, which no permissions unit has. Simple: seals go in the permissions unit, and only things are wanted. Cost: anyone who knows the actor's tid sees its seals, which open nothing for them but show when it rotates and to how many keys.
- **34. Finding by rounds, each side naming what the other's list lacks** (spec/sync-opens.md §4). Simple: both sides list. Cost: at first contact, bytes for the larger side's units, not the smaller's. A server holding very many things would notice.

## Kept: why the simpler rule fails
- **8. A revoker's own snapshot beside its revoke.** Another writer's snapshot would not do: it falls when its writer is later revoked by someone who does not sync the thing, and takes with it the write the revoker had seen. The own snapshot falls only with its revoke. Putting the snapshot inside the revoke would keep a whole aspect for good. Still exposed: a commit the revoker lists by id whose body every node dropped under another writer's cover (issues/covered-drop-final.md).
- **17. Floors** (grants without history). Dropping the rotator's floor from the carry rule lets a hostile writer bring the past back. Comparing by number instead of by floor leaks too: a key of floor 0 made after the grant carries the past. Actors with history need seals at the keys a floor leaves behind, and an actor with a high floor needs a rotation where only low ones are current.
- **18. Two waits before dropping what was lost** (spec/keys.md §12). An ordinary loss waits a pass, in case the role comes back. A leave waits until every leaver has it. One common wait loses the leave itself, so others keep the leaver on the grants for good.
- **25. Logged again once.** Without a bound, two sides of a fork can delete and log again for ever; with "never", a delete made on a verdict that is later reversed loses the body. Both were modelled (Converge: notes/testing.md, Retired models). A simpler state: any move of a verdict's inputs allows one more time (notes/convergence-design.md).
- **27. Map removals with and without a key.** A role revoke's target must be readable from the delta alone, and its key is a public id. Elsewhere a key is app content, which must not live on in a tombstone (notes/crdt.md).

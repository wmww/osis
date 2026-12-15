# Spec rules that look like special cases
> Summary: Rules of the spec that look like carve-outs, each with the simpler rule one would try and why it fails or is still open. Read before simplifying the rule concerned.
> Priority: normal
> Tags: spec

A simpler rule that changes behaviour is modelled first. Numbers are stable, since other files cite them.

## Open: a simpler rule to try
- **7. A list over `MAX_LIST_BYTES` cannot be written.** The bound could go: a list in linked pages is looked up by seeking (issues/removal-list-cost.md).
- **12. Freezing** (spec/keys.md §3, issues/junk-freeze-costs-a-rotation.md). Candidate: the first grant by someone outside boxes the current derived epoch as it is and makes the role boxed, with a random rotation due. It drops frozen keysets and costs a rotation per first share by a non-writer, as a junk freeze already does.
- **13. Derivation depth** (`MAX_CHAIN_DEPTH`): derive only from random epochs (issues/record-chain-depth-cost.md).
- **19. Retain** (spec/keys.md §16, a fixpoint over holders): keep a copy only through the node's own grant or a holder it reads directly. Tess: it is a promised property.
- **20. Naming a forgotten commit** (spec/history.md §12): a purge names a delta by its stamp only.
- **21. Two own replaces** (spec/history.md §6): one could cover as a snapshot does, once past its keep bounds.
- **22. "Could hold the role"** (spec/commits.md §4): forgetting could use the request's validity as judged.
- **23. The witness of a destruction** (spec/history.md §11): the earliest of the record's expiry and the first held valid request on `created.0`.
- **24. Superseded ephemeral parts** (spec/sync-compaction.md §2): ordinary own replaces could cover them.

## Kept: why the simpler rule fails
- **2, 18. Self-removal and finalize as one kind of grant write.** A self-removal carries no rotation. A finalize carries one and acts on another's grant. Merging them changes who may do what.
- **8. A remover's own snapshot beside its removal.** Another writer's snapshot would not do: it falls when its writer is later removed by someone who does not sync the thing, and takes with it the write the remover had seen. The own snapshot falls only with its removal. Putting the snapshot inside the removal would keep a whole aspect for good. Still exposed: a commit the remover lists by id whose body every node dropped under another writer's cover (issues/covered-drop-final.md).
- **14. An epoch's record of who was left out, with causes.** Without it, a writer who knows of a departure leaves holder M out, another who does not know seals M at its old keyset, and the departed party reads on. Causes without the record need the same waiting. The holder keys in a Stranded message serve liveness only: without them a holder left out of a thing stays out until some node of both meets (Tess; recommended: keep).
- **15. When an epoch is blocked.** "Every departure covered and no box at a superseded keyset" misses a box at a keyset whose holder has not rotated yet after a known departure, a box at a forged keyset, a key cycle, and a holder left out. The two exceptions are needed too: a node that may not rotate must log what tells the rotators, and a leaver must log its own leave.
- **17. Floors** (grants without history). Dropping the rotator's floor from the carry rule lets a hostile writer bring the past back. Comparing by number instead of by floor leaks too: an epoch of floor 0 made after the grant carries the past. Holders with history need boxes at the dropped epochs, and a holder with a high floor needs a rotation where only low ones are current.
- **18. Three waits before dropping what was lost** (spec/keys.md §15). An ordinary loss waits a pass, in case the role comes back. An expiry also waits for the node's own writes to be held elsewhere, with a time limit. A leave waits until every leaver has it, with none. One common wait loses unsent writes at an expiry, or the leave itself, so others keep the leaver as a holder for good.
- **25. Logged again once.** Without a bound, two sides of a fork can delete and log again for ever; with "never", a delete made on a verdict that is later reversed loses the body. Both were modelled (Converge: notes/testing.md, Retired models). A simpler state: any move of a verdict's inputs allows one more time (notes/convergence-design.md).
- **26. "Once a sharing point, always one".** Judged on the roster now, a removal could take away the only route by which the removed holder learns of it.
- **27. Map removals with and without a key.** A role removal's target must be readable from the delta alone, and its key is a public id. Elsewhere a key is app content, which must not live on in a tombstone (notes/crdt.md).
- **3. Retain written as `until` 0.** A flag would need the same extra write.

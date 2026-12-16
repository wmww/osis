# Waits that a node already present could end
> Summary: Cases against No designated node (notes/principles.md): a left-out holder waits to meet a reader in person, deposits wait for a writer, and an ended link that every source refuses is followed for good.
> Priority: normal
> Tags: sync, keys, perm, keys-rethink

Waiting for the role an act needs is fine. These are waits for a particular node though another could act.

- **A left-out holder reports only in person.** Any holder of A that learns M's next keyset seals A to it again, readers included (built, spec/keys.md §14). But M's nodes hold no current epoch of A, so they cannot log their keyset there, and a store that gets their Stranded message does nothing with it. So M stays out until a node of M meets a holder of A, for ever if they share only stores. It takes a writer that knew of a departure from M and stopped reading M before M rotated. Fix: a receiver that cannot seal logs M's keys under A as a deposit.
- **Deposits wait for a writer.** A full budget refuses until a writer promotes or clears, and a junk section is cleared only by a writer that cannot open it. Proposal: a full budget evicts by local policy and its holders offer again, so a flood delays only while it lasts. That would replace clearing. Its liveness is not modelled.
- **An ended link that every source refuses.** If a link ends before any source took the join (finalized, or its one use taken), the redeemer is refused everywhere and goes on dialing the sharer. It is shown the rotation that ended the link, so it should end the link then, as no store can ever take its join. Not built or modelled.

Untested: the tip add and the sealing again of an overlooked holder, when a reader does them; a purge reaching another unit's stores through a writer of that unit.

Not checked since 582f76547e.

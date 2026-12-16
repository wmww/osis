# What an account's nodes add to every unit
> Summary: Each unit an account writes in carries copies of its keys and grants, only the parts that unit needs. Left: a copy that once held more stays, readable to later readers, and nobody checked that a rotation for thousands of holders fits.
> Priority: normal
> Tags: engine, perm, keys, performance, keys-rethink

Costs: notes/thing-cost.md. Pairing a node adds nothing per unit, and equal copies are one blob.

- **A copy holding more than its unit needs** stays (`unnamed_copy` in sync `read/judge.rs` drops only those sharing nothing with it). It costs storage, and what it holds stays readable to later readers of the unit, against spec/sync-judgement.md §2. Judging such copies as outside made a node drop its own fresh copy, since a copy with a part still waiting reads as holding more than the unit's excerpt. The comparison needs the excerpt as named, whether its parts are held or not.
- **A rotation for thousands of holders** pages like any delta. No test checks that it stays within `MAX_BLOB`.

Not checked since 5ff2f91dca.

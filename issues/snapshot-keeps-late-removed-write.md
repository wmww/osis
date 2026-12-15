# A snapshot keeps a removed writer's late write
> Summary: A backdated write by a removed writer, first received by another writer after the removal's `ts`, counts for good if that writer compacts it into a snapshot before receiving the removal; an addendum would refuse it.
> Priority: normal
> Tags: security, spec, engine, tess-call

The rule Tess states: a removed writer's earlier write counts only where a party still holding the role received it before the removal's claimed time. Addenda follow it (spec/validity.md §2.4, the window). Snapshots do not: a valid one vouches for every write it carries, whenever received (§2.6).

Smallest case: Alice removes Bob at 10. Carol, a writer, has not received the removal. At 15 Bob writes, stamped 5, and syncs to Carol, whose node compacts. The removal then arrives: the write stands at every node through Carol's snapshot. Read from the rules, not run; notes/reference-models.md 26 lists it as accepted.

Direction: a snapshot vouches only for what its writer received in the window. The rejected way was to judge each carried write by its own facts, which every snapshot would then have to state. Not studied: Carol's node, on receiving the removal, replacing a snapshot of its own that carries such a write.

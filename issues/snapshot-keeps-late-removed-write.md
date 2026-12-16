# A snapshot keeps a removed writer's late write
> Summary: A removed writer backdates a write and sends it to a writer who has not heard of the removal. If that one compacts first, the write counts everywhere for good, though an addendum would refuse it.
> Priority: normal
> Tags: security, spec, engine, tess-call, keys-rethink

The rule (Tess): a removed writer's earlier write counts only if a party still holding the role received it before the removal's claimed time. Addenda keep it (spec/validity.md §2.4). A valid snapshot vouches for every write it carries, whenever received (§2.6).

Smallest case: Alice removes Bob at 10. At 15 Bob writes, dated 5, and sends it to Carol, who has not heard. Carol's node compacts. Read from the rules, not run.

Direction: a snapshot vouches only for what its writer received in time. Rejected: judging each carried write by its own facts, which every snapshot would have to state. Not studied: Carol's node replacing its snapshot once it hears of the removal.

One case of a wider problem: results that depend on compaction (issues/content-rules.md, What waits for the keys rethink).

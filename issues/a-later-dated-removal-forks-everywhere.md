# A removed admin's removal dated after its own opens a fork at every node
> Summary: Carol removes Bob. Bob then signs a removal of Carol dated after hers. It shows as an open fork also at nodes that held Carol's removal first and trust it, and no rule records a side, so they hold the thing pending until their user chooses.
> Priority: critical
> Tags: perm, engine, spec, security

vision/forks.md allows this at newly connected nodes, not at ones that had heard of the removal.

- **Modelled**: roles-model `paths::loops` `a_removed_one_opens_no_fork_with_a_later_date`, the lines on today's rules. In a search of every small world it is most of what the walk fails.
- **Cause** (read, not run in the engine): held first records a side only where the new commit is a seed of the held removal, and seeds are ordered before it (spec/validity.md §5.1, §5.2; engine `sides::held_first`, osis-perm `Walk::seeded_by`). Bob's is ordered after. Trusting it would take out Carol's removal and so give Bob his role, so §5.3 calls it open.

**Direction**: notes/studies/removal-judgement.md, where the default side is what stood before, whatever the dates. If the walk stays: held first must also cover a later lowering whose own seeds take the held one.

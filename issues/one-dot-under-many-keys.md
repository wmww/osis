# One map dot under many keys
> Summary: A map entry's dot may stand under several keys, which only a false copy makes; each node then settles which record holds which write, the hardest part of a join, at a cost that grows with the square of such records.
> Priority: normal
> Tags: crdt, security

An entry is created once, under one key, so an honest writer never writes two keyed records of one dot. Whoever lies can: another's dot under a key of their choosing, in any delta. Spec/crdt.md §5.6 gives these records a meaning of their own: every write sits in the record of the greatest key among its copies, at every level of nesting.
- **Cost**: `state::settle_dot` makes one union of a dot's records a level, so depth costs no more than its cube. Ten thousand records of one nested dot are still compared with each other: seconds of work for a delta of about a megabyte (by reading, not measured).
- **In pages** the settling does not last (issues/a-false-copy-unsettled-in-pages.md).
- **Direction**: one record per dot, the key a part of its creation alone (the greater of two copies wins, as any value's), and a write into an entry naming its dot without a key. Then `settle_dot`, `Fragment::filter_by` and the rules for paged records of one dot (notes/engine-paged.md) go. To check first: a removal in a role aspect names its key, a purge must reach every copy of a key, and a write into an entry not held yet has no key to be found by.

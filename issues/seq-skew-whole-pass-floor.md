# partial_placement_skew_piles_and_joins: a seed over its whole-pass bound
> Summary: osis-crdt `tests_seq_ops::partial_placement_skew_piles_and_joins_plain_spec_6_1` fails its per-seed bound (under half of a seed's six runs by a whole pass) at `OSIS_CRDT_START=100902736140 OSIS_CRDT_SEEDS=1` (3 of 6), on main; osis-crdt unchanged since well before.
> Priority: low
> Tags: crdt, tests

A per-seed statistical bound, not a law: either the bound is too tight for some seeds (judge it as notes/arbitrary-values.md asks, or count it over the range) or the partial follow falls back to whole passes where it should not at this seed.

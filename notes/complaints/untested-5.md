# untested-5
> Summary: tools/mutate.py batch rows named a test the plant never reached.

- A batch of four memo plants (`tools/mutate.py` with several FILE OLD NEW) reported `memo::tests::a_row_moves_unless_it_only_starts_later` failing under two plants in `effects.rs` that function never calls (the failure was the third plant's, in `row_moves`); run alone, neither plant failed it. A batch row cannot be trusted without a single rerun. A check that each failing test reached the mutation's site, or a per-mutation fresh process, would have prevented it.

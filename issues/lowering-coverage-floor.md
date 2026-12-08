# The one-unit reader's lowering floor fails at some seed offsets
> Summary: held-model `spec_evidence::one_unit_reader_judges_as_everything_plain` asserts some keyset carries a lowering, but only its 40 random worlds can carry one; at some offsets none does.
> Priority: normal
> Tags: tests, held-model

`OSIS_HELD_START=71228507543`: "1848 worlds; 48 with the gap; 0 keysets carrying a lowering", then "no keyset carries a lowering: raise the rotation rate in `random`" (spec_evidence.rs). The family worlds carry none, so the floor rests on the random worlds alone, and 40 of them miss it at some gate offsets. Fix: a fixed world that carries a lowering in the run (or a generator that always makes one), so the floor never depends on the offset; then drop the known line.

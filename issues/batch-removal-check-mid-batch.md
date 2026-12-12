# Within one delivery, whether a removal already applied is read mid-batch
> Summary: since 980c83bde7 one sync input is one batch for side rules (spec/validity.md §5.2: arrival order within a batch decides no side), but the check of whether a removal already applied still reads the state just before that change, not the state before the whole batch. Untested edge case.
> Priority: low
> Tags: engine, forks

Direction: every side rule that reads "applied before" reads the state before the batch (`Core::took`), with a focused test of a batch holding a removal and a write it would cut, in both orders.

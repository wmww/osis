# Writer steps read two clocks: the wall clock and the step's time
> Summary: a writer step sets the memo clock to the wall clock at its start (`Engine::step_to_now`) and its verdicts judge by that time, but `Core::now` (`tx.now()`) outside a memo reads the wall clock, which moves on during the step: a rule deciding by `tx.now()` and a verdict judging the same thing by `core.time` can disagree within one step.
> Priority: normal
> Tags: engine

Seen: `bounds::drop_date` dated an undated drop as covered at the wall clock, ahead of the step's time, so the drop verdict (`drops::stands`, through `at_clock`) said it did not stand and `drop_body` refused its own drop (`Misuse`); node-sync's step failed and the node restarted, closing every connection (a CLI command through the daemon lost its connection, a socket client's write came back `OutcomeUnknown`). `drop_date` now reads `tx.core.time.now()` (test `retention::tests::a_drop_as_covered_stands_while_the_wall_clock_moves`, a clock that ticks on every read).

The class is unchecked: about 40 other `tx.now()` reads in retention, listing, undo, rotation and apply decide by the wall clock (e.g. `drop_part_for`'s `drops_as_covered(.., tx.now().0)`, expiry checks). Direction: one time per step. Likely `Core::now` returns the judging time (`time.now()`) everywhere, the wall clock read only by `step_to_now` and `judging_now`; check HLC stamping and `received` times stay on the HLC. Test with the ticking clock above.

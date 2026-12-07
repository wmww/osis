# Carol no longer logs a held removal under T since memo intervals
> Summary: osis-sync `reach::a_reader_holding_a_removal_of_a_holder_logs_it_in_the_unit` and `reach::a_reader_holding_a_removal_on_the_path_logs_it_in_the_unit` fail at "Carol logs the removal under T unstamped" from 93911b528f (memo: time as intervals) on; its parent passes the first.
> Priority: normal
> Tags: sync, engine, tests

**Seen**: both fail at core/sync/tests/it/reach.rs `thief`, the first assertion, on main (checked at dbd7f432d0). `tools/bin-at 93911b528f~1` passes `..._of_a_holder_...`; `93911b528f` fails it. Deterministic (World seed 0).

**Cause** not checked. A memo or effect whose answer depends on time (a pass end, `PASS_WAIT_MS`) may no longer wake the step that logs the walk copy under T's thing unit, or a read judges at a time where the copy is not yet must-hold.

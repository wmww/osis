# A held set pends a role commit by arrival order
> Summary: engine property `order::rotations_first_or_last_read_alike_plain` fails at one seed: a node taking content first pends one commit fewer than one taking role commits first. Untraced; the property is disabled.
> Priority: normal
> Tags: engine, tests

Seed 157231206432, kind Purges: `OSIS_ORDER_SEED=157231206432 OSIS_ORDER_LEN=60 cargo test -p osis-engine --test it -- --ignored --exact order::rotations_first_or_last_read_alike_plain`. Content first pends {bea73abf, f220e00c}; roles first also pends 2ab065e3. What shows is alike. It fails on main and at 1fd0b6ecb6 (before the removal-rules change), so it is older than that change; found by the removal-rules review gate (one of 15 seeds).

Direction: replay, find which commit 2ab065e3 is and why role-first arrival leaves it waiting (spec/commits.md §4 Apply: a write is taken in only with the epoch it names; `apply::atomic::wait_again`, `apply::epoch_waits`). Then restore `#[ignore = "property"]`.

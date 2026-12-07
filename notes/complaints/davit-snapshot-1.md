# davit-snapshot-1
> Summary: Two order tests chased as my regression were listed known failures on main.

`order::a_commit_pends_again_when_its_every_part_turns_unjudgeable` and `order::an_own_commit_turning_unjudgeable_stays_at_its_node` failed after a memo change; three probe builds (about 20 min) went into them before I found them in tools/known_failures.txt. A crate test run that marked listed failures as KNOWN (as the gate's summary does) would have saved it.

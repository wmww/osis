# A covered drop refused as one that would not stand
> Summary: `order::held_set_decides_plain` fails at one seed: `Engine::drop_body` returns "the body is kept: its drop would not stand" for a drop the harness takes as covered. Passes at b398649608, fails from before store sides pieces 3-4; the refusal came with the drop table (855e0093c2). Test disabled.
> Priority: normal
> Tags: engine, tests

`order::held_set_decides_plain` (disabled here) fails in the Addenda emphasis, on the way to Order(0, 7):

`OSIS_ORDER_SEED=286649339263 OSIS_ORDER_LEN=60 cargo test -p osis-engine --test it -- --ignored --exact order::held_set_decides_plain` (`OSIS_ORDER_SHRINK=1` shrinks it).

`Engine::drop_body` drops the part, then refuses because `drops::judge` does not give `DropFor::Cover` for it: the snapshot covers the body, but the drop verdict keeps it. It passes at b398649608 and fails at 26072a7f42^ (before store sides pieces 3-4); between them, 855e0093c2 added the refusal. Untraced: either the harness asks for a drop the verdict rightly keeps (then the harness asks `drops` first), or the drop verdict and `covered` disagree on what keeps the body. The verdicts line's covered-drops rule (one cover bound read by the drop verdict and every covered drop, branch verdicts-3) rewrites both sides of this check: rerun the seed there, fix, and re-enable the test (its ignore back to `"property"`).

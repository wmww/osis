# Two order seeds fail once a write rotates first
> Summary: `order::held_set_decides_plain` and `_exhaustive` fail at a few seeds on main; at 158330171871 only with a write's rotations made first (engine `write::ready_to_write`, spec/keys.md §11 Writing) and pass with it disabled. Cause not traced: the rotation changes the history, likely exposing a wake or addenda gap rather than causing one.
> Priority: normal
> Tags: engine, tests

Failing assertions (run, with `ready_to_write` on):
- `OSIS_ORDER_SEED=158330171871 OSIS_ORDER_LEN=60 cargo test -p osis-engine --test it -- --ignored --exact order::held_set_decides_plain`: core/engine/tests/it/order.rs:2218, `applied by a full scan, missed by the wakes`.
- the same with `OSIS_ORDER_LEN=40 ... order::held_set_decides_exhaustive`: order.rs:3732, `shows other than the node keeping every body: ... addenda.0`.

- `OSIS_ORDER_SEED=578145537931 OSIS_ORDER_LEN=60 ... order::held_set_decides_plain` (also seeds ...935, ...936, and 12208942455, 12208942459): order.rs:3732, `histories judged differently by what was held` (RecordOnly, Purges, Addenda shapes); failing on main before the bounds drop (not checked against `ready_to_write`).

The first two pass with `ready_to_write` returning at once (checked). Next: shrink (`OSIS_ORDER_SHRINK=1`) and find which wake the rotation commit before the write leaves out.

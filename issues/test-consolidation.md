# Test code that can go: greenfield thing-history tests, copied helpers
> Summary: Test code under core/ that could still go or merge: held-model's greenfield thing-history tests (no `ev_` twin), the perm hand worlds copied from roles-model, and a few helper families.
> Priority: low
> Tags: tests

Every test under core/ has been read for duplicates and vacuous checks; what is left is listed here. A merged test takes the deleted one's `§` citations with it (`tools/spec_map.py`).

## Kept until they have twins
- held-model `spec_thing_history.rs`: `purged_content_never_shows` (+ `_random`), `a_carried_join_makes_older_settings_add_nothing`, `kept_while_live_while_a_replacement_would_be_kept`, `concurrent_admins_lose_no_floor` run on the greenfield functions with no `ev_` twin: they hold the `Rule` negative controls notes/engine-retention-history.md cites, the carried join, and concurrent admins not holding each other's settings. An `ev_` twin of each would let `Eager`, `history` and `Rule` go from `thing_history.rs`; the negative controls have no `evaluate` form.

## Kept on purpose
- keys `props.rs departures_and_current_holders`: the keys crate's only default random check of rotation, and the only one of `snapshot_keyed` / `unvouched` agreeing on the newest epoch; engine `rotation::tests_property` is a property (ignored).
- engine `rotation/tests_departs.rs self_removal_uncovered`: its `Forge::None` baseline is one iteration of the forgery loop, not a test of its own.

## Helpers to add or unify
| helper | replaces | where |
|---|---|---|
| one forger of a commit "as received" along a path whose grants are held | hostile commits along paths nobody granted | engine and sync test helpers |
| osis-sync streams `Pair` helpers: restart b and rejoin (restart, close, join each), release and retake of a side's record, count of Pulls joining S from the start | 8, 7 and 14 hand-written sites | sync `tests/it/streams.rs` |
| roles-model hand worlds as pub builders | perm's `paths/hand*.rs` counterparts rebuild them: 43 of 70 named worlds line for line (about 270 lines), 27 differently; a builder per world costs about 3 lines, so the gain is about 140 lines | roles-model `paths`, perm `tests/it/paths` |

`Engine::hand_secrets` is not for the remaining `osis_commit::Secrets` impls: they sit where no engine exists (commit's own unit tests, the vectors' fixed bytes, bench's engine-free byte count).

# Test code that can go: duplicates, vacuous tests, copied helpers
> Summary: Test code under core/ that could go or merge: likely duplicates (keys, rotation, osis-sync deposit promotion), greenfield thing-history tests without an `ev_` twin, and copied helper families to unify.
> Priority: low
> Tags: tests

Every entry needs both tests read side by side before it goes. `tools/spec_map.py` counts the `§` citations above a test or in its file's `//!` header, so a merged test takes the deleted one's citation with it. Format: test | action | why safe | confidence.

## Candidates
- keys `epoch.rs ordering_keys_match_folds` | delete | a differential against the hand-written folds the ordering keys replaced; the rule is in `current_and_newest` | medium
- keys `props.rs departures_and_current_holders` | maybe delete: a keys-level copy of engine `rotation::tests_property`, its unique part the `snapshot_keyed` / `unvouched` check | low
- engine `rotation/tests_departs.rs`: its diagnostic baseline test | delete | low
- osis-sync deposits `genuine_deposit_promoted_beside_stamped_forgery`, `forger_variants_hold_one_slot_until_an_opener_promotes`, `one_stamped_copy_per_delta` | maybe one `adds_delta` table test (the second copy of part 0 asserted twice) | medium

## Kept until they have twins
- held-model `spec_thing_history.rs`: `purged_content_never_shows` (+ `_random`), `a_carried_join_makes_older_settings_add_nothing`, `kept_while_live_while_a_replacement_would_be_kept`, `concurrent_admins_lose_no_floor` run on the greenfield functions with no `ev_` twin: they hold the `Rule` negative controls notes/engine-retention-history.md cites, the carried join, and concurrent admins not holding each other's settings. An `ev_` twin of each would let `Eager`, `history` and `Rule` go from `thing_history.rs`.

## Helpers to add or unify
| helper | replaces | where |
|---|---|---|
| one forger of a commit "as received" with the thing's real delete keys and a path whose grants are held | made-up delete keys in about six helpers; hostile commits along paths nobody granted | engine and sync test helpers |
| osis-sync streams `Pair` helpers: restart b and rejoin (restart, close, join each), release and retake of a side's record, count of Pulls joining S from the start | 8, 7 and 14 hand-written sites | sync `tests/it/streams.rs` |
| one builder of crdt `Commits` tables | nested `l(vec![...])` literals in about a dozen crdt test files | crdt tests |

`Engine::hand_secrets` is not for the remaining `osis_commit::Secrets` impls: they sit where no engine exists (commit's own unit tests, the vectors' fixed bytes, bench's engine-free byte count).

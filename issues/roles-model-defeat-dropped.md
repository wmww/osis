# roles-model's story fails defeat dropped
> Summary: `paths::tests::random_worlds_hold_large` fails on main at OSIS_ROLES_START=266925897483: 5 worlds fail `defeat dropped` under the spec's rules. Untraced.
> Priority: normal
> Tags: perm, tests

Replay: `OSIS_ROLES_START=266925897483 cargo test -p roles-model --lib -- --ignored --exact paths::tests::random_worlds_hold_large` (about 290 CPU-s; `tools/heavy`). Fails at core/test/roles-model/src/paths/tests.rs:1090: `{"defeat dropped": 5}`, one shown: "node 1: trusting 18 drops lowerings [49], signed with authority, undefeated" (Spec index 266925899382: setup h_t2, b_offline, n5 3, x_role 2, x_a2 4, b_side_x, regrant, x_first, lowered 1, rejoin 3; moves (57, ts 2, made 8), (48, 7, 9), (43, 4, 5)). Model only: the walk is not involved. Which side spec/validity.md §5.4 gives is not yet checked; §5.2 now says a fork's seeds never take what a failing R takes, which `defeat_failures` reads as `seeds_once` does.

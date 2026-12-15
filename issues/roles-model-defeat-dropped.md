# roles-model fails `defeat dropped` in a few random worlds
> Summary: `paths::tests::random_worlds_hold_large` fails in 5 worlds at one start seed and 1 at another, under the spec's rules for forks. The model alone, not the walk. Untraced.
> Priority: normal
> Tags: perm, tests

Replay: `OSIS_ROLES_START=266925897483 cargo test -p roles-model --lib -- --ignored --exact paths::tests::random_worlds_hold_large` (about 290 CPU-s), also 277180937547. It prints each world: "trusting 18 drops lowerings [49], signed with authority, undefeated".

Not checked: which side spec/validity.md §5.4 gives. §5.2 says a fork's seeds never take what a failing removal takes, and `defeat_failures` reads that as `seeds_once` does.

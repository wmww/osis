# roles-model's rules fail in a few random worlds
> Summary: `paths::tests::random_worlds_hold_large` fails in a few worlds at four start seeds, by three checks (`defeat dropped`, `another recorded lowering void`, `defeat alike`), under the spec's rules for forks. The model alone, not the walk. Untraced.
> Priority: normal
> Tags: perm, tests

Replay: `OSIS_ROLES_START=266925897483 cargo test -p roles-model --lib -- --ignored --exact paths::tests::random_worlds_hold_large` (about 290 CPU-s), also 277180937547. It prints each world: "trusting 18 drops lowerings [49], signed with authority, undefeated".

`OSIS_ROLES_START=210336658553` fails two other checks, in a fork each, at index 210336659385 and one more: "another recorded lowering void" (node 2: [14, 47], its own or recorded by first received, is void beside the honest removals) and "defeat alike" (node 4: trusting 50 changes nothing read, yet defeats {34, 50, 54}, without it {34, 54}). Whether one cause is behind all three is not checked.

`OSIS_ROLES_START=418424417372` fails the same way, "another recorded lowering void" at index 418424418044 (no moves: the smallest world seen).

Not checked: which side spec/validity.md §5.4 gives. §5.2 says a fork's seeds never take what a failing removal takes, and `defeat_failures` reads that as `seeds_once` does.

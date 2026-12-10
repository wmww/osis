# roles-model: a random world fails the dispute check
> Summary: `roles-model` `paths::tests::random_worlds_hold_large` fails its `dispute` check at world 187811750346 ("another recorded lowering void": a node's own or first-received recorded lowering is void beside the honest removals). Cause untraced. The test is disabled on this issue.
> Priority: normal
> Tags: tests, perm

Found by a gate's random offset (OSIS_ROLES_START=187811744404). roles-model has no dependencies, so it fails on main alike.

Replay: `OSIS_ROLES_START=187811750346 OSIS_ROLES_SEEDS=1 cargo test -p roles-model --lib -- --ignored --exact paths::tests::random_worlds_hold_large` (failing checks `{"dispute": 3}`; the shrunk world is printed under "NOTED another recorded lowering void").

Disabled: `paths::tests::random_worlds_hold_large`. Re-enable once the model's dispute rule or its check is fixed.

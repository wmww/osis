# roles-model: a random world fails the dispute check
> Summary: `roles-model` `paths::tests::random_worlds_hold_large` fails its `dispute` check at world 187811750346 ("another recorded lowering void": a node's own or first-received recorded lowering is void beside the honest removals). Cause partly traced (below): an honest removal lost to a backdated end date, with no dispute shown. The test is disabled on this issue.
> Priority: normal
> Tags: tests, perm

Found by a gate's random offset (OSIS_ROLES_START=187811744404). roles-model has no dependencies, so it fails on main alike.

Replay: `OSIS_ROLES_START=187811750346 OSIS_ROLES_SEEDS=1 cargo test -p roles-model --lib -- --ignored --exact paths::tests::random_worlds_hold_large` (failing checks `{"dispute": 3}`; the shrunk world is printed under "NOTED another recorded lowering void").

Disabled: `paths::tests::random_worlds_hold_large`. Re-enable once the model's dispute rule or its check is fixed.

## Partial trace
`FAIL dispute (shrunk): removal 23 is not applied, nor where the disputes shown are trusted {20}`. The world (moves 46, 20, 11; `Setup::x_a2` 4, so X administers A2): B grants A2 admin on T1 by [A] at ts 2 (11); B removes A2 from T1 by [A] at ts 6, listing K's writes (23). X, removed from A by H at ts 6 (22) but still admin of A2, writes at ts 4, made at 7 and received by B only at 11, `A := Admin until 6` on T1 through [A2] (28, move 46: the grant above B's on B's removal path, ended at the removal). 28 ends A's admin on T1 at 6, so 23, resting on [A] at 6, does not apply; 23 does not list 28 (it never saw it), so by the removal rule 23 would cut 28. Each takes the other's ground, yet neither the walk nor the shown disputes put 23 back: the end date is not shown as a dispute the way a lowering would be. Open: whether spec/validity.md §5.3 should show an end date written through the removed grant's path (a lowering in effect) as a dispute, or the model's check expects too much. A perm/design question, not a test one: roles-model stays (it is the only check that catches a perm walk fault, `walk.rs` `sh.well` as `true`; notes/test-design.md).

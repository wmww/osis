# Properties failing on main during build steps 2a-3
> Summary: Step 3 piece 1 (45907c3997, carriage) breaks osis-sync `sims::a_peer_refusing_role_entries_plain`, `sims::a_reader_through_a_node_keeping_it_unread_plain`, `differential::histories_hold_their_closure_plain` (a node reads a thing unlike the reference) and osis-engine `closure::sync_units_are_the_models_plain_spec_sync_set_2` (not carried), `waits::every_part_given_once_joins_in_any_order_plain_spec_commits_4` (every seed); and since steps 2a-2b, osis-engine `order::held_set_decides_plain` fails at about 4 of 80 seeds (letting go of role commits giving nothing moves a `roles.0` read; held-model differs on a commit's validity); since step 3 piece 4 three fixed `order::` histories fail alike.
> Priority: normal
> Tags: engine, tests

Seen at offset 100902736118 (a gate's), each alike on origin/main and with the epochs review's fixes:
- `OSIS_ORDER_SEED=100902736133 OSIS_ORDER_LEN=60` (also 100902736160, 100902736167): "letting go of role commits giving nothing (N) moved a read: <tid> roles.0".
- `OSIS_ORDER_SEED=100902736157 OSIS_ORDER_LEN=60`: "held-model differs: validity of commit".
- `OSIS_ORDER_SEED=100902736124 OSIS_ORDER_LEN=60`: "letting go of role commits giving nothing (3) moved a read" (cause was the stood-rotation key placing, gone with delete keys; replay to check).

Causes of the others untraced.

## Step 3 piece 1 breakage
Seen at offset 751915677372, each failing alike on origin/main at 7497e453fb: sims and differential "node N reads thing M unlike the reference", closure "step N: not carried", waits "failed: seed N" at every seed, order `OSIS_ORDER_SEED=751915677375` "an addenda trigger missed". Listed in tools/known_failures.txt until carriage (notes/dependence-proposal.md Build order 3) lands whole.

The waits property mints actors now (mint admins must be) and gives node 1 each commit whole, held from its node root: node 1 still reads none of the minted things (every seed, `left` None where the writer reads values), with every commit given. Untraced.

## Fixed histories since piece 4
Since `rotation::randomize` went (step 3 piece 4), `order::a_commit_pends_again_when_its_every_part_turns_unjudgeable_spec_commits_4` fails "letting go of role commits giving nothing (5) moved a read: <tid> roles.0" (order.rs:5216), the pattern above, and `order::an_own_commit_turning_unjudgeable_stays_at_its_node_spec_commits_4` "#19: no part valid at its author" (order.rs:5254). Since `steps` and `derived` entries go only along a path through the mint admin (spec/permissions.md §3), `order::a_grant_pends_again_once_its_listed_step_falls_spec_commits_4` fails the same way (order.rs:5229, "letting go of role commits giving nothing (1) moved a read: <tid> roles.0", order #1): its grant, naming D's derived epochs to holder 1, now states the path through 4's mint admin. The first two histories rest on a grant made unjudgeable by a delete key a fallen keyset placed (interim delete keys); with derived read and sync epochs the keysets placing keys differ, so the second no longer reaches that case. Causes untraced.

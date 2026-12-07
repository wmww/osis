# Properties failing on main during build steps 2a-3
> Summary: Step 3 piece 1 (45907c3997, carriage) breaks osis-sync `sims::a_peer_refusing_role_entries_plain`, `sims::a_reader_through_a_node_keeping_it_unread_plain`, and osis-engine `waits::every_part_given_once_joins_in_any_order_plain_spec_commits_4` (every seed); osis-engine `order::held_set_decides_plain` fails at a few seeds (letting go of role commits giving nothing moves a `roles.0` read; an addenda trigger missed), as do two fixed `order::` histories; seed 10 runs for minutes.
> Priority: normal
> Tags: engine, tests

Seen at offset 100902736118, rechecked on main at 7e19263f73 (`OSIS_ORDER_LEN=60`):
- `OSIS_ORDER_SEED=100902736133` (also 100902736157, 100902736160, 100902736167): "letting go of role commits giving nothing (N) moved a read: <tid> roles.0". 100902736157 fails at PartsAway on main at a1cd66d8bb: the disputes a held set gives differ (a dispute's commit).
- `OSIS_ORDER_SEED=131017979318` (Settled): the history's purge finds no `purge_item` for its named commit (order.rs, `unwrap` on `None`).
- `OSIS_ORDER_SEED=100902736124` passes now.

Causes untraced.

## Step 3 piece 1 breakage
`sims::a_reader_through_a_node_keeping_it_unread_plain` fails at some seeds only now: `OSIS_SYNC_START=939504844239 OSIS_SYNC_SEEDS=1` fails on main, "node 1 reads thing 0 unlike the reference" (listed as a rate line).

Seen at offset 751915677372, each failing alike on origin/main at 7497e453fb: sims "node N reads thing M unlike the reference", waits "failed: seed N" at every seed, order `OSIS_ORDER_SEED=751915677375` "an addenda trigger missed". Listed in tools/known_failures.txt until carriage (notes/dependence-proposal.md Build order 3) lands whole.

The waits property mints actors now (mint admins must be) and gives node 1 each commit whole, held from its node root: node 1 still reads none of the minted things (every seed, `left` None where the writer reads values), with every commit given. Untraced.

## Fixed histories since piece 4
Rechecked on main at 7e19263f73: `order::a_commit_pends_again_when_its_every_part_turns_unjudgeable_spec_commits_4` fails "letting go of role commits giving nothing (4) moved a read: <tid> roles.0" (order.rs:5218), the pattern above, and `order::an_own_commit_turning_unjudgeable_stays_at_its_node_spec_commits_4` "#17: no part valid at its author" (order.rs:5245; a fresh node pends the grant, its author holds a part of it valid). Both histories were built on a grant made unjudgeable by a delete key a fallen keyset placed: steps and delete keys are gone (issues/deprecated-terms.md), so they likely no longer reach a commit turning unjudgeable, and their comments describe a removed mechanism. Each needs rewriting around a part made unjudgeable by a grant write on its path turning unjudgeable (spec/commits.md §4 Unjudgeable), or deleting; the first is meanwhile a fixed repro of the letting-go failure. Causes untraced.

## Seed 10 runs past 90 s
`OSIS_ORDER_START=10 OSIS_ORDER_SEEDS=1` of `order::held_set_decides_plain` did not finish in 90 s (other seeds 0..16: 2-7 s each; still running after 3.5 minutes at 15cbffb471), and seeds 8..32 went over an hour at about one core. Seen with and without the least-fixed-point `judge_gives`; not bisected. Find what the seed spends its time on (a hang, or cost growing with something).

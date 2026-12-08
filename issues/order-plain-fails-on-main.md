# order properties failing on main
> Summary: osis-engine `order::held_set_decides_plain` fails at 10 of 24 seeds on main: 8 are a part joined ahead of its epoch's rotation (issues/part-joined-ahead-of-its-epoch.md), 2 are letting go of role commits moving a read (sides, left for the forks redesign); two fixed `order::` histories rest on a removed mechanism; seed 10 runs for minutes.
> Priority: critical
> Tags: engine, tests

## Classes
At 635ec5e078, `OSIS_ORDER_START=2388029947 OSIS_ORDER_SEEDS=24` fails 10 seeds, each sorted by its failure and `OSIS_ORDER_DUMP=1`:
- **A part joined ahead of its epoch's rotation**, 8 seeds (2388029949, ...952, ...953, ...955, ...957, ...960, ...961, ...967): issues/part-joined-ahead-of-its-epoch.md. This is also the rate rise, and every older untraced seed checked falls in it too (that issue lists them).
- **Letting go moves a read** (sides), 2 seeds (...959, ...963): below.

## Letting go moves a read (out of scope: sides)
Seeds 2388029959, ...963, 100902736133, 702001733916, and the fixed history `order::a_commit_pends_again_when_its_every_part_turns_unjudgeable`: "letting go of role commits giving nothing (N) moved a read: <tid> roles.0" (order.rs `let_go_alike`). A roster read shows a grant write of a role commit that `Meta::gives` says gives nothing, and `release_entry` takes that write out of the read. Cause not traced. 100902736157 fails as "letting go of role commits giving nothing moved the disputes". All of this is let-go, fork and dispute machinery: letting go of role commits is being deleted (`davit-keep-roles2`) and the forks redesign replaces the rest (notes/priorities.md, The work 1), so it is left to them.

## Fixed histories on a removed mechanism
`order::a_commit_pends_again_when_its_every_part_turns_unjudgeable` (above) and `order::an_own_commit_turning_unjudgeable_stays_at_its_node` ("#17: no part valid at its author": a fresh node pends the grant while its author holds a part of it valid) were built on a grant made unjudgeable by a delete key a fallen keyset placed. Delete keys are gone (issues/deprecated-terms.md), so these histories likely no longer reach a commit turning unjudgeable, and their comments describe a removed mechanism. Each needs rewriting around a part made unjudgeable by a grant write on its path turning unjudgeable (spec/commits.md §4 Unjudgeable), or deleting. Both use removal flows and a forged commit, so the rewrite waits on the forks redesign too.

## Seed 10 runs past 90 s
`OSIS_ORDER_START=10 OSIS_ORDER_SEEDS=1` did not finish in 90 s (other seeds take 2-7 s each), and seeds 8..32 ran over an hour at about one core. Not bisected. Find what the seed spends its time on: a hang, or a cost growing with something.

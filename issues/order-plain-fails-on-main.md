# order properties failing on main
> Summary: osis-engine `order::held_set_decides_plain` fails at 10 of 24 seeds on main (every emphasis), up from 0 to 3 of a gate's 8 in earlier gates, not bisected; among its classes letting go of role commits giving nothing moves a `roles.0` read, and a held set gives other disputes (PartsAway); two fixed `order::` histories are built on a removed mechanism; seed 10 runs for minutes.
> Priority: critical
> Tags: engine, tests

## The rate rose
At aae9375ae2, `OSIS_ORDER_START=2388029947 OSIS_ORDER_SEEDS=24` fails 10 seeds (PartsAway 2388029949 and ...957, Purges ...952 and ...960, Keeps ...953 and ...961, RecordOnly ...955 and ...963, Addenda ...959 and ...967), and 5 of a gate's 8 failed at d5e916b49e. The kept logs of earlier gates (the common git dir's gate-logs/) show 0 to 3 of 8. Seeds ...949, ...953, ...955 and ...959 fail at 607feef3fc too, so the rise is older than it; not bisected further. With this rate every engine gate shows the test ON-BASE and pays a base build. The per-shape classes below and in issues/rotate-first-order-seeds.md were each traced at single seeds; whether one new cause sits under the rise is not known.

## Letting go moves a read (out of scope: sides)
`OSIS_ORDER_SEED=100902736133 OSIS_ORDER_LEN=60` (also 100902736160, 100902736167), and the fixed history `order::a_commit_pends_again_when_its_every_part_turns_unjudgeable`: "letting go of role commits giving nothing (4) moved a read: <tid> roles.0" (order.rs `let_go_alike`): a roster read shows a grant write of a role commit `Meta::gives` says gives nothing, and `release_entry` of it takes the write out of the read. Cause not traced here; still failing with a grant write giving where some pass of the walk applies it (spec/validity.md §4 What a node keeps), so possibly issues/role-commit-let-go-needed.md. That code is fork/dispute machinery the forks redesign (notes/priorities.md, The work 1) replaces: left until then.

`OSIS_ORDER_SEED=100902736157 OSIS_ORDER_LEN=60 cargo test -p osis-engine --test it -- --ignored --exact order::held_set_decides_plain`: PartsAway, the disputes a held set gives differ (a dispute's commit; no class words, so not in tools/known_failures.txt). Disputes: out of scope alike.

## Fixed histories on a removed mechanism
`order::a_commit_pends_again_when_its_every_part_turns_unjudgeable` (above) and `order::an_own_commit_turning_unjudgeable_stays_at_its_node` ("#17: no part valid at its author": a fresh node pends the grant, its author holds a part of it valid) were built on a grant made unjudgeable by a delete key a fallen keyset placed; delete keys are gone (issues/deprecated-terms.md), so they likely no longer reach a commit turning unjudgeable and their comments describe a removed mechanism. Each needs rewriting around a part made unjudgeable by a grant write on its path turning unjudgeable (spec/commits.md §4 Unjudgeable), or deleting. Both histories use removal flows and a forged commit, so the rewrite waits on the forks redesign too.

## Seed 10 runs past 90 s
`OSIS_ORDER_START=10 OSIS_ORDER_SEEDS=1` did not finish in 90 s (other seeds 2-7 s each), and seeds 8..32 went over an hour at about one core. Not bisected. Find what the seed spends its time on (a hang, or cost growing with something).

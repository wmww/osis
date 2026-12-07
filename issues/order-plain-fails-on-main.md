# order properties failing on main
> Summary: osis-engine `order::held_set_decides_plain` fails at a few seeds where letting go of role commits giving nothing moves a `roles.0` read, a held set gives other disputes (PartsAway), or the replaced-by-held-writes debug check fails (Addenda, not traced), both in what-a-node-keeps / sides code the forks redesign replaces; two fixed `order::` histories are built on a removed mechanism; seed 10 runs for minutes.
> Priority: normal
> Tags: engine, tests

## Letting go moves a read (out of scope: sides)
`OSIS_ORDER_SEED=100902736133 OSIS_ORDER_LEN=60` (also 100902736160, 100902736167), and the fixed history `order::a_commit_pends_again_when_its_every_part_turns_unjudgeable`: "letting go of role commits giving nothing (4) moved a read: <tid> roles.0" (order.rs `let_go_alike`): a roster read shows a grant write of a role commit `Meta::gives` says gives nothing, and `release_entry` of it takes the write out of the read. Cause guessed, not traced: `Core::judge_gives` (what a node keeps of another side: `sides`, `read_by`) disagrees with what the roster state holds. That code is fork/dispute machinery the forks redesign (notes/priorities.md, The work 1) replaces: left until then.

`OSIS_ORDER_SEED=100902736157`: PartsAway, the disputes a held set gives differ (a dispute's commit). Disputes: out of scope alike.

## Replaced by the held writes (not traced)
`OSIS_ORDER_SEED=353096499247` (`held_set_decides_plain` at `OSIS_ORDER_LEN=60`, `held_set_decides_exhaustive` at 40): Addenda, the debug check at core/engine/src/retention/replace.rs:59 fails, "replaced by the held writes vs the whole judging state" (notes/engine-retention.md). The history writes, lowers holder 1, then re-grants it write. Fails on main as it stands; cause unknown: shrink it (`OSIS_ORDER_SHRINK=1`) first.

## Fixed histories on a removed mechanism
`order::a_commit_pends_again_when_its_every_part_turns_unjudgeable` (above) and `order::an_own_commit_turning_unjudgeable_stays_at_its_node` ("#17: no part valid at its author": a fresh node pends the grant, its author holds a part of it valid) were built on a grant made unjudgeable by a delete key a fallen keyset placed; delete keys are gone (issues/deprecated-terms.md), so they likely no longer reach a commit turning unjudgeable and their comments describe a removed mechanism. Each needs rewriting around a part made unjudgeable by a grant write on its path turning unjudgeable (spec/commits.md §4 Unjudgeable), or deleting. Both histories use removal flows and a forged commit, so the rewrite waits on the forks redesign too.

## Seed 10 runs past 90 s
`OSIS_ORDER_START=10 OSIS_ORDER_SEEDS=1` did not finish in 90 s (other seeds 2-7 s each), and seeds 8..32 went over an hour at about one core. Not bisected. Find what the seed spends its time on (a hang, or cost growing with something).

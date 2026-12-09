# order properties failing on main
> Summary: osis-engine `order::held_set_decides_plain` fails at 1 of 24 seeds on main: forgetting role commits moving a read (sides); a signal's keep bound missing from the wakes (seed 294126764479, both properties); replacing judged unlike the whole state (seed 378998040185); two fixed `order::` histories rest on a removed mechanism; seed 10 runs for minutes.
> Priority: critical
> Tags: engine, tests

## Classes
With parts waiting again once their write epoch does (`atomic::wait_again`) and letting go deleted, `OSIS_ORDER_START=2388029947 OSIS_ORDER_SEEDS=24` fails at ...959 alone, below (...963, and ...948, ...960, ...965, which failed the reopen check on `Indexes::defeated` after forks piece 4, pass since the deletion).

Seed 713595071134 (`order::rotations_first_or_last_read_alike_plain`, Settled): content first and roles first pend different commits; not traced.

## Forgetting moves a read (out of scope: sides)
Seeds 2388029959, 100902736133, 702001733916, and the fixed history `order::a_commit_pends_again_when_its_every_part_turns_unjudgeable`: "forgetting role commits giving nothing (N) moved a read: <tid> roles.0" (order.rs `forgetting_alike`). A roster read shows a grant write of a role commit that `Meta::gives` says gives nothing, and `release_entry` takes that write out of the read. Cause not traced. 100902736157 fails as "forgetting role commits giving nothing moved the disputes". Forgetting happens only past a bringer's budget (spec/validity.md §4 What gives); this is fork and dispute machinery the forks redesign replaces (notes/priorities.md, The work 1), so it is left to them.

## A wake misses an applicable commit
Seed 294126764479 (`order::held_set_decides_plain` and `order::rotations_first_or_last_read_alike_plain`, Addenda, on the way to Order(0, 2)): "applied by a full scan, missed by the wakes" (order.rs:2227). Cause checked by a probe in `lost_wakes`: a stored copy pending on its write epoch, whose one part (a signal, dropped `DropFor::Other`) passed its keep bound; `takes_late` then refuses the copy (`past_signal_bound` at the raw `tx.now()`), but `wakes_of` adds `Wake::At` for `expires` only, so nothing wakes it. A fix by hand is another wake; the class goes with notes/verdicts-design.md (piece 1: the pend verdict reads time through the memo clock).

## Fixed histories on a removed mechanism
`order::a_commit_pends_again_when_its_every_part_turns_unjudgeable` (above) and `order::an_own_commit_turning_unjudgeable_stays_at_its_node` ("#17: no part valid at its author": a fresh node pends the grant while its author holds a part of it valid) were built on a grant made unjudgeable by a delete key a fallen keyset placed. Delete keys are gone (issues/deprecated-terms.md), so these histories likely no longer reach a commit turning unjudgeable (cause guessed, not traced), and their comments describe a removed mechanism. Each needs rewriting around a part made unjudgeable by a grant write on its path turning unjudgeable (spec/commits.md §4 Unjudgeable), or deleting. Both use removal flows and a forged commit, so the rewrite waits on the forks redesign too.

## Replacing judged unlike the whole state
Seed 378998040185 (`order::held_set_decides_plain`, Keeps, on the way to Order(0, 7)): "replaced by the held writes vs the whole judging state" (`retention::replace`). Fails at 50d52601b5 too. Not traced.

## Seed 10 runs past 90 s
`OSIS_ORDER_START=10 OSIS_ORDER_SEEDS=1` did not finish in 90 s (other seeds take 2-7 s each), and seeds 8..32 ran over an hour at about one core. Not bisected. Find what the seed spends its time on: a hang, or a cost growing with something.

## A bad part outside the node closure (unseen, guessed)
`apply::examine` judges a part bad by itself on arrival while its write epoch waits (`bad_alone`), but not while it waits for its thing to enter the node closure (`Reason::Outside`): such a commit applies its header, or pends whole, where a node holding the thing whole refuses it as bad input. No seed shows it yet; the fix is the same early judgement for `Outside` parts (their record is held, so they hash).

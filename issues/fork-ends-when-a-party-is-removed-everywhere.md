# A fork ends when a party is removed on every side
> Summary: vision/forks.md (network-wide resolution): when one party of a fork is removed on every side, the fork ends at every node with no user's choice. Not built: today a fork lasts until each node's user chooses. Modelled (`ForkEnd`, `ForkUndecided` `EndW`) with two gaps the rule must close: both parties removed on every side, and an end the loser undoes by backdating a removal of the ender.
> Priority: normal
> Tags: engine, perm, tess-call

The rule: when one party of a fork is removed on every side, its lowering is defeated at every node whatever its trust set; local choices on that fork drop and pending nodes (issues/no-order-takes-the-backdaters-side.md) decide. An admin standing on every side, or a party of the fork itself, ends it by an ordinary removal: no wire or API change. A fork nobody ends stays. Models: core/test/tla/forks/README.md (When a fork ends; A node with no side).

Reproducer: osis `it` `promises::a_fork_ends_once_a_party_is_removed_on_every_side` (ignored on this issue): node 0 still lists the fork after admin 2 removes party 1 (promises.rs, "node 0 lists the fork").

## Findings
- Well defined and order independent for a held set: ending a fork only drops sides, so "removed on every side" only grows, and ended forks are a least fixpoint whatever order they end in (`FE_all`: `Mono`). Nested forks end together: B removing itself ends both the fork it is in and the one its earlier removal of C made (`FE_probe`). Nothing ends without a removal beyond the forks' own (`Today`).
- **Gap: two winners.** Both parties of a fork can be removed on every side (C removes A and B, or one removes itself and C the other) (`FE_one` fails `One`). The rule must say what then: apply neither lowering (both sides' named parts excluded everywhere), or the fork stays.
- **Gap: an end is not final.** C (on every side) removes B and ends the fork; B then backdates a removal of C before it, a new fork that puts C's removal on one side only, and the first fork reopens (`FE_stays` fails `Stays`). An end lasts only where the loser cannot lower the ender (its role does not rest on the loser); a self-removal lasts (`FE_stays_final`). So readings may flip back after an end, as at any new fork.
- No gain: with the fork ended for z after only Bob (p) granted X, Q, now a member everywhere, reads nothing by that grant (`U_end_gain`; `U_end_gain_reseal` fails `NoGain` as a control). `Readable` and `LiveW` hold after an end with Bob granting (`U_end_p_read`, `U_end_z_read`); the full invariant set with both sides granting is unfinished (`U_end_p`).

## What it adds
One judgement over the walk's output: ended forks, a fixpoint over the trust assignments of the live forks (which stores already enumerate). Stores: an ended fork adds no side; the loser's side's entries are taken by no side, so any party may delete them. Cost: the losing side's writes since the fork, under epochs naming its lowering, are excluded at every node, their writers' included.

## Question for Tess
vision/forks.md (Network-wide resolution) ends a fork once a party is removed on every side, by itself or by another admin. A party removing itself ends it for good. An admin removing the loser does not: admins are equal, so the loser can backdate a removal of that admin and reopen the fork; and both parties can end up removed. Options: (1) only a party removing itself ends a fork network-wide; (2) any removal ends it, and a fork may reopen; either way, with both parties removed, neither lowering applies.

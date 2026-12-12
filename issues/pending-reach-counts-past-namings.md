# A pending thing's reach counts every naming, not roles held
> Summary: `State::fork_pending` holds pending everything `Held::reach` gives from the forked thing: things it is named on by any held grant write or record, of any validity and whatever followed. So a thing the forked actor was removed from long before the fork (or a forged naming, unchecked) blanks at a pending node, though spec/validity.md §5.2 Pending and vision say "holds a role on". Direction: step only along hops that stand in the node's reading or on some side.
> Priority: normal
> Tags: engine, perm

Reproducer: osis `it` `promises::what_a_pending_actor_was_removed_from_is_not_pending` (ignored on this issue): node 0 grants actor a read on y and removes it, then a forks; node 2, reading y by its own grant, holds y pending.

Cause: `fork_pending` reuses `Held::reach` (`mint_admin_of` and `named_on`, of any validity), the set `forks_reaching` judges stores by. Over-reach is harmless there (a store judges a few more things by every side) but at a pending node it blanks things for the user, and it never shrinks: a removal is a naming too.

Unchecked: whether a role commit with no authority on y naming a is held (`junk_signed_with_no_authority_joins_no_fork` says it joins no fork, not that it names nothing). If held, anyone can extend a pending node's blanking to any thing it reads.

Direction: the step from x to y counts only where x holds a role on y (record grant or grant) in the node's reading or on a side of the forks reaching y (`side_walks`' `roles_now`), so the set follows removals both ways. Keep `forks_reaching` as it is, or move it to the same set if that is cheap. Mind the memo: `fork_pending` must then read the rosters it steps through.

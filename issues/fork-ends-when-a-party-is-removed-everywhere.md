# An end of a fork for everyone may not last
> Summary: An admin of both sides ends a fork at every node by removing one of its parties (spec/validity.md §1.8). The one removed can date back a removal of that admin, and the fork opens again.
> Priority: low
> Tags: perm, tess-call

vision/forks.md (Network-wide resolution) says a fork counts as resolved once a party is removed on all sides. Built: whoever ends it takes a side first, and its removal's list leaves out what fell there, so that falls everywhere (osis `promises::a_fork_ends_once_a_party_is_removed_on_every_side`).

**Question for Tess**: admins are equal, so only a party removing itself ends a fork for good. Is a fork that can open again fine, or should only a party's own leave end it everywhere?

Models: core/test/tla/forks/README.md (When a fork ends).

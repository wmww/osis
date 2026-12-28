# An end of a fork for everyone may not last
> Summary: An admin of both sides ends a fork at every node by revoking one of its parties (spec/validity.md §1.8). The one revoked can date back a revoke of that admin, and the fork opens again.
> Priority: low
> Tags: perm, tess-call

vision/forks.md (Network-wide resolution) says a fork counts as resolved once a party is revoked on all sides. Built: whoever ends it takes a side first, and its revoke's list leaves out what fell there, so that falls everywhere (osis `promises::a_fork_ends_once_a_party_is_revoked_on_every_side`).

A party ends it for good by giving way (`Osis::choose_side` of its own removal).

**Question for Tess**: admins are equal, so only a party revoking itself ends a fork for good. Is a fork that can open again fine, or should only a party's own leave end it everywhere?

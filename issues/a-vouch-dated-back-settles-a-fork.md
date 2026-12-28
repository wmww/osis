# A vouch dated back turns a node round unasked
> Summary: An admin revoked by somebody whose own revoke had fallen dates back a vouch for that revoke. A node that trusted it, and was away since, puts the admin back in and asks nobody.
> Priority: normal
> Tags: perm, security

Carol revokes Dave, and only readers of the team hear of it in time. Bob revokes Carol unaware, so Dave is in again. Dave revokes Alice. Alice dates back a vouch for Carol's revoke of Dave. A node that trusted that revoke and was away since then reads Dave out and Alice in. It lists the fork, as one its trust settled. One that had heard Bob's revoke stands where it was, and one with no side is asked.

- **Who can**: not a revoked admin at will. It takes a revoke of whoever removed them, made and shown before, that fell and that no remaining admin had in time, else their nodes had vouched for it. Two who plan ahead while both are admins can prepare it, or one admin with a second identity they made admin: one makes the revoke and shows it to readers alone. Those readers must reach no other admin before the revoke has fallen.
- **What they gain**: a role again at the readers and writers who trusted that revoke and have been away since, until these choose the other side.
- **Why no rule tells it**: the same commits come about honestly where Alice had Carol's revoke in time and vouched, and Dave had not heard that when he revoked her. There the reading is right.

Direction: show such a fork to the user, not only list it. Tests: osis-perm `repro_a_vouch_dated_back_moves_no_reading_unasked`; the search is roles-model `vouch::tests::later::what_fell_moves_no_later_reading` (3 of 300,000 worlds).

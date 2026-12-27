# A grant shown to nobody but a friend counts after both are revoked
> Summary: A revoked admin's grant that nobody else ever received counts, if a friend's revoke of that admin named it and a later revoke of the friend named the friend's. It comes out when they like, with no fork and no warning.
> Priority: critical
> Tags: perm, spec, security

Modelled: roles-model `a_grant_kept_back_and_named_by_a_friend_does_not_count` (its first part reads today's rules).

Bob makes Mallory admin and gives the grant to his friend Carol alone. Carol revokes Bob, naming it. Alice, who has Carol's revoke and never had the grant, revokes Carol, naming her revoke. Bob then sends the grant: Mallory is admin, at every node, also at one trusting both revokes.

Cause: Carol's list keeps the grant against her own revoke of Bob (spec/validity.md §1.4), and Alice's keeps Carol's revoke, so nothing asks after the grant. Alice's node has Carol's list and sees an ID it cannot place, but says nothing.

**Direction**: what a revoked admin vouched for, by a list too, falls with them, but for what the revoke names (notes/studies/vouching.md, The rule). So Alice's revoke of Carol, not naming the grant, takes Carol's word for it. Modelled; to be built with the vouches of that study, or honest acts on things the revoker does not sync fall too.

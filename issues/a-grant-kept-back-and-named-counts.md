# A grant shown to nobody but a friend counts after both are removed
> Summary: A removed admin's grant that nobody else ever received counts, if a friend's removal of that admin named it and a later removal of the friend named the friend's. It comes out when they like, with no fork and no warning.
> Priority: critical
> Tags: perm, spec, security

Modelled: roles-model `a_grant_kept_back_and_named_by_a_friend_does_not_count` (its first part reads today's rules).

Bob makes Mallory admin and gives the grant to his friend Carol alone. Carol removes Bob, naming it. Alice, who has Carol's removal and never had the grant, removes Carol, naming her removal. Bob then sends the grant: Mallory is admin, at every node, also at one trusting both removals.

Cause: Carol's list keeps the grant against her own removal of Bob (spec/validity.md §1.4), and Alice's keeps Carol's removal, so nothing asks after the grant. Alice's node has Carol's list and sees an ID it cannot place, but says nothing.

**Direction**: what a removed admin vouched for, by a list too, falls with them, but for what the removal names (notes/studies/vouching.md, The rule). So Alice's removal of Carol, not naming the grant, takes Carol's word for it. Modelled; to be built with the vouches of that study, or honest acts on things the remover does not sync fall too.

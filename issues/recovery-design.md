# Recovery: a key that can take a thing back
> Summary: Parked by Tess. A key written down is one admin among others, so any admin can remove it first. One that outranks them cannot be told from a hostile admin's takeover. Candidate: a waiting period counted at each node, in which admins are told and may cancel.
> Priority: low
> Tags: tess-call, perm, keys-rethink

## Question for Tess, when taken up
Should a key written down be able to take a thing back from its admins? (1) No, as today: it serves after every node is lost, and loses to any admin that removes it. (2) Yes, with a waiting period, whose length trades protection against a quick takeover for how fast the owner gets the thing back.

## Why commits alone cannot decide
The owner's story: node N adds a key, N turns hostile, the owner takes the thing back with the key. The hostile story: N turns hostile, adds a key, takes the thing over with it. The commits are the same, and dates are the writer's word. So whatever rule keeps the owner's key keeps the hostile one.

The same holds for a key whose adding a later removal does not list. Keeping it lets a removed node backdate one of its own; dropping it undoes an honest owner's (roles-model `a_keys_grant_falls_with_its_grantor_where_the_removal_leaves_it_out`).

## The waiting period
What differs is that in the owner's story the other admins' nodes saw the key and nobody objected.
- Adding such a key tells every admin's user. For a time counted from each node's own receipt, any admin may cancel. After that the key has full effect there, and only such keys remove it.
- At length zero, whoever holds an admin node for a moment wins. At infinity only a key the thing was minted with counts.
- It protects against an admin turning hostile after the period, not inside it. Nodes differ until all have passed it, which is a fork like any.

Open: admins are equal, so who may hold a role no admin can remove; whether a thing minted with a key gives it that standing; what a node that first syncs later counts from; whether a cancel can be contested. Nothing is sealed to a key, so one that takes a thing back reads again only what a reader seals to it.

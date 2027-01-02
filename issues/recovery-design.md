# Recovery: a key that can take a thing back
> Summary: A feature that could be added, not one that osis lacks. A key written down is one admin among others, so any admin can revoke it first. One that outranks them cannot be told from a hostile admin's takeover. Candidate: a waiting period counted at each node, in which admins are told and may cancel.
> Priority: low
> Tags: perm

**First to settle, if taken up**: should a key written down be able to take a thing back from its admins? No, as today: it serves after every node is lost, and loses to any admin that revokes it. Or yes, with a waiting period, whose length trades protection against a quick takeover for how fast the owner gets the thing back.

**Commits alone cannot decide.** Node N adds a key, N turns hostile, the owner takes the thing back with the key. Or N turns hostile, adds a key, and takes the thing over with it. The commits are the same, and dates are the writer's word. The same holds for a key whose adding a later revoke does not list.

**The waiting period.** What differs is that in the owner's story the other admins' nodes saw the key and nobody objected. Adding such a key tells every admin's user; for a time counted from each node's own receipt any admin may cancel; after it the key has full effect there, and only such keys revoke it. At length zero, whoever holds an admin node for a moment wins. At infinity only a key the thing was minted with counts. Nodes differ until all have passed it, which is a fork like any.

Open: who may hold a role no admin can revoke, as admins are equal; what a node that first syncs later counts from; whether a cancel can be contested. Nothing is sealed to a key written down, so it reads again only what a reader seals to it.

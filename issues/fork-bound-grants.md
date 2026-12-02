# A grant made on one side of a holder's fork reaches the other side
> Summary: Under an admin fight on holder X, a grant on Y to X names X by tid, so on the other side a party the granter's side removed can get Y's secrets (a re-sealer seals X at its own side's keyset; Foreign re-seals into the other side's epochs) and use X's authority on Y (rotate Y with write, grant itself with admin). Next after keys through holding and sync ID = tid, with storage under a fork (Tess: soon); no simple fix exists.
> Priority: normal
> Tags: security, perm, keys, tess-call

Found: a re-sealer of Y on the other side finds the granter's box to X stale, Seal has no valid anchor left and picks that side's newest keyset of X (`seal_keyset`, core/keys/src/members.rs). Seal also picks among a fork's keysets by epoch number, so a keyset carrying a counter-removal can win by a large number.

What was tried:
- Naming X's step in the grant: a step does not identify a side (it misses read rotations, forks below X, and third admins acting after the fight).
- Fixing sealing only (a grant records the keyset of X it sealed to; Seal never falls back to the newest): closes the secret leaks but not authority, since on the other side the removed party still holds X's role on Y.
- What works: a grant records the lowerings of X the granter applied and counts, for authority and sealing, only where they all apply. It changes the permission walk, makes grants written during concurrent honest removals stop counting until re-granted, and still leaves grants made before the fork reaching both sides (in a theft nearly all of them).

Decide together with storage under a fork (notes/disputes.md).

To propose with this: take box records out of `keys.0`, so a holder's public key record carries only its keys. Readers and sync holders of things it holds a role on then see that its keys changed, not which or how many of its holders were boxed (an account's node count). The Foreign rule (spec/crypto.md §4) reads box records written with their keyset by one commit, so it is restated with it.

Also with this (Tess): a commit's signed header lists every thing and aspect it writes and every copy carries it whole, so a sync holder of T sees what else a role commit on T wrote. A header revealing only the copy's own thing (salted hashes of the others) changes how every commit is signed and checked.

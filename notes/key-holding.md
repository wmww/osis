# Key holding
> Summary: How a node learns the keys it seals to: only by reading a thing the holder holds a role on, or keys handed over by hand (pairing, single-use links); when those keys stay current and what a removal reaches; when `grant` refuses; grant notices; what readers of a thing see of its holders.

**Principle:** a node seals to holder H only by reading a thing H holds a role on, whose sync ID carries H's keys and keeps them current. Keys handed over by hand (`Osis::keys`, `Osis::grant_keys`) are the one other channel, an explicit user act: pairing uses it, and a single-use link bootstraps the rest (redeeming it gives the redeemer a role on the link's thing, so each side then reads something the other holds a role on). Core knows no profile, account or contact.

## Carriage
- T's sync ID carries the public key record of every holder on T's roster (spec/permissions.md §4 Public key record), with its evidence and carried lowerings. Only direct holders: B holding through K travels under K's sync ID, not T's.
- A node reading T that holds a holder's newer `keys.0` logs it under T. When holder M rotates, the rotator also re-keys what M holds write or admin on (spec/crypto.md §4 Encrypting under).
- **References decide what syncs, not roles**: a node with read on P but no reference to P in anything it syncs gets nothing, and `grant` refuses P's holders. A weak to P brings P's stub, whose sync ID the node follows, so P's holders' keys stay current there too.
- A thing holding a role for keys publishes a KEM key in every keyset (spec/crypto.md §3 Published KEM keys), so a granter can seal to any role of a holder whose keys it holds; one granted its first role by a granter that may not rotate it is left out until one of its rotators syncs (KEM key due).

## When keys are current
- H's keys under T are current only while some node reading T holds H's newer `keys.0`: one of H's own nodes that syncs T, or a **bridge** (a reader of T that syncs another thing H holds a role on). Otherwise T's next epochs are sealed to H's old keys, and a node removed from H opens them. So **a removal reaches what the holder's remaining nodes hold or a bridge connects**; it misses things no node of H syncs: an untold grantee, a sync-only holder (its nodes keep T unread and cannot log there), a contact who released the thing shared with H while its grant stays.
- **Grant-time staleness**: a node can hold an old keyset of A with no current source (A removed from T and re-granted later). So `Osis::grant` takes A's keys only where they are kept current: A is the public, a thing this node reads, or a current holder of a thing it reads. Otherwise it fails `UnknownKeys`; `grant_keys` grants by keys shown by hand.
- A holder left out by a block has readers that hold no current epoch of T to log under; their Stranded messages carry the keys instead, to a writer they meet (notes/keys-holders.md, Left out).
- Under a fork of H, Seal picks by epoch number, so a thief can steer re-seals to its side: issues/fork-bound-grants.md.

## Grant notices
A grantee learns of a grant only by being told or by what it already syncs; core sends nothing, and a notice may be absent. A notice is the target's locator (spec/wire.md §10), handed over by hand or written into a thing both read; redeeming it holds the target and opens it by the grantee's own claim keys. No core rule reads it. A weak reference to the target alone does not work: stubs bring X only where the referring thing's holder has a role on X.

## Contacts
Built by the account library from links (notes/accounts.md, The account library). A profile is not public; being a contact means reading the other's profile, so it is one-way. Any thing A holds a role on gives A's keys; the profile is just the conventional link target. Granting a thing read on a profile (a chat) gives its members the owner's keys until they leave it.

## What readers see
- A reader of a thing sees its roster and its holders' keys: a reader of Alice's profile sees one link thing per contact and each chat that reads the profile, when each was added, and each holder's re-keys. A reader of a multi-use link thing sees every other joiner the same way, and so does anyone holding the link text; the library's single-use default keeps a link thing to one joiner.
- A holder's public key record shows its readers the node things that signed its rotations, their grants on the holder, and every node removed and when (carried lowerings).
- Hiding this needs the readers-hidden option on the profile and link things (issues/readers-see-readers.md); readers could then not grant to each other through that thing.

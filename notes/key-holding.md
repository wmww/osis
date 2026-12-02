# Key holding
> Summary: How a node learns the keys it seals to: only by reading a thing the holder holds a role on (or keys shown by hand); when those keys are current, when `grant` refuses, how contacts and grant notices work on top, and what readers of a thing see of its holders.

**Principle:** a node seals to holder H only by reading a thing H holds a role on. H's keys travel and stay current under that thing's sync ID. Keys shown by hand (`Osis::keys`, `Osis::grant_keys`) are the one other channel, an explicit user act; pairing uses it.

## Carriage
- A thing T's sync ID carries the public key record of every holder on T's roster: creation record and current `keys.0` commits, cut to keys, with evidence and carried lowerings (spec/permissions.md §4 Public key record; spec/crypto.md §4 Carried). The roster is the role timeline's, so the mint admin counts by its record grant while it stands.
- `Engine::sync_certificates` adds them for every thing a node reads, stub followers included. A node reading T that holds a holder's newer `keys.0` logs it under T (a non-writer by deposit). When holder M rotates, the rotator also re-keys what M holds write or admin on (spec/crypto.md §4 Encrypting under).
- So "B can grant to A" means "B reads some thing A holds a role on". Core knows no profile, account or contact: nothing else is used to learn a thing's keys.

## When keys are current
- **Currency condition**: H's keys under T are current only while some node reading T holds H's newer `keys.0`: one of H's own nodes that syncs T, or a bridge (a reader of T that syncs another thing H holds a role on). Otherwise T's next epochs are sealed to H's old keys, and a node removed from H opens them. This is the accepted removal limit (a removal re-keys only what H's remaining nodes hold or a bridge connects). It covers things no node of H ever synced:
  - an untold grantee;
  - a sync-only holder, whose nodes keep T unread and cannot log there (a relay host);
  - a contact who released the thing shared with H while its grant stays (the account library's remove-contact also leaves K, which narrows this).
- **Grant-time staleness**: a node can hold an old keyset of A with no current source (A removed from T and re-granted later; the granter's last thing shared with A gone). So `Osis::grant` takes A's keys only where they are kept current: A is the public, a thing this node reads, or a current holder of a thing this node reads. Otherwise it fails `UnknownKeys`. `grant_keys` grants by keys shown by hand.
- **Only direct holders are carried**: B, holding through K, travels under K's sync ID, not T's.
- **References decide what syncs, not roles**: a node with read on P but no reference to P in anything it syncs gets nothing, and `grant` refuses P's holders. A weak to P gives P's stub, whose sync ID the node follows like P's readers, so P's holders' keys stay current there too (checked for a public P).
- **KEM keys**: every keyset of a thing holding a role carries a KEM key (spec/crypto.md §3 Published KEM keys), so a granter seals to any role of a holder it holds current keys of. A thing granted its first role by a granter that may not rotate it is left out until one of its rotators syncs and rotates (KEM key due).
- **Left out by a block**: the holder's readers lack T's current epoch, so they cannot log there; the Stranded message and stranded notice carry the keys instead (notes/holder-actors.md).
- **Holder forks** (open): Seal picks the greatest epoch number among candidates, so under a fork of H a reader's re-key or re-seal of T goes to whichever side has the higher n, which a thief can choose. Sealing on the sealer's side is the fix; dependent holders (spec/permissions.md §3) are in the same open design.

## Contacts (account library)
Core has no contacts; libs/account builds them from links.
- `Account::make` mints the account A and its profile P (mint admin A, held by A, not public) and writes dial entries on both.
- `Realm::contact_link(db, opts)` makes a single-use read link to P. `Realm::add_contact(db, link)` redeems it and records the contact in `realm:contacts.0`, taking the contact's account from P's mint admin (not from `realm:of.0`, which any writer of P sets). One redemption gives keys both ways: the joiner's account holds a role on the link's K, which the sharer administers, and the joiner reads P.
- `Realm::remove_contact(db, realm)` drops P's strong and leaves K. `Realm::contact_links(db)` lists open links; `end_link` ends one (an unredeemed link stays a bearer read of P). "Who added me" is `holders(K)` for each K.
- Being a contact is reading such a thing, so it is asymmetric (like following a private account).
- **Viral profiles**: Alice grants chat C read on P and a writer of C puts a strong to P in C; C's members then read P and hold A's keys. Leaving C ends it.
- Any thing A holds a role on gives A's keys; the profile is just the conventional link target. A public profile is the app granting the public read on P; publishing keys on the internet is a public thing or keys shown by hand.

## What readers see (accepted)
- A reader of a thing sees its roster and its holders' keys. A reader of Alice's profile P sees P's holders (one K per contact, each chat Alice made viral), when each was added, and each holder's re-keys (a K's when that contact's devices change; a chat's, its membership changes). A reader of a multi-use K sees every other joiner the same way, and so does anyone holding the link text; the library's single-use default keeps a K to one joiner.
- A holder's public key record shows its readers the node things that signed its rotations and their grants on the holder, and every node removed (the carried lowering) and when: the holder's node roster history as far as rotations carry it.
- Hiding this is possible only by composition with the readers-hidden option on P and K (issues/readers-see-readers.md): contacts would then see only P's writers, and readers could not grant to each other through that thing.

## Grant notices
A grantee learns of a grant only by being told or by what it already syncs; core sends nothing. A notice is the target's locator (spec/wire.md §10), handed over by hand or written into a thing both read (the pair's K; a chat would show every member the target and the granter's addresses); redeeming it writes a strong and opens the target by the grantee's own claim keys. No core rule reads it. Where the granter writes nothing the grantee reads (a one-way follow), there is no notice. A weak reference to the target alone does not work: Stubs bring X only where the referring thing's holder has a role on X.

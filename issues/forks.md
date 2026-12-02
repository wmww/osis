# Forks as one piece: side-bound writes, storage, box records, per-thing headers
> Summary: Proposal (not built, not modelled yet): a keyset carrying a contested lowering is the other side's; a node uses the other side's keys for nothing, and a write naming them (its step, a grant's holder keyset) applies nowhere there. That binds post-fork grants and content to their side, lets every node act at storage by its own side alone (the old storage-under-a-fork design goes), and lets box records leave `keys.0`. Fourth part: a signed header of per-thing salted hashes, each copy carrying its own thing's entry.
> Priority: normal
> Tags: security, perm, keys, sync, tess-call

The problem (formerly fork-bound-grants): under an admin fight on holder X, a grant on Y to X names X by tid, so on the other side a party the granter's side removed gets Y's secrets (a re-sealer seals X at its own side's keyset; Foreign re-seals into and carries the other side's epochs; Seal picks among a fork's keysets by epoch number) and X's authority on Y. Also: storage under a fork (notes/disputes.md) reads a party's writes as valid on both sides, against one side per party; box records in `keys.0` show readers above a holder its node count; and every copy carries the whole signed header.

Example used below: X an account, P its honest node, Q a thief; P removes Q, Q removes P backdated. Bob (Y's admin, direct) is on P's side, Carol (Y's writer, direct) on Q's.

## Design
**Principle: a write belongs to the side of the keys it names; a node uses the other side's keys for nothing.** It is "one side per party" (notes/write-path.md F6) carried to keys and steps, and it acts only where a dispute exists.

1. **Contested lowering** at node N: a held lowering that flipping N's trust in one dispute N has told or recorded would make apply (an untrusted dispute's R; the counter-removal a trusted R's seeds take). Computed by the walk's dispute probes, which already flip trust per candidate. Honest histories raise no dispute, so none is contested: nothing below changes anything without a fight (the existing "no dispute, no effect" oracle).
2. **Foreign keyset** (replaces spec/crypto.md §4 Foreign): a keyset of thing M is foreign at N when it carries a contested lowering (Carried lowerings) or its list names a foreign keyset. Read from `keys.0` and the carried commits alone, so a node above M (holding M's public key record) judges it as M's own holders do, and it never changes for a later box (fixed at the keyset's making).
3. **Carried lowerings** become hop-based: a keyset carries every explicit lowering on its thing or on anything below it that its rotator applied, until that hop is raised again (today: only lowerings that took a party below write or admin on the keyset's own thing). Each side's first rotation after a fight reaches a thing then carries that side's removal at every level above the fought thing.
4. **The other side's keys are used for nothing**: a foreign keyset's epoch is established for reading what N was boxed, and is never current, newest, listed, superseding, due-making, encrypted under, boxed into (grant, re-seal, tip add, history add), carried in a history box, an anchor or a Seal candidate. A step registering a foreign keyset does not count at N, so each side's head is its own.
5. **A write naming the other side's keys applies nowhere** (one rule, two kinds of named key):
   - every commit names steps by the delete keys its header lists (spec/crypto.md §7 Checked keys): a key placed only by held steps that do not count makes its delta apply nowhere (judged, not pending);
   - a grant names the holder keyset it seals its holder to (a new field of the grant value, the keyset Seal gives even where it leaves the holder out): where that keyset is foreign the grant applies nowhere. The walk takes contested lowerings from its trust-set walk, then redoes the walk with such grants dropped from the start, like seeds (stratified: the contested set is not recomputed). Rare, so brute force is fine.

So, in the example: Bob's first rotation of Y after the fight carries P's removal of Q; it is foreign at Carol, she never re-seals into it or carries it, and once Bob's side issues its step on Y, Bob's writes on Y (grants included) apply nowhere on Carol's side, and Carol's nowhere on Bob's. Bob's grant to X on a thing the fight has not reached yet names X's keyset of P's side, so it applies nowhere on Q's side either: the thief gets nothing through it. Pre-fork epochs carry no fight lowering, stay shared, and both sides' rotations list and carry them, so pre-fork history reaches later holders on both sides. A box one side puts in a shared epoch at its own keyset is foreign at the other side, which blocks that epoch there (an existing rule) and rotates away from it, carrying it.

**Storage (part 2)**: every node, reader or store, acts by its own side: its validity, its head, its keep rule (spec/permissions.md §5.1 What a node keeps, built). One added rule: **a node logs, deposits, stamps and deletes at a source only while the source's head is a step that counts at it**; from any source it may pull and open what it can. A store keeps one head (its own side's). Deletes rest on own-side reasons only. Loops between sides at a store sharing a head are bounded by logging again once (spec/sync-judgement.md §4).

**Box records (part 3)**: Foreign no longer reads boxes, so `keys.0` loses `sealed` (spec/wire.md field 8) and the Box records rule; a holder's public key record carries its keysets, their lists, carried lowerings, names digest and step keys. Readers above see that a holder's keys changed and its removals (spec/requirements.md "their nodes' removals"), not how many nodes it boxed. Left-out records (keyset field 5) still name left-out holders and are read only by the thing's own rotators: move them to `secrets.0` too (check at build).

**Per-thing headers (part 4)**: today the signed header lists every thing written (`aspects`, `purge`, `keys`, the path), and every copy and blob carries it whole.
- The signed header holds the commit-wide fields (version, signer, kind, ts, form, expires, undoes, blind, ephemeral, flags) and, per thing written, the hash BLAKE3(salt ‖ canonical entry) of its **entry**, sorted by value (not by tid), padded with dummy hashes to a power of two so the count leaks only coarsely.
- A thing's entry: T's tid, its aspect group, its purge items, the delete keys its deltas list (its level-2 key included), its path (with marks and purge-author index), its frontier (a lowering is on one thing), and a random 16-byte salt (random, not derived from `blind`, or anyone holding one copy could test guessed tids against the others).
- Every encryption carries the entry sealed under T's roles secret (sync for a role commit, read otherwise, as the path key does today) for each thing it carries a section of; a copy cut to T carries T's entry and the others' hashes only. Commit ID = BLAKE3(commit-wide fields ‖ the sorted hashes); the signature is unchanged over it.
- Deletes: the `Split` form, path keys and commitments, the "one path" rule (Confidentiality between readers), and the commit-wide `keys` and `purge` lists.
- Where it meets the other parts: steps and grant keysets are named inside the thing's own entry, so rule 5 is judged per entry; carried lowerings and frontiers name commit IDs, which still cover every entry; evidence already takes a commit's parts on one thing (spec/permissions.md §4).
- Check at build: every rule that reads another thing's part of the same commit (atomic grant writes across things, wraps gating headers, a rotation of things above riding in the removal's commit); each must be per thing or name what it reads. Open: a hostile writer can put two entries for one thing; a node holding the body sees both (bad input), one holding a copy sees one. Needs a rule that does not depend on which encryption arrived.

## What it deletes
- spec/crypto.md §4 Foreign as written (box-record based; re-sealing into and carrying the other side's epochs), Box records, `keys.0` field 8; ForkRot/ForkDepth's box-record predicate.
- notes/disputes.md Storage under a fork whole: the "no side needs it" delete check, one branch per side at each peer, members carrying clean bodies across, the several-forks subset check, and its holes; core/test/tla/sides becomes the record of rejected modes.
- The coherence rule's item 3 shrinks to one walk output, the contested lowerings, read by the keep rule and by Foreign (spec/permissions.md §5.1, notes/disputes.md).
- Part 4: `Split`, path keys and commitments, the one-path rule, commit-wide `keys`/`purge`.

## What users observe
- Bob and Carol each see their own side's version of every thing the fight reaches once their side has rotated it and issued a step: the other side's later writes vanish; pre-fork content stays on both.
- The thief reads what Carol's side holds and writes (a wrong default sealing keys to the attacker, as the ground rules allow), never Bob's side's later writes or Bob's grants made after the fight.
- Switching sides fetches the new side's writes and drops one's own writes made on the old side's version (they come back on switching back).
- A store serves one side for things the fight reaches; the other side's nodes sync those among themselves or through their own stores. Things outside the reach are unaffected.
- A sync holder of T sees, of a commit, only T's entry and how many things it wrote, roughly.

## Violations of the strict model it would leave (each a low issue if accepted)
- Writes made before the writer's side has a step of its own on the thing, and every write of a side with no admin there (only admins issue steps), count on both sides; the other side's nodes treat them as theirs and may hand them to their holders. Closing it would mean every commit naming its writer's write epoch (making level 2 always present and checked): an option.
- A grant whose holder has no candidate keyset names none and counts on both sides.
- Before the sides' heads split, one side's deletes at a shared store may take a body only the other side needs; that side keeps it on its own nodes. A write valid on both sides that one side superseded before any node of the other side held it is lost to the other side.
- A side that re-grants the party it removed before any of its rotations carried the removal makes later keysets the other side does not recognise as its own.
- Race (existing class): a node writes under an epoch the other side extended before it holds that box.
- A fight lowering made on a side after it has its own step is not seen on the other side (its step does not count there), so it is not told there; switching fetches it.

## What failed, and why
- **Box-record Foreign as built**: re-sealing holders into the other side's epochs and carrying them in history hands each side's content to the other side's holders.
- **Foreign by any box, retroactively** (a later box at a foreign keyset making an old epoch foreign): one box from the other side kills a shared epoch's history for later holders on both sides, and with steps it invalidates every pre-fork commit.
- **Foreign by "carries a lowering N does not apply"**: a removed party's late lowering, applied by a rotator that had not heard the removal, makes honest keysets foreign everywhere; with steps it invalidates honest commits. Contested lowerings exist only in fights.
- **Fork-bound grant counting only where all its recorded lowerings apply** (tried before): an honest lowering voided later stops the grant counting everywhere. Counting unless one is contested has no honest effect.
- **Rotating Y whenever a grantee's keyset carries lowerings Y's epoch lacks**: rotates on nearly every grant to an account that ever removed a node, O(holders) each. Every grant a rotation: the same, always.
- **No grant binding**: a post-fork grant on a thing the fight has not reached hands the other side's members the thing's history and authority, and nothing ever makes the granter's side rotate, so its later content follows through the other side's rotators.
- **Binding content by the epoch it is sealed under**: validity would depend on which encryption arrived (incidental).
- **Storage as modelled** (delete only when no side needs it, branches per side at a peer): needed only while one node acted for both sides.
- **Today's steps**: both sides' steps count, so the head is picked by depth and step ID (incidental dependence); rule 4 fixes it.

## Before building
Model first: ForkRot and ForkDepth with rule 2 in place of box records and no carrying of foreign epochs (bounded rotations, no cross-side leak, pre-fork history to later holders on both sides); the walk's stratified grant drop in roles-model `paths`; a small model of the source rule (no cross-side delete, quiesce). Also check: the built keep rule drops a role commit giving nothing, but a held keyset needs every commit it carries, so a keyset carrying a dropped invalid lowering cannot be held (likely a gap today).

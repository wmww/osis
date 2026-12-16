# A simpler rule for keys after a removal on an actor
> Summary: Proposal, modelled in core/test/tla/keys/KeyRot.tla (issues/simple-keys-build.md: cases 1-3 hold; things that read each other need one more rule): encrypt to an actor's current key (jointly if concurrent), and accept it in KEM challenges until the actor rotates, even when a removal on a downstream actor is known. Drops left-out records, re-keys, and blocked-through-actors, with zero lockout of honest members.
> Priority: normal
> Tags: keys, perm, sync, security, spec, keys-rethink

Part of `issues/simple-keys-design.md` (§4, and §7 item 2). Replaces the strict promise in `notes/keys.md` (What forces the key machinery) and `notes/priorities.md` (Not to build). Below, A is a thing, M is a thing actor holding `read` or above on A, and P is a removed party.

## The ordinary case has no gap
An admin who removes P from M can always rotate M's key, so the removal and M's new key go in **one commit**. A writer of A learns both together: peers stop accepting M's old key and writers encrypt to M's new key. Before that, they know of neither, which no design avoids.

## Where a gap can open
Only where a node on A knows of a removal on M (or further down the grant chain) while holding no key of M made knowing it:
1. **A removal further down the chain.** P holds `read` on Team, Team holds `read` on Company, and Company holds `read` on A. Team's admin removes P and rotates Team, but may not hold `write` on Company. P opens Company's key until a writer of Company rotates it.
2. **A departure on M that does not rotate M itself.** P self-removes as a reader (readers never rotate), an actor granted on M is closed/destroyed, or a timed grant's `until` passes before finalization; each waits for a writer of M to rotate M.
3. **Concurrent rotations of M.** One admin removes P and rotates M to M2 while an offline writer rotates M to M3 including P (`issues/keys-strict-model-leaks.md`, A seal to an ignorant keyset). Joint seals across M's concurrent keys prevent regressing onto M3 alone and close this case except when two removed parties pool secrets across two concurrent removals.

Today a writer leaves M out of A until M has a safe key. Left-out records, M's re-key and blocked-through-actors exist for this (`spec/keys.md` §5, §11, §12; `issues/spec-rewrite.md`, items 14 and 15).

## Rule
1. A removal or lowering below `read` on a thing actor carries the actor's new key in the same commit wherever its author may rotate.
2. A writer of A seals to M's current key (jointly across concurrent keys of M), whatever it knows of removals further down the grant chain. It never leaves M out for them.
3. A writer of a thing actor rotates it **eagerly** as soon as it learns a rotation is due (cases 1 and 2), not at its next write.
4. A normal thing A rotates **lazily** before encrypting once it learns M's new key.
5. A peer keeps accepting M's current KEM key in a KEM challenge until M publishes a newer key. Honest members of M are never locked out of A, and peers/blind stores of A never need to track stale keys further down the grant chain.

## Cost
In cases 1 and 2, P can keep fetching and decrypting new content of A under M's unrotated key during the window before M rotates:
- **It ends** once any writer of M that has heard is online and eagerly rotates M, and a writer of A rotates A before writing. With deeper chains this steps up one actor at a time.
- **It does not end by itself** where no writer of M comes online. What was written meanwhile stays readable to P.
- A writer that knows of a removal further down the chain can still write where P may read. `notes/principles.md` (a removed party reading new content is a bug) will need to reflect this window.

In return, honest members of M are never locked out of A by a removal further down the chain, and all blocked-through-actors tracking disappears.

## What it removes and leaves
- **Goes** (from `notes/keys.md`, to verify under the new design): left-out records with their causes, the re-key duty, and blocked-through-actors.
- **Stays**: names, covers, joint seals over concurrent keys, carried updates/removals, key access.

## To check
- Model cases 1–3 (including concurrent eager rotations of M under rule 3) with the nested-actor removals of `issues/simple-keys-design.md` §7 item 1: verify the gap closes once writers of M and A sync, and nodes that know and nodes that do not never rotate against each other without end.
- Verify joint seals close case 3 (concurrent safe and ignorant keys of M) without regressing onto an ignorant key.
- Things that read each other (`issues/mutual-holders-read-one-way.md`), where a removal may never be covered this way.

When `vision/` settles: update `notes/priorities.md` (Not to build), `issues/spec-rewrite.md` items 14 and 15, and `issues/keys-strict-model-leaks.md`.

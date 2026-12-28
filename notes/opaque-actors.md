# Opaque actors
> Summary: The design being built on this branch: an actor is a thing whose grants go to keys alone, and the thing behind it keeps the secrets of those keys, sealed to whoever has a role there. So nobody who sees an actor sees who may act as it. Built from the grants, revokes, vouches, forks and seals there are.

What is wanted, what was modelled, what cannot be had: notes/studies/actor-keys.md. There an actor's keys were a kind of their own, with rules of their own. Here they are key actors, and the rules are those of spec/permissions.md, spec/validity.md and spec/keys.md.

**Principle: a thing says who may do what with it. An actor only acts.** Who may act as an actor is said on the thing behind it, to those with a role there.

## The parts
- **The thing** A: data and grants, as any. Its grants are seen by those with a role on it. A is no actor, and nothing about it is open.
- **Its actor** F: a thing of its own, minted with a fresh key actor, holding no data. A grant to "A" on some thing T names F. F's tid is not found from A's, and A's not from F's.
- **Acting keys**: key actors that have admin on F. Their public halves stand in F's grants. Their seeds are kept on A, each sealed to the acting keys of the actors that have admin on A.
- **A lower role on A** has an actor of its own, made when first needed: **W** for write, with write on F; **R** for read, with read on F. Each is a thing as F is, with acting keys that have admin on it. The seeds of W's are sealed to whoever has write or above on A, those of R's to whoever has read or above.
  - So whoever may act at a level may also replace the keys of that level, and nobody replaces those of a higher one.
  - An actor X with write on A: A's seeds for W go to the acting keys of X and of X's W. Those of a level go to the levels of X that have at least that.
- **A node root** is an actor with its node's own key. It has no thing behind it.

F, W and R have no grants but to key actors, W and R. So a path is the acting key's actor, F where that is W or R, and T: never longer, and it names nobody.

## Acting
- A node holds the acting keys whose seeds it opens: with its own key, those of the things its node root has a role on; with these, those of the things such an actor has a role on; and so on down. It holds (syncs, reads) each thing on the way.
- On T it signs as F with F's acting key, or as W or R through F, by the lowest that will do.
- F's read key is sealed to its acting keys, W and R. So T's read key is sealed to F, and things minted with admin F derive theirs, all as today.

## Revoking
Ann revokes Bob from A.
1. On A: Bob's grant goes, and A's read key is rotated, as today.
2. **An acting key is due** where its seed is sealed on A to an acting key that has no more the role on A that it needs: that of an actor whose grant went, or one that was itself revoked from its actor.
3. Whoever opens a due key replaces it: with it they grant a new key actor admin on that actor; with the new one they revoke the old, with a list; and on A they seal the new seed to those left. One transaction, made at once by the revoker, by others as they see it due.
4. That makes keys due on each thing B on which A's actor has a role. A node that holds B goes on there.
5. **The list names commits on the actor itself alone.** Commit IDs of other things are nobody's business there. On each thing T the revoke strikes what the old key signed, and nodes there vouch for what they had in time (spec/validity.md §1.8), the revoker's own among them.
6. **One's own commits** a node vouches for whenever it wrote them before it heard, whatever the date of the revoke.

## Two replace one key apart
The two revokes of the old key take away each other's ground: a fork, on the actor. A node behind it that opens both new keys ends it, unasked: the one of higher ID **gives way** (spec/validity.md §1.8), by a self-revoke dated before its own revoke. The key left is due if it is open to one the other side left out, and is replaced. A replacement by one who is out, by A's own grants, always gives way where its key can be opened. Where it cannot, the fork stands: that is a revoked admin's, and as it must be.

## What is not to be seen
- F's creation record names a key. A's names whom it was minted with, and goes to nobody outside.
- A connection proves one actor's keys, not all a node holds (notes/studies/actor-keys.md, Connections).
- A session nonce is fresh for each thing and actor. What more than one party may sign is in commit form anyway (spec/commits.md §3).
- Seeds are sealed on A by name, as A's grants are seen there.

## Links
A link's key acts for one thing: it is granted on the target, with the may-grant flag, and grants the joiner's actor there. No thing stands between, whose grants would show who joined.

## Open
- **A replacement seen by an outsider alone**: Ann replaces F's key, reaches only Zoe, who follows F, and is lost. Nobody opens the new key. The seeds could go along on F too, under A's read key and padded.
- **Who wrote it, for those behind F**: a second signature, sealed for them. By it more old commits are saved, too.
- Which old rules go once no path is longer than this.

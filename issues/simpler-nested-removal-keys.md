# A simpler rule for keys after a removal inside an actor
> Summary: Proposal, not modelled: encrypt to the newest key held of an actor, even when a removal inside it is known that the key does not cover. It would drop left-out records, re-keys and most blocking through actors. Cost: in three uncommon cases a removed party can read new content until a writer of the actor rotates.
> Priority: normal
> Tags: tess-call, keys, perm, sync, security, spec, keys-rethink

Part of issues/simple-keys-design.md (§4, and §7 item 2). It is the weaker promise that notes/keys.md (What forces the key machinery) describes and notes/priorities.md lists under Not to build, so it needs Tess's decision. Below, A is a thing, M an actor with `read` or above on A, P the removed party.

## The ordinary case has no gap
An admin who removes P from M can always rotate M's key, so the removal and the new key go in **one commit**. A writer of A learns both together: it stops serving P and encrypts to the new key. Before that it knows of neither, which no design avoids. issues/simple-keys-design.md §4 says only that keys rotate lazily; it should state this.

## Where a gap can open
Only where a writer of A knows of the removal but holds no key of M made knowing it:
1. **A removal deeper down.** P is in Team, Team in Company, and Company reads A. Team's admin removes P and rotates Team, but may not be able to rotate Company. P opens Company's key until a writer of Company rotates it. A writer of A that also reads Team can know of the removal first.
2. **P leaves by itself.** A reader cannot rotate, so a writer of M has to do it after.
3. **Two changes at once.** One admin removes P while another, who has not heard, rotates M and includes P (issues/keys-strict-model-leaks.md, A seal to an ignorant keyset).

Today that writer leaves M out of A until M has a safe key. Left-out records, M's re-key and much of *blocked* exist for this (spec/keys.md §5, §11, §12; issues/spec-rewrite.md, items 14 and 15).

## Proposal
1. A removal from an actor carries the actor's new key in the same commit, wherever its author may rotate.
2. A writer encrypts to the newest key of M it holds, whatever it knows of removals inside M. It never leaves M out for one.
3. A writer of an actor rotates it as soon as it learns a rotation is due (cases 1 and 2), not at its next write.
4. A thing above rotates when it learns M's new key, as now.
5. A peer that knows M's key is out of date does not accept it in a KEM challenge. The challenge does not say which member answers, so otherwise P passes it in case 1 even at a peer that knows P is out. Honest members of M are refused there too until M rotates.

## Cost
P can read new content of A after its removal is known only in the three cases above, and usually not for long:
- **It ends** once a writer of M that has heard is online and rotates, and a writer of A then rotates before writing. With deeper nesting this goes up one actor at a time.
- **P must also get the data.** Peers that know refuse P, so it needs one that has not heard, or a hostile one.
- **It does not end by itself** where no writer of M comes online. What was written meanwhile stays readable to P.
- A writer who knows can still write where P may read. The principle that a removed party reading new content is a bug (notes/principles.md) would have to allow this.

In return no actor is locked out of A because of a removal inside it, which today can last until someone rotates M.

## What it would remove and leave
- **Goes** (from notes/keys.md, not checked under the new design): left-out records with their causes, the re-key, most of blocked through actors.
- **Stays**: names, covers, carried lowerings, key access.

## To check
- Model the three cases with the nested removals of issues/simple-keys-design.md §7 item 1: the gap closes once writers of M and A have synced, and nodes that know and nodes that do not never rotate against each other without end.
- Case 3 with concurrent keys of M: whether joint seals stay, and whether they close the gap there.
- Things that read each other (issues/mutual-holders-read-one-way.md), where a removal may never be covered this way.

If taken: update notes/priorities.md (Not to build), issues/spec-rewrite.md items 14 and 15, and issues/keys-strict-model-leaks.md.

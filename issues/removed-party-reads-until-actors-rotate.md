# A revoked party can read on until each actor above it rotates
> Summary: After a revoke inside an actor, or one whose author may not rotate, the revoked party can still fetch and open new content of what that actor reads, until a writer of each actor on the way has rotated. It can last for good where no such writer comes online.
> Priority: low
> Tags: security, keys, sync

A bug by notes/principles.md (a revoked party reading new content), kept for now: it comes from the rule that honest members are never locked out (spec/keys.md §5, §6). The model shows it ends once the writers concerned have synced (core/test/tla/keys, `KeyRot`).

## When there is no gap
Alice, an admin, revokes Bob from a thing or an actor. The revoke and the new key are one commit, so whoever hears of one hears of both. A node that has not heard goes on as before; no design avoids that.

## When there is one
1. **A revoke further down.** Bob is in Team, Team reads Company, Company reads a document. Team's admin revokes Bob and gives Team a new key, but may not write Company. Company's key is still sealed to Team's old key, which Bob has. Writers of the document that know of the revoke still write under a key Bob can reach.
2. **An end that brings no key**: a reader leaves by itself, an actor with a role is destroyed, or a timed role runs out. Those wait for a writer of the thing; a timed admin's for an admin, as no writer may end it, and meanwhile everyone writes under keys it opens.
3. **A loop** (things that read each other): also while a writer that has not heard seals to an old key (`KRC_cycle_race`).
4. **Nobody to tell.** Carol was the only member of Team that ever took a document up. Once she is revoked, no node has both Team and the document, so the document's other readers never learn of Team's new key.

5. **A void grant that handed over the key.** Alice lowers Carol, an admin, while Carol, not having heard, grants Bob again and seals the key to him. The grant applies nowhere once the lowering is known, but Bob has opened the key, and nothing makes a new one until the next rotation. Carol, still a reader, could pass him the key anyway. Rejected: a rotation for each such grant, as any reader could force them.
6. **A raise held back inside an actor.** Dana reads Team, is raised to admin there, and through Team revokes Bob from the document with a new key. A server gives a writer of the document all of that but the raise. Nothing the writer holds names the raise, so Dana's revoke fails there, and as content names the new key the writer carries it in the next one, which it sealed keys to Bob. Read from the rules, not replayed. Direction: an end is void for good (spec/keys.md §7) only where a held lowering took its authority, never where the authority was not seen.

## What Bob gets
- New content and grants change of what he could already read through that actor, at read: he cannot write by it. He must still have his old key, and reach a node that has not yet got the new one or the ciphertext some other way. A node that knows of the revoke, at any depth, serves him nothing. An unmodified node of his stops and forgets once it hears of its revoke, so this takes a modified one.
- Nothing he could not read before his revoke: no other things, no role.

## When it ends
- 1 to 3: once a writer of each actor on the way is online and has synced, one step at a time up the chain, and a writer of the document then writes. Actors rotate as soon as such a node knows, so this is the time until their writers sync. If an actor has no writer that comes online, it does not end.
- 4: when a member of Team takes the document up, or an admin of the document acts.
- What was written meanwhile stays readable to Bob.

An admin of the document who wants it closed at once can rotate by revoking or lowering the actor in question.

## Directions, none studied
- A writer that knows of a revoke further down leaves that actor out until it has a new key. This closes 1, and locks the actor's honest members out meanwhile: which spec/keys.md promises against (Nobody is locked out).
- For 4: a way for an actor's nodes to find the things it has a role on, without showing strangers anything.

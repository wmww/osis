# A revoked party can read on until each actor above it rotates
> Summary: After a revoke on an actor, or one whose author may not rotate, the revoked party can still fetch and open new content of what that actor reads, until a writer of each actor on the way has rotated. It lasts for good where no such writer comes online.
> Priority: normal
> Tags: security, keys, sync

A bug by notes/principles.md, kept for now: it comes from the rule that honest readers are never locked out (spec/keys.md §5, §6). Where an admin revokes Bob from the thing itself there is no gap: the revoke and the new key are one commit.

## When there is one
1. **A revoke further down.** Bob has a role on Org, Org reads Company, Company reads a document. Org's admin revokes Bob and gives Org a new key, but may not write Company, whose key is still sealed to Org's old one. Writers of the document that know of the revoke still write under a key Bob can reach.
2. **An end that brings no key**: a reader leaves by itself, or an actor with a role is destroyed.
3. **A loop** (things that read each other): also while a writer that has not heard seals to an old key.
4. **Nobody to tell.** Carol was the only one of Org that ever took a document up. Once she is revoked, no node has both Org and the document, so its other readers never learn of Org's new key, nor drop what she writes there later.
5. **A void grant that handed over the key.** Alice lowers Carol, an admin, while Carol, unaware, grants Bob again and seals the key to him. The grant applies nowhere once the lowering is known, but Bob has opened the key. Rejected: a rotation for each such grant, as any reader could force them.
6. **A raise held back on an actor.** Dana reads Org, is raised to admin there, and through Org revokes Bob from the document with a new key. A server gives a writer of the document all of that but the raise. Dana's revoke then fails there, and the writer carries the new key in its next one, which it seals to Bob. Read, not replayed. Direction: an end is void for good (spec/keys.md §7) only where a held lowering took its authority, never where the authority was not seen.

## What Bob gets, and until when
New content and grants change of what he could already read through that actor, at read, and what was written meanwhile stays readable to him. He must keep his old key, run a modified node, and reach a node that has not yet got the new key or the ciphertext some other way: one that knows of the revoke, at any depth, serves him nothing.

1 to 3 end once a writer of each actor on the way has synced, one step at a time up the chain, and a writer of the document then writes (osis-keys `a_removal_settles_and_shuts_the_party_out`). 4 ends when someone with a role on Org takes the document up. An admin of the document can close it at once by revoking or lowering the actor in question.

## Directions, none studied
- A writer that knows of a revoke further down leaves that actor out until it has a new key. Closes 1, and locks the actor's honest readers out meanwhile (spec/keys.md, Nobody is locked out).
- For 4: a way for an actor's nodes to find the things it has a role on, without showing strangers anything.

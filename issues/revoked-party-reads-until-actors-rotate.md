# A revoked party can read on, and its writes count, until each actor above it rotates
> Summary: After a revoke on an actor, or one whose author may not rotate, the revoked party can still open new content of what that actor reads, until a writer of each actor on the way has rotated, and what it writes as the actor goes on counting where nobody brings the succession. It lasts for good where no such party comes online.
> Priority: normal
> Tags: security, keys, sync

vision/permissions.md (Indirect revocation) calls this best-effort. It comes from the rule that honest readers are never locked out (spec/keys.md §5, §6). Where an admin revokes Bob from the thing itself there is no gap: the revoke and the new key are one commit. Nor where the revoker may replace the keys of every actor that comes in between: it does so at once (spec/actors.md §8).

## When there is one
1. **A revoke further down.** Bob has a role on Org, Org's actor reads Company, Company's actor reads a document. Org's admin revokes Bob and replaces the keys of Org's actor, but has not the role on Company to replace those of its actor, whose seeds are still sealed to the old ones. Writers of the document go on under a key Bob can reach.
2. **An end that brings no key**: a reader leaves by itself, or a thing whose actor has a role is destroyed.
3. **Two things whose actors read each other**: until somebody behind each has acted (notes/keys.md, Sealing to actors).
4. **Nobody to tell.** Carol was the only one behind Org's actor that ever took a document up. Once she is revoked, no node has both the document and the actor's newer keys, so its other readers never learn of them, and what she writes there as the actor goes on counting for them (spec/sync-judgement.md §2 Key units). Nothing found closes it without a node holding both; having the revoker deliver the succession everywhere would make one node needed online.
5. **A void grant that handed over the key.** Alice lowers Carol, an admin, while Carol, unaware, grants Bob again and seals the key to him. The grant applies nowhere once the lowering is known, but Bob has opened the key. Rejected: a rotation for each such grant, as any reader could force them.

## What Bob gets, and until when
New content and grants change of what he could already read, at read, and what was written meanwhile stays readable to him. He must keep his old key, run a modified node, and reach a node that has not yet got the new key or the ciphertext some other way: one that goes by the succession serves him nothing.

1 to 3 end once somebody behind each actor on the way has synced, one step at a time, and a writer of the document then writes (osis-keys `a_revoke_settles_and_shuts_the_party_out`). 4 ends when someone else behind the actor takes the document up. An admin of the document can close it at once by revoking or lowering the actor in question.

## Directions, none studied
- A writer that knows of a revoke further down leaves that actor out until it has new keys. Closes 1, and locks the actor's honest readers out meanwhile (spec/keys.md, Nobody is locked out).
- For 4: a way for those behind an actor to find the things it has a role on, without showing strangers anything.

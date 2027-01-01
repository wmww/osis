# A revoked party can read on until each actor above it rotates
> Summary: Indirect revocation is best-effort by `vision/permissions.md` (Indirect revocation): after a revoke behind an actor, the revoked party may still read or act on downstream things until each intermediate actor and target rotates. One unrelated corner (a void grant that handed over a data key) stays open here.
> Priority: low
> Tags: security, keys, sync

`vision/permissions.md` (Indirect revocation) defines indirect revocation as best-effort: revocation is effective once the relevant actors' acting keys and target data keys rotate, which may wait where the revoking node does not sync a downstream thing or lacks write/admin on an intermediate thing. Items 1 to 4 below are that expected behaviour under opaque actors, not a bug.

## Where indirect revocation waits (expected by `vision/permissions.md`)
1. **A read-only hop.** Bob has a role on Org, Org's actor reads Company, Company's actor reads a document. Org's admin revokes Bob and replaces Org's actor's acting keys, but lacks write/admin on Company to replace Company's actor's keys. Writers of the document keep encrypting under a data key Bob can reach until a writer/admin of Company rotates Company's actor's keys and a writer of the document rotates its data key.
2. **An end that brings no key**: a reader leaves by itself, or a thing whose actor has a role is destroyed.
3. **Two things whose actors read each other**: until somebody behind each has acted (notes/keys.md, Sealing to actors).
4. **Nobody to tell.** Carol was the only one behind Org's actor that ever synced a document. Once she is revoked, no node left behind Org holds that document to push Org's new key unit there, until someone else behind Org opens it (or connects to its peers) or an admin of the document revokes Org's actor. **The concern, to look at once the new design is built**: this has no end of its own, and until then what she writes there as Org's actor goes on counting for the document's other readers, beside what she reads.

## Remaining corner (not indirect revocation)
5. **A void grant that handed over the key.** Alice lowers Carol, an admin, while Carol, unaware, grants Bob again and seals the data key to him. The grant applies nowhere once the lowering is known, but Bob has opened the key. Rejected: rotating for every void grant, as any reader could force rotations.

1 to 3 end once somebody behind each actor on the way has synced, one step at a time, and a writer of the document then writes (osis-keys `a_revoke_settles_and_shuts_the_party_out`). 4 ends when someone else behind the actor syncs the document.

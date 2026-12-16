# A hostile writer's delete of a needed certificate blob stands
> Summary: A writer of S can Delete the one record or list blob a store keeping S in a blind store holds; nothing logs it there again until S's certificates of that kind change, so a reader pulling from that store alone lacks those records meanwhile (spec/sync-store.md §6 Certificate blobs states it).
> Priority: normal
> Tags: sync, security, keys-rethink

Honest writers delete a certificate blob at a store only beside a winner shown there, so none deletes a needed one; a hostile writer, signing under the head write key, can. Relogging whenever a store shows an own certificate blob deleted with no winner storms: a store also drops entries for room, and its stream does not tell that from a Delete. Fix: bound the relog as spec/sync-judgement.md §5 bounds bodies (once per source per change of ground: head move, certificate change, its state in the peer's record), then drop the stated gap from the spec.

# Data keys: who is left without one, and who keeps one too long
> Summary: Gaps of one data key per thing. Somebody put out behind an actor goes on reading and writing below it where nobody is left to bring the new keys there; a void grant hands over a key; a reader waits for a writer to seal to it; smaller ones.
> Priority: normal
> Tags: keys, sync, engine, security

That a revoke behind an actor takes time to reach what the actor reads is as vision has it (vision/permissions.md, Indirect revocation) and no fault. These are.

## Somebody out goes on
- **Nobody left to bring the new keys.** Carol was the only one behind Org's actor who ever synced a document that the actor writes. Org revokes Carol. No node behind Org now holds the document, so none tells its readers that the actor's keys changed. Until somebody does, they count what Carol writes there as the actor, and seal to the old keys. It ends when somebody behind Org opens the document, or an admin of it revokes the actor; neither need ever happen. To look at once the rebuild stands (issues/design-pass.md).
- **A void grant hands over the key.** Alice lowers Carol, an admin. Carol, unaware, grants Bob and seals the key to them. The grant counts nowhere once the lowering is known, but Bob opened the key, and reads on until the next one. Rejected: a new key for every void grant, as any reader could then force one at will.
- **A used single-use link** still reads: a second party with its text reads the target as the link's actor until a node of the sharer's syncs and ends it.

## Somebody in waits
- **A missing seal waits for a writer.** A reader that holds the key may not seal it to another that lacks it. Seen by hand before actors had keys of their own, and not reproduced: a node paired into an account read none of five contacts' profiles until one of each contact's own nodes was back.
- **A key made under a commit that is held back** is frozen (spec/keys.md §14): its readers read what is under it and hand it to nobody, for as long as its author likes.
- **After a fork, a later reader may lack old keys.** Rita revokes Pat, and the new key on that side carries an old key j, so all who hear of it drop j's record. Pat, unaware, lowers Rita. Wes, on Pat's side, cannot tell whether j came from after Pat's revoke, so the new key Wes makes does not carry it. Nell, who joins later, does not read what is under j until somebody on that side who kept the record writes.
- **Content by somebody who does not write T** reaches T's blind stores only through a writer of T.

## Cost
- **A reader who may let others in can force new keys**, one a pass: by a grant with a seal to a key no longer current, or by freezing a derived thing at a false key. An admin ends it by taking that power away. A seal born stale and one that went stale look alike, and the second has to bring a new key (spec/keys.md §4 Due).

Not modelled: core/test/tla/README.md, What no model covers.

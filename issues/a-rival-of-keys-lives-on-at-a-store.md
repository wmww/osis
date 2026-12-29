# At a blind store a revoked admin's rival keys stay good for ever
> Summary: Who was once admin behind an actor makes a rival set of its keys. No honest succession can replace that set, so the fork never ends at a store, which takes no side: it goes on serving that party ciphertext and grants, and taking entries it stamps. No reader takes them, and they push out nobody's. How far a store should go beyond that is a choice for Tess.
> Priority: low
> Tags: security, sync, spec, tess-call

By nature: vision/forks.md has a store sync every side and choose none, and it sees keys alone. The room is settled (spec/sync-store.md §5 Sides; `attack_more::a_rival_of_replaced_keys_pushes_nobody_out`). What is left, for as long as the fork stands, which is for good if the hostile party likes:
- It gets the thing's new ciphertext and grants, with no key to it.
- **Nobody deletes there what was stamped before the fork**: a delete needs a key of each current set (spec/sync-store.md §4). So what is superseded or purged since stays, and counts to the room.
- **`full` is told to all** as the hostile side finds no room, so an honest writer's status names the store as full though it takes all that one writes.
- Who made many successions ahead of the honest one has the store before it: 2^-k of the room is left the honest side after k of them, beside what is free.

**Choice**: a store with a user to ask could let them name the keys that count, as a reader's user chooses a side (spec/validity.md §5.2). That ends all four there. One without a user stays as it is. Going by what came first instead is worse where the hostile party was quick: such a store refuses every honest node for good.

Cousin: issues/store-serves-by-no-side.md.

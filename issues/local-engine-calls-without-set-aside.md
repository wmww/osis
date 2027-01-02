# A fault in peer data at the end of a local sync write closes the node
> Summary: Sync's own engine writes run a whole transaction end over data peers wrote. Most acts there do not set a faulting item aside, so one fault closes the node. No trigger is known.
> Priority: normal
> Tags: security, engine, sync

`close_pass`, `note_complete_pass`, `shredding`, `released`, `revoke_done` and `tick` are `local` calls: an error fails the step (notes/sync-driver.md, Failures). The fault is not theirs but of an act at the transaction's end. The drop table takes one as the item's own (`drops::act_steps`), and vouches, covers, re-snapshots and keys do in steps of their own; the other acts of `end_flows`, `end_drops` and `end_settle` do not.

**Taking the error at the call does not mend it** (by reading): the faulting key stays due, so the end of every later transaction faults on it too. An arrival then fails, and so does the transaction that is to set it aside (`Engine::set_aside_arrival`), as does each write of the app. The node would be up and store nothing.

**Direction**: the end sets the faulting key aside and tells. That needs each act to take one key and its verdict, where most settle a whole table in one call (issues/verdict-remnants.md, No one driver), and an answer for each to what is left undone until the next open, and whether that is safe. A thing not let go of or a history row not dated is a leftover. A validity flip or the node closure not followed is not: content of somebody revoked would stand.

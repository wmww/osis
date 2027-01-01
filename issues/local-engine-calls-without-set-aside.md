# A fault in peer data at the end of a local sync write closes the node
> Summary: Sync's own engine writes run a whole transaction end over data peers wrote. Most acts there do not set a faulting item aside, so one fault closes the node. No trigger is known.
> Priority: normal
> Tags: security, engine, sync

`close_pass`, `note_complete_pass`, `shredding`, `released`, `revoke_done` and `tick` are `local` calls: an error fails the step (notes/sync-driver.md, Failures). The drop table already takes a refusal as the item's own (`drops::act_steps`); the other acts at the end (`end_flows`, `end_drops`, `end_settle`) do not. **Direction**: the end sets the faulting key aside and tells, as `take_units` does. First each act needs its answer to what is left undone until the next open where its key is aside, and whether that is safe: a vouch owed, a cover, a thing let go of, a history row not dated. Most of them settle a whole table in one call and name no key of a fault.

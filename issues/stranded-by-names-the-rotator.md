# A stranding names the rotator, not who wrote the box that fails
> Summary: `UnitSync::stranded_by` and the `stranded` notification's `by` name the rotators of the read epochs a node lacks; a writer that replaces a holder's box at an honest writer's epoch with junk strands it while the status names the honest writer, so an admin acting on it removes the wrong party.
> Priority: normal
> Tags: engine, keys, security

Cause: `Engine::stranded` (core/engine/src/sync/stranded.rs) reads `Core::rotator` of each current read epoch lacked. A box at an existing key may be written by any writer of the thing (a box put later, notes/forks-principle.md), and a junk one looks like any other. So W rotates honestly boxing R; H writes over R's box at W's epoch with junk; R is stranded `by` W. The asked re-seal heals R, but the floor (notes/principles.md, The floor for a hostile writer) needs the admin to see H.

Also named, rightly or not: an honest rotator that left the node out for want of its keyset.

Direction: per epoch lacked, name the author of the commit that wrote the box the node holds there (the rotator where none is held, or the rotation wrote it), judged from what is held; where that commit is compacted away, the rotator or nobody. Then say in spec/sync-status.md §3 what `by` names: whoever wrote what the node cannot open, not a verdict.

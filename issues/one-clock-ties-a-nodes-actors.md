# One clock for all ties a node's actors together
> Summary: A node stamps its next commit above every `ts` it holds, on whatever thing and as whichever of its actors. So whoever shares a thing with one of its actors can set the time of what another of them writes, and two who compare see one node.
> Priority: normal
> Tags: security, engine, spec

By reading, not run. `next_ts` (osis-engine) takes the one `Hlc` of the node, which `apply_verified` moves to the `ts` of each commit it applies (spec/crdt.md §2.2 Clock, Next stamp). A `ts` up to `MAX_DRIFT` ahead of the wall clock is taken.
- M writes on a thing that it shares with the node's actor F, at a `ts` some minutes ahead. The node's next write as its actor G, on a thing M's friend reads, is stamped one above that, to the millisecond and the logical count: G and F are of one node.
- With nobody hostile, `logical` counts on through what F receives and G writes within one millisecond.

Every other byte said between nodes is kept apart by actor (notes/sync-opens.md, What others are told).

**Direction**: what a stamp must be above is what the write is meant to beat: the held writes of the things it touches, and the author's own. So the clock would be read per thing written, from what is held there, and no clock of the node's kept. To check first: what else relies on a node's stamps rising over all its things (`Engine::pass_place` does not; the listing order, undo and the ephemeral commit that follows a durable one may), and that a commit on several things, already public as such, takes the greatest of them.

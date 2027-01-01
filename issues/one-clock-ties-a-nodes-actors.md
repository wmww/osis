# One clock for all ties a node's actors together
> Summary: A node stamps its next commit above every `ts` it holds, on whatever thing and as whichever of its actors. So whoever shares a thing with one of its actors can set the time of what another of them writes, and two who compare see one node.
> Priority: normal
> Tags: security, engine, spec

By reading, not run. `next_ts` (osis-engine) takes the one `Hlc` of the node, which `apply_verified` moves to the `ts` of each commit it applies (spec/crdt.md §2.2 Clock, Next stamp). A `ts` up to `MAX_DRIFT` ahead of the wall clock is taken.
- M writes on a thing that it shares with the node's actor F, at a `ts` some minutes ahead. The node's next write as its actor G, on a thing M's friend reads, is stamped one above that, to the millisecond and the logical count: G and F are of one node.
- With nobody hostile, `logical` counts on through what F receives and G writes within one millisecond.

Every other byte said between nodes is kept apart by actor (notes/sync-opens.md, What others are told).

**What rests on a node's stamps rising over more than the thing written** (by reading):
- **A succession of F**, over all of F's: it takes by its date what a commit of F does on any thing at a later `ts`, and nobody speaks unasked for what it surely takes so (spec/actors.md §4.2, §5.5). Stamped by the thing behind F alone, it would take what another node of F's wrote while its clock ran ahead.
- **Undo and redo** over a scope of several things, over all the node wrote, as whichever actor: `pick` (osis) takes the newest of the node's own commits by (`ts`, ID). Without one clock, somebody whose clock is ahead on one thing makes Undo revert the edit before the last, and two edits of one millisecond go by ID.

Nothing else does. Merge, purges, settings, snapshots, grants, the basis and words compare stamps on one thing; an undo is above what it undoes as it touches the same things; relay-only commits are told apart by ID; a listing over several things is ordered by `ts`, which two nodes' clocks order no better.

**Direction**: stamp a commit above what is held on the things it touches and above all its author's that is held anywhere, which ties nothing: an author is one actor to everybody. A succession goes above all its actor's. First undo needs another order for what the node itself wrote: a place in its own writing, kept beside each own commit across restarts and never sent. `received` does not do: it is the wall clock, which repeats and goes back. That is new permanent data and a change of what undo goes by, so it is designed first.

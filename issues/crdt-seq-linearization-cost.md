# Some edits of long texts still cost a pass over the whole text
> Summary: Most edits of a long text or list cost what they change (osis-crdt `small_joins_follow_cached_placement`). Some still place every element again.
> Priority: low
> Tags: performance, crdt

A face of issues/work-grows-past-change.md. The full list: the module doc of osis-crdt's `seq_lin`. What a design could still take away:
- **Moves** around a cycle that was broken, or that close one: exact following needs a second cycle breaker.
- **256 or more siblings at one anchor**, and deltas too large for following to pay. That bounds a hostile delta to about two passes.
- **Writers**: `DeltaBuilder` copies the state where a reset lies above the position.
- **Texts at a `Slots` position**: a join that changes the register embeds every slot again.

Not checked since c720ead263.

# Lists and texts keep a few bytes per element ever deleted
> Summary: A list or text element's place leans on its neighbour, so a deleted element's record stays until a reset prunes its writes (spec/crdt.md §4.2; a late insert may name it, appends chain through the whole history), as does an expired one others' position or flag writes keep (spec/crdt.md §4.7): a few bytes per element ever deleted (notes/growth.md; Sequence tombstones row), in memory and on disk, against spec/requirements.md Scale (no growth from churn).
> Priority: low
> Tags: crdt, tess-call

**Tess question:** restate spec/requirements.md Scale to allow a few bytes per deleted list or text element, or change positions to lean on nothing?

Positions that lean on nothing end the growth but cost longer places on live elements, interleaving, harder moves and weaker run compression.

# A leaving node drops its writes on one reader's word
> Summary: a node that leaves (or releases) drops its own unsynced writes once a reading source reports holding them (spec/sync-status.md §2); a hostile reader can report falsely and the writes are lost. This goes past "hostile readers can only waste storage" (notes/promises.md, hostile-readers). Found by the adversarial review (d7d3beb921), by reading.
> Priority: normal
> Tags: sync, security

Direction: a write counts as held elsewhere only on evidence the reader can't forge (its own signed statement of the commit IDs it holds, checked against what it could hold), or by two independent sources, or by the writer seeing the write come back from another node. Pick the simplest that closes it; test with a reader that lies.

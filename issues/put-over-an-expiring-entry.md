# A value put over an expiring or purged entry goes with it
> Summary: A whole value put at a map key that already has an entry writes only the fields that differ, into the old put's entry; when that put expires or is purged, the newer value is gone too.
> Priority: normal
> Tags: crdt, engine, purge

Run (engine histories), each reading an empty map at every node:
- `B.puts("k", "brief").expiring(HOUR), C.puts("k", "lasting"), wait(2 * HOUR)`
- `A.keeps(DAY), B.puts("k", "wrong"), C.puts("k", "right"), A.purges("wrong")`

C set a whole value with no expiry, after B's, and nobody purged it. The entry is B's creation (spec/crdt.md §5.6), C's delta holds only the name that differs, and a write in an entry whose creation is gone shows nothing. Two nodes agree, so no comparison of nodes finds it.

For expiry the writer can know: a put over an entry that ends sooner than the put has to make an entry of its own, holding the whole value. For a purge it cannot know ahead. The purge design (issues/purge-history-expiry.md, rule 6) removes the element the purged delta created, so it keeps this loss: the removal would have to spare an entry a later put set.

**What vision says**: when a delta expires, the value becomes what it would have been had that delta never been made. Without B's put, C's stands. So C's value must survive both the expiry and the purge of B's: this is a fault, not a choice.

**To look at with the purge build**: what a put of a whole value means. If it says "the value here is this", its delta should hold all it needs to stand alone, whatever becomes of older deltas. Writing only the fields that differ saves bytes and ties the new value to the old put. What that would cost: the size of rewriting a large entry, and edits made meanwhile inside the old entry, which merge with a put today.

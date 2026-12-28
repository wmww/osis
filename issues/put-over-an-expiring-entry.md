# A value put over an expiring or purged entry goes with it
> Summary: A whole value put at a map key that already has an entry writes only the fields that differ, into the old put's entry. When that put expires or is purged, the newer value is gone too.
> Priority: normal
> Tags: crdt, engine, purge

Run (engine histories), each reading an empty map at every node:
- `B.puts("k", "brief").expiring(HOUR), C.puts("k", "lasting"), wait(2 * HOUR)`
- `A.keeps(DAY), B.puts("k", "wrong"), C.puts("k", "right"), A.purges("wrong")`

vision: when a delta expires, the value becomes what it would have been had that delta never been made. So C's value must survive: a fault, not a choice. The entry is B's creation (spec/crdt.md §5.6), and a write in an entry whose creation is gone shows nothing. All nodes agree, so no comparison finds it.

For expiry the writer can know: a put over an entry that ends sooner makes an entry of its own with the whole value. For a purge it cannot. To look at with the purge build (issues/purge-history-expiry.md, rule 6): should a put of a whole value hold all it needs to stand alone? The cost: the size of rewriting a large entry, and edits made meanwhile inside the old entry, which merge with a put today.

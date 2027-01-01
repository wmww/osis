# A `set` may still remove what its writer did not read, where a removal it rests on ends sooner
> Summary: A whole `set` that cannot keep a position for as long as it lasts itself is made again as a replace, which resets what did not read there with all else.
> Priority: normal
> Tags: crdt, engine

By reading, not run. spec/crdt.md §9 View leaves what did not read where it is. But `resolve` (osis-engine, engine/write.rs) turns each `Op::Set` into an `Op::Replace` where what the set keeps is held by a write that ends before the new delta and is no element of its own (an undelete). A replace is a reset, so elements that the writer's schema cannot type, and those whose blobs are not here, go too.

Direction: write again only the elements so held, each as a new one, as `Writer::renewing` does for the others, and drop the replace.

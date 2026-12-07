# A node keeps a thing's secrets for good on a stale public grant
> Summary: `rotation::lost::role_here` counts the public's role wherever the node holds the public's grant, synced or not, and the lost-access drop judges by it. A node that stops syncing A while holding a public grant of A only as another commit's certificate never receives the public's removal, so it keeps every secret of A for good, its own sealed history epochs included, against "unsync all → zero".
> Priority: normal
> Tags: engine, keys, retention

`role_here`'s comment ("an outdated grant held gives only the open boxes") holds for boxes taken, not for secrets kept. No read results (A's content goes with the unsync), but secrets of A stay with nothing synced to attribute them to. The exception (spec/sync-set.md §2 The node's role: "but for the public's") exists so a node enters a public thing a strong reaches without a stub.

Options:
1. **The public counts where A's grants count**, like any holder: drop the exception, and enter a public thing reached by a strong through its stub in the carrying unit, as for any granted thing. Removes a carve-out; check every route into a public thing still brings its stub.
2. Keep the exception for entry and the closure walk, but judge the lost-access drop without it. Two roles where there was one.

The carve-out review (notes/principles.md, A carve-out is a design smell) chose option 1. The exception patches entry, and a stub brings entry the way it does for every granted thing.

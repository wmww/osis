# A paste fails when a clipboard dot is inside a placement row
> Summary: `Op::Paste` finds a clipboard dot only where it is a placement row's first, so a paste may fail though spec/crdt.md §5.7 says it succeeds, by how the writer's cache was built. No API exposes paste yet; the writer falls back to inserting, and replicas agree.
> Priority: low
> Tags: crdt

Repro: set "one two three", `cut_dots(4, 4)`, delete those 4, round-trip the state through `encode_snapshot`/`decode_snapshot`, then `Op::Paste { dots, at: 9 }` fails, and on the live state succeeds. Fix: `Lin::index` looks a dot up by the row holding it, and the slice is cut at elements.

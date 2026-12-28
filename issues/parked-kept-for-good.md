# An entry no node can read stays until an upgrade
> Summary: What a node cannot read (a later build's commit, a wrap of an unknown suite) is kept and handed on for good, though its writer withdrew it. And a blind store lets go of a role entry of the thing's own units that it cannot read.
> Priority: normal
> Tags: sync, engine, tess-call

- **Withdrawn commits** (by reading): `read/ground.rs` judges no entry of a commit not held; `pends_unjudged` excludes `Reason::Parked`. spec/versioning.md §2 asks a node to store and relay what it cannot read. Direction: relay it while a source standing by it shows it, as any pending commit (notes/pending.md, Where it is not followed), and the carve-outs for parked commits go. **For Tess**: does an older build owe a longer relay than the writers' own?
- **At a blind store** (`Holding::Kept`, `Holding::Wanted`) an unreadable role entry of the thing's kept unit is refused as bad, so a store of an older build loses a newer one's role commits, against spec/versioning.md §2. A reader keeps the same entry.
- **In a permissions unit** nothing unreadable is taken, as anyone who knows an actor's tid may write there (spec/sync-store.md §3 Taken on their own signature). The cost: an older build does not pass on a newer one's role commits there. The alternative: a role commit's signature, author and path stay readable by every later format.

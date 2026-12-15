# A parked entry stays until an upgrade, though its writer withdrew it
> Summary: An entry of a commit pending as parked is never judged and is left out of the unjudged grace (`Engine::pends_unjudged`), so it stands in a reader's own store, shown to other readers, until an upgrade reads it. A withdrawn parked commit stays at every older-build reader for good, each showing it to the others. The pending rule (notes/pending.md) says keep it only while a ground source shows it.
> Priority: low
> Tags: sync, engine, tess-call

Cause checked by reading: `read/ground.rs` judges no entry of a commit not held; `pends_unjudged` excludes `Reason::Parked`. Model: core/test/tla/converge `UJC_keep_local` fails `Grounded` (an input that never comes, kept until judged).

spec/versioning.md §2 asks a node to store and relay what it cannot read. Direction: relay it while a source standing by it shows it, as any pending commit (notes/pending.md, Where it is not followed): the parked carve-outs in `pends_unjudged`, `read/ground.rs` and the quiet oracles go. Needs Tess: whether an older build owes a longer relay than the writers' own.

# An entry no node can read stays until an upgrade
> Summary: What a node cannot read (a later build's commit, a wrap of an unknown suite) is kept and handed on, though its writer withdrew it: at every older build for good. And a blind store lets go of a role entry of the thing's own units that it cannot read.
> Priority: normal
> Tags: sync, engine, tess-call

**In a permissions unit** nothing unreadable is taken, by any node: anyone who knows an actor's tid may write there, and any amount was kept and passed on (spec/sync-store.md §3 Taken on their own signature). The cost: an older build does not pass on a newer one's role commits there (spec/versioning.md §2). It is one arm of `Streams::take_body` and `validity::readable`, so easily changed until a format is released. The alternative: a role commit's signature, author and path stay readable by every later format, so that they are judged first.

**At a blind store** (`Holding::Kept`, `Holding::Wanted`) an unreadable role entry of the thing's kept unit is refused as bad, so a store of an older build loses the thing's role commits of a newer one, against spec/versioning.md §2. A reader keeps the same entry.

**Withdrawn commits.** Cause checked by reading: `read/ground.rs` judges no entry of a commit not held; `pends_unjudged` excludes `Reason::Parked`. Model: core/test/tla/converge `UJC_keep_local` fails `Grounded` (an input that never comes, kept until judged).

spec/versioning.md §2 asks a node to store and relay what it cannot read. Direction: relay it while a source standing by it shows it, as any pending commit (notes/pending.md, Where it is not followed): the parked carve-outs in `pends_unjudged`, `read/ground.rs` and the quiet oracles go. Needs Tess: whether an older build owes a longer relay than the writers' own.

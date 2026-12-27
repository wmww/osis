# An entry no node can read stays until an upgrade, whoever brought it
> Summary: What a node cannot read (a later build's commit, a wrap of an unknown suite) is kept and handed on without judging who made it. Anyone who knows an actor's tid can put any amount of it into the actor's permissions unit, at every node syncing that. And a commit its writer withdrew stays at every older build for good. A blind store does the opposite: it lets go of a role entry it cannot read.
> Priority: normal
> Tags: security, sync, engine, tess-call

**From strangers** (run in the sync `World`): node 1 has M's permissions unit alone and no role on M. It logs there an entry whose wrap is in the clear, its suite byte 99, the bytes junk. M's admin and a node keeping M in a blind store both take it and keep it, and the one passes it to the other. No signature is asked, as there is none to read; nothing counts it, up to `MAX_BLOB` each. Cause: `Streams::take_body` keeps `Opening::NotOpen` under `Holding::Open` and `Holding::Read`.

**At a blind store** (`Holding::Kept`, `Holding::Wanted`) the same entry is refused as bad, so a store of an older build loses the role commits of a newer one, against spec/versioning.md §2.

The two rules meet here: keep what you cannot read, and take under a permissions unit only what a grant once allowed (spec/sync-store.md §3). Choices: a role commit's signature, author and path stay readable by every later format, so that they are judged first; or the unreadable is kept under a permissions unit only while a source with a role on the actor shows it.

**Withdrawn commits.** Cause checked by reading: `read/ground.rs` judges no entry of a commit not held; `pends_unjudged` excludes `Reason::Parked`. Model: core/test/tla/converge `UJC_keep_local` fails `Grounded` (an input that never comes, kept until judged).

spec/versioning.md §2 asks a node to store and relay what it cannot read. Direction: relay it while a source standing by it shows it, as any pending commit (notes/pending.md, Where it is not followed): the parked carve-outs in `pends_unjudged`, `read/ground.rs` and the quiet oracles go. Needs Tess: whether an older build owes a longer relay than the writers' own.

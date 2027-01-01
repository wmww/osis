# api-build-6
> Summary: A gate's hold builds from the live worktree, where notes/build.md says a hold runs copies.

`tools/heavy` copies binaries for a plain `cargo test`, and notes/build.md (Heavy lock) says later edits do not reach a hold. A gate's hold is `tools/gate.sh --held`, which runs `cargo test` itself once the lock is taken, often minutes later. Edits made meanwhile are built and tested in place of the commit gated. Either the gate makes its copies before it waits, or it refuses a tree that is not the commit it began with, and the note says so.

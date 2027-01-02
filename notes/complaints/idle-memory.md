# idle-memory
- `tools/memprof` records next to nothing of the engine's, sync's and osis's test binaries and says ok (`0 KB live in 2 stacks`): they allocate through mimalloc, past the recorder. Taking out the `#[global_allocator]` line of the crate's `tests/it/main.rs` for the run mends it. The tool should fail where it saw almost nothing, and notes/test-harnesses.md should say so.

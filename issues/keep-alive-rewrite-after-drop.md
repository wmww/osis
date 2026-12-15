# A kept value can be rewritten once after its handle is dropped
> Summary: The rewrite timer checks that the `KeepAlive` lives, then waits for the write lock and commits. A drop in between lets one rewrite land later, so the value lives one expiry too long.
> Priority: low
> Tags: osis

`core/osis/src/keep.rs`. `runtime::keep_alive_rewrites_until_dropped` allows one late rewrite.

Fix: take the write lock, then check. The drop must wait for a rewrite in progress, but not where its own thread holds the lock (a `KeepAlive` dropped inside a write), which would deadlock.

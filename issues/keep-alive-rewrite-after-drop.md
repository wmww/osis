# A keep-alive rewrite can land after its `KeepAlive` is dropped
> Summary: osis `keep.rs`: the rewrite timer checks `alive`, then waits for the write lock and commits; a drop between the check and the commit lets one rewrite land after `drop` returns, however late, so the value lives one expiry past it. Direction: the check and the commit as one step that a drop waits on, without a lock order a drop inside a write can deadlock.
> Priority: low
> Tags: osis

notes/ephemeral.md (Values that live while their author is there) says the value is rewritten while its `KeepAlive` lives. `renew`'s callback loads `alive`, then takes `h.write()` and commits; `KeepAlive::drop` only stores `false`. Under load the wait for the write lock or the commit can outlast any real-time sleep, which is how `runtime::keep_alive_rewrites_until_dropped` failed once with a 100 ms sleep after the drop. That test now allows exactly one late rewrite, with no timing assumption.

A fix must not make a drop wait on a lock its own thread holds: a `KeepAlive` dropped inside a write (or an event callback, if those run under the node lock) while the rewrite holds `alive` and waits for the write lock would deadlock. One shape: the callback takes the write lock, then checks `alive` under it; `drop` stores `false` and then takes and releases the write lock unless this thread holds it.

# A blind store learns more than the spec says
> Summary: Breaks spec/sync.md §2 and spec/sync-store.md §2: a node keeping a thing in a blind store should learn only counts, sizes and timing of what the thing holds, but it sees which things hang together, members' rosters, addresses it can guess, and what else a role commit wrote.
> Priority: normal
> Tags: tess-call, security, sync, spec, keys-rethink

Asked of Tess in issues/roster-shown-past-promise.md. Each way was found by reading the spec; no model checks what a blind store learns. The cause: what it sees follows from how delivery works, never checked against the promise.

- **Things linked at rest.** One blob is wrapped under each kept unit that carries it, and stored once. So a blind store holding an account's things reads off which carry which, and which commits touched several. Fix: encrypt anew per kept unit, at a storage cost.
- **Holder stubs followed upward.** A node follows a stub of every holder of what it holds, and of their holders. So a store of a shared document follows each member account's roster, its nodes and their changes. Direction: a node keeping a thing in a blind store follows no holders, and a reader follows them only up to its own things.
- **Addresses can be guessed.** A unit's address comes from the tid alone, so anyone knowing a tid sees who asks for it. Fix: add something a stranger lacks, or state it.
- **Headers of role commits** name every thing and aspect the commit wrote. Fix: issues/per-thing-headers.md, or state it.
- **The filter** a node shows on connecting tells anyone who knows a thing's public values that the node keeps it (issues/privacy.md).

Allowed by the spec: that a store knows whose account it works for, and that units share a writer.

Not checked since 6e62ad9cc8.

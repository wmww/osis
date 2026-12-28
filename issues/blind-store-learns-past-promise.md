# A blind store learns more than counts and sizes
> Summary: A node keeping things in a blind store sees which of them hang together, can guess addresses, and reads some headers. What should be promised is open.
> Priority: normal
> Tags: tess-call, security, sync, spec

**For Tess**, with issues/per-thing-headers.md and issues/privacy.md: for alpha, hold "a blind store learns only counts, sizes and timing" as written, each item below a bug at its cost, or promise less and name what shows? That it sees the grants of what it keeps, and of the actors those reach, is as vision/permissions.md has it (Privacy).

Found by reading the spec; no model checks what a blind store learns.
- **Things linked at rest.** One blob is wrapped under each kept unit that carries it and stored once, so the store reads off which commits touched several things it holds. Fix: encrypt anew per kept unit, at a storage cost.
- **Addresses can be guessed.** A unit's address comes from the tid alone, so whoever knows a tid sees who asks for it.
- **Content headers** name every thing and aspect the commit wrote to a reader of any of them.

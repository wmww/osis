# fork-unlike
> Summary: The world shrink of a 120-step fork seed found no smaller candidate in its 10-minute hold and was stopped for a gate; tracing by hand needed a probe test.

- `OSIS_WORLD_SHRINK=1` on seed 953788512289 ran 600 s wall (about 2000 CPU-s) under `tools/heavy` without one smaller failing candidate, then was stopped past `heavy`; no limit sized for a world shrink exists. A by-hand probe (the script as a Rust literal, a dump of each node's held commits, epochs and pending per step) found the cause in a few runs. A `driver::replay`-style entry point taking a script from an env var, and a per-node dump helper on `World`, would have saved writing both.
- The cause was only visible by tracing which epoch an entry's wrap opened under; nothing in the trace names a wrap's epoch.

# Standardize ephemeral signals
> Summary: Consider removing the relay-only special case for ephemeral signals (`+~`) so `+` and `~` are orthogonal: ephemeral signals behave like durable signals held in memory instead of on disk. Wait for Tess to discuss before implementing.
> Priority: normal
> Tags: tess-call, spec, engine, sync, api

**Tess question:** drop the relay-only special case so ephemeral signals (`+~`) follow the same rules as durable signals, only held in memory, or keep fire-and-forget delivery in some form?

## Current asymmetry
The AK markers `+` (ephemeral) and `~` (signal) are not orthogonal today (spec/data-model.md §2, notes/ephemeral.md):
- **Ephemeral value aspects (`+`)** behave like durable value aspects, held in memory instead of on disk: they sync and merge among running holders, catch up late joiners, and follow the thing's `retention^.0` setting while in memory.
- **Ephemeral signals (`+~`)** are special-cased as **relay-only** commits (spec/commits.md §2, spec/sync-compaction.md §2): pushed directly to currently connected peers, held by no one, never listed, never replaceable, and ignoring `retention^.0`.

## Proposed change
Make `+` mean "held in memory instead of on disk" for signals as well as values:
- Ephemeral signals go through the ordinary ephemeral (memory) commit path, with the same rules as durable signals (spec/history.md §7): governed by `retention^.0`, listed in `fired()` and replaceable while kept in memory, and synced to late joiners only while a running holder still keeps them in memory (before restart, expiry, or the keep window passing).
- Removes the entire `relay-only` commit/storage class from spec, wire, engine, and sync: no `RelayGate`, `MAX_RELAY_BLOB`, delivered/seen dedup tables and floors, relay push path, or 3-way durable/ephemeral/relay-only commit clash rules.

## Trade-offs to discuss before implementing
- **No fire-and-forget primitive:** under spec/history.md §7, a signal under the default "no history promised" refuses fires because nothing keeps them. Without relay-only, live events (call rings, pings, rapid UI events) either need a short `keep` window and `expires` on the thing (so late joiners within that window still see them, and an admin must configure retention unless expiry alone suffices) or must be modeled as an ephemeral value aspect (which coalesces rapid back-to-back writes).
- **Latency and blind store caps:** going through normal memory commits uses the store-log + fetch path rather than direct push, and held fires count against blind stores' ephemeral caps until their keep bound or expiry passes.
- **Middle ground to consider:** whether a signal under "no history promised" (or an explicit option) should ever deliver to live listeners without storing, or whether dropping fire-and-forget entirely is the cleaner model.

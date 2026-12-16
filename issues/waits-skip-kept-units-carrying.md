# Waits and status skip the kept units carrying a thing
> Summary: spec/sync-status.md §3 judges a thing's status and a wait on it by every unit carrying it; the engine's `carrying` gave only the thing's own units, so a reader's x in t's readable closure reads synced, and a wait on x ends, while t's kept unit (served to t's blind store) has not taken x's writes.
> Priority: normal
> Tags: sync, engine

Cause checked before the keys changed, to check again in `per_unit/units.rs` `carrying`: it listed x's thing unit, and x's own kept unit where x is kept at readers, never t's kept unit whose scope holds x. A probe (t an actor at node 0, x minted with admin t, t shared Sync with node 1 and Read with node 2, node 1 away, node 0 writes x): `carrying(x)` at node 0 is `{x thing}`; `status().things[x]` reads `Synced` once node 2 holds the write. `Engine::carrying`'s doc says it includes the units holding the thing; the code does not.

Direction: either the spec narrows a thing's units to its own (a blind store of t then shows only in t's status and waits), or `carrying` adds the kept units whose scope holds x, at a cost per kept unit's scope change. `Osis::status` and `wait_synced` both read `carrying`, so they agree either way.

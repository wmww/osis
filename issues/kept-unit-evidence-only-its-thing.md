# A kept unit carries its thing's certificates only
> Summary: Guessed from reading, not reproduced: the engine names certificate copies per read thing with its unit {T} (`evidence::kept`, `Engine::certified_of`), and `bodies_at` gives a kept unit T's certificates alone, filtered by `outside`. spec/permissions.md §4 Evidence of a unit wants the evidence of every body under the kept unit, so a closure thing D whose writers write along paths T's writers do not would pend at a reader served by keepers alone.
> Priority: normal
> Tags: engine, sync

Cause: guessed (`core/engine/src/sync/bodies.rs` `sync_bodies_read`, `bodies_at`; `core/engine/src/evidence/kept.rs` adds each read thing as a unit joined with itself alone).

Test first: T strongs D. Account B (not T's writers) holds write on D, and B's node writes D along [B's node, B, D]. A reader of T whose only peer is a keeper of T then fetches T's kept unit. Expected by spec: B's grant to its node, as a copy under T's kept unit, so D's commit applies. Suspected: it is missing and the commit pends.

Design context: notes/evidence-design.md (Cost findings touching evidence).

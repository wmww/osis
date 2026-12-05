# Strip and delete rules no test catches
> Summary: Delete and stub rules that survive their plants: a part dropped as covered strips under no purge on replace, a certificate or record blob deleted by levels with no basis, chain stubs at sync hops, a local chain hop's log check, the public clause of lost access, and the store key `register` judges by; each needs a small test that fails without it.
> Priority: low
> Tags: tests, sync, engine

- `strips` (engine/src/sync/bodies.rs): a part dropped as covered strips only where its aspect is under purge on replace. Planted to strip under any history: no osis-sync `it` or engine lib test fails. `deletes::a_reader_receives_a_part_whose_cover_was_covered_whole_*` names it, but the reader counts a stripped part covered through its cover's cover, so it reads alike. The observable loss is history: a reader of an aspect keeping history should still fetch the replaced version from a store. A plain own replace in `sync::tests_facts` keeps the body (not dropped as covered), so an engine test needs the compaction that drops it.
- `cert_delete_basis` (sync/src/read/live.rs `delete_item`): a writer's Delete by levels of a certificate or record blob. Planted to `None`: no osis-sync `it` test fails (no `delete_keys::` test deletes a certificate or record blob).
- Chain stubs at sync hops (engine/src/sync/units.rs, the `chain_holders(core, c, o, &a, Role::Sync)` stubs beside the read hop's): planted to an empty set, no `stubs::` or `holding::` test fails.
- Lost access's public clause (engine/src/rotation/lost.rs `loss_seen`, `*h == Tid::PUBLIC || was_ours(core, h)`): planted to `was_ours(core, h)`, no `public::` or `stubs::` test fails, and no hand case where it matters was found: test it or drop it.

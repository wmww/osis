# held-model catches nothing the engine's own tests miss
> Summary: Planted faults in the engine paths held-model judged (apply, pend, validity, retention, purge, history, evidence, kept-unit scopes) found no catch by held-model that another test lacks; the engine tests no longer use it. Left: the crate, its own properties and `addresses` in the osis-sync history harness (the test-architecture job).
> Priority: normal
> Tags: tests, held-model

**Measured** (`tools/mutate.py`, random `tools/plant_sites.py` sites, main at 78f761ccb3):
- `order::held_set_decides_plain` (held-model on via Cfg::model), 79 sites in apply/{validity,atomic,waits,mod,walks}, retention/{mod,snapshot,purge,compact,freed,bounds,leaving,needed}, undo: 14 caught. 12 by the harness's own checks (engine end and index checks, alike orders, the node keeping every body), 1 by a coverage floor, 1 (snapshot.rs `facts_of`'s retain flipped) by held-model alone in the harness, but 15 engine default tests catch that one too (retention::tests_carried, shred, validity, ...). 65 not caught by the property at all, model or not. The first 4 sites also ran `_exhaustive`: none caught.
- evidence::the_derivation_agrees_with_the_model_{plain,large}, 24 sites in engine evidence/: 5 caught, every one also by the evidence counts, walk or engine tests that do not use the model.
- closure::kept_unit_scopes_are_the_models_plain, 20 sites in sync/{units,set}.rs: none caught.
- Not measured: held-model `addresses` as the osis-sync history harness's quiet model, and the sync differential (disabled on issues/differential-classes.md).

**Engine tests**: osis-engine no longer depends on held-model. The order harness keeps its own checks (index rebuilt from scratch, alike orders, the node keeping every body, reopens); its Cfg::model, tests/it/held.rs and the tests judging only through the model went (held_model_agrees_on_purge_rights, kept_snapshot_replaced_at_latest_death_any_order, kept_text_snapshot_replaced_at_the_re_delete, judged_under_the_walks_side_after_every_ingest, live_body_dropped_as_covered_is_judged, removals_judged_whatever_else_waits). The evidence differential (the_derivation_agrees_with_the_model_{plain,large}, hand.rs) went; counts, walk and engine tests stay. The closure property is `closure_kept_as_edits_land_is_its_walk_afresh_plain` (`Engine::check_closure` after each edit).

**Left**: held-model's crate and its own properties (about 630 CPU-s in gates selecting it), and `addresses` as the osis-sync history harness's quiet model: measure that use, then retire the rest.
- Modules no production test uses (strong_tree, connlived, excerpt, edits, fetch, freed, overlap, reconcile, strip, undo): 2,760 / 1,540. connlived and overlap serve open design questions (issues/connection-lived-data.md, issues/overlap-among-valid-commits.md): keep them only while those are open.
- addresses: 1,010 / 300, used by the osis-sync history harness alone.

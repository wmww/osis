# held-model catches nothing the engine's own tests miss
> Summary: Planted faults in the engine paths held-model judges (apply, pend, validity, retention, purge, history, evidence, kept-unit scopes) found no catch by held-model that another test lacks; narrow or retire it (notes/principles.md, Model before building; keep a model only while it earns it).
> Priority: normal
> Tags: tests, held-model

**Measured** (`tools/mutate.py`, random `tools/plant_sites.py` sites, main at 78f761ccb3):
- `order::held_set_decides_plain` (held-model on via `Cfg::model`), 79 sites in apply/{validity,atomic,waits,mod,walks}, retention/{mod,snapshot,purge,compact,freed,bounds,leaving,needed}, undo: 14 caught. 12 by the harness's own checks (engine end and index checks, alike orders, the node keeping every body), 1 by a coverage floor, 1 (snapshot.rs `facts_of`'s retain flipped) by held-model alone in the harness, but 15 engine default tests catch that one too (retention::tests_carried, shred, validity, ...). 65 not caught by the property at all, model or not. The first 4 sites also ran `_exhaustive`: none caught.
- `evidence::the_derivation_agrees_with_the_model_{plain,large}`, 24 sites in engine evidence/: 5 caught, every one also by the evidence counts, walk or engine tests that do not use the model.
- `closure::kept_unit_scopes_are_the_models_plain`, 20 sites in sync/{units,set}.rs: none caught.
- Not measured: held-model `addresses` as the osis-sync history harness's quiet model, and the sync differential (disabled on issues/differential-classes.md).

**Cost**: held-model's share of `held_set_decides_plain` is about 120 of 580 CPU-s (460 with it off); about the same share of `_exhaustive`. Engine gates: about 230 CPU-s of model in order::, 48 evidence, 2 closure. Gates selecting held-model also run its own 19 properties, about 630 CPU-s.

**Narrowing** (lines: held-model src / its tests / adapters in engine tests):
- Modules no production test uses (strong_tree, connlived, excerpt, edits, fetch, freed, overlap, reconcile, strip, undo): 2,760 / 1,540. connlived and overlap serve open design questions (issues/connection-lived-data.md, issues/overlap-among-valid-commits.md): keep them only while those are open.
- The order oracle (model, roles, thing_history, types, gen): 2,730 / 3,080 / held.rs 1,050 plus `Cfg::model` and its floors in order.rs. No unique catch; the harness keeps its own oracles.
- evidence: 1,830 / 1,600 / evidence/mod.rs and hand.rs 630. No unique catch; the derivation's own tests stay.
- addresses: 1,010 / 300, used by closure.rs (no catch) and the osis-sync history harness: measure the harness use before cutting it.

# Test design
> Summary: The test architecture by measurement: every test system in core/, what it claims, what it costs, what planted faults show it catches alone and why; the target set per subsystem and the steps toward it.

Principle (notes/principles.md, Tests are designed like the system): each subsystem states its few properties; each property is checked by the cheapest system that can reach it, and no two systems check one property unless the second catches what the first cannot. A system stays while planted faults show it catching what nothing else does, or while it is the only check of a stated property; else it goes.

## Inventory
Gate cost: CPU-s per gate that selects it (properties, `~/.cache/osis/prop-costs`) or G instructions (default tests, `/home/ai/osis-profiles/`, by module).

| system | claims | gate cost | shares with |
|---|---|---|---|
| default tests per crate (hand worlds, one rule each) | each spec rule has a test that fails without it | engine lib 835 G, engine `it` 1,103 G, osis-sync `it` 1,662 G, osis 227 G, others under 100 G each | everything below |
| debug end checks (rebuild, index, verdicts, rows: notes/test-harnesses.md, Debug checks) | incremental state equals state from scratch, in every debug test | about 15% of engine and sync instructions | every engine test is also one of these |
| crdt properties against crdt-model (`tests_model`, `tests_decoder`, stream/walk/paged against whole) | the join equals the model's lawful join; paged and streamed forms equal the whole | about 150 CPU-s (osis-crdt or below) | osis-crdt lib examples (66 G) |
| crdt-model's own tests | the reference CRDT obeys its laws | 21 G | nothing in production |
| perm `paths_*_agree` against roles-model | the incremental walk equals roles-model's walk | about 200 CPU-s (osis-perm or below) | perm hand worlds (`paths/hand*.rs`, a copy of roles-model's), engine index check |
| roles-model's own searches | the role rules meet their liveness and safety laws | 2,300-4,800 CPU-s, only when roles-model changes | nothing in production |
| engine rotation lib tests (`rotation::tests*`) | spec/keys.md rules one by one | 424 G (the costliest module) | rotation properties, keys `it` |
| engine rotation properties (`rotation_holds`, forks, without-history, derived, left-out, ...) | no departed holder reads later content; every holder ends reading everything | about 900 CPU-s | rotation lib tests |
| engine apply and retention properties (paged, addenda, forged copies, waits, parts, shred, covered drops, tree ends) | what a node shows is a function of the commits it holds | about 300 CPU-s | engine `it` validity, shred, setting |
| order harness (`held_set_decides`, `rotations_first_or_last_read_alike`) | the same, over random histories in every order | 600-700 CPU-s; disabled on issues/class-of-row-differs.md | the properties above |
| osis-sync `it` modules on `LocalPeer`-free product nodes (notes/sync-test-harness.md) | each sync rule end to end | 1,662 G | engine sync facade tests |
| sync differential (`differential::histories_hold_their_closure_plain`) and its oracle (reference twins, node closure model) | at quiet every node holds its node closure and reads as its account's twin | 0 (disabled on issues/differential-classes.md); its 18 hand worlds about 120 G | sync `it` |
| sync sims (`sims::scenarios_hold_their_closure_plain`) | the same under named fault schedules | 0 (disabled on issues/sims-lossy-storm.md) | the differential |
| osis-sim sweep (core/test/sim) | engines converge under faults with an oracle gossip standing in for sync | about 220 CPU-s | engine order properties |
| disputes and caught-up properties (osis-sync) | stores serve every side of a fight; caught up holds what the source holds | about 130 CPU-s | sync `it` disputes, streams |
| TLA (`converge`, `forks`, `net`) | design questions still open | by hand only | nothing in production |
| conformance vectors, fuzz | wire bytes; peer bytes never panic | 7 G; fuzz check build only | codec tests |

Harnesses: `LocalPeer` (engine delivery by unit, notes/test-harnesses.md), the sync `World` and `history::world_of` (fixtures copied per test).

## Measurements
Method: random `tools/plant_sites.py` sites per subsystem (seeded), each run by `tools/mutate.py` against the subsystem's own crate tests, default and properties at gate size (`--include-ignored`, every non-property ignore skipped). A catch is attributed to a system by the failing test's module, its property, or the panic's place (an end check). Unique: no other system fails.

### held-model (retired)
Planted faults in every engine path it judged (apply, pend, validity, retention, purge, history, evidence, kept-unit scopes; 123 sites at 78f761ccb3) found no catch by held-model that another test lacked: `held_set_decides_plain` with the model caught 14 of 79, 12 by the harness's own checks, 1 by a coverage floor, 1 by the model alone in the harness but by 15 engine default tests too; the evidence differential 5 of 24, each also by the counts, walk or engine tests; the kept-unit scope property none of 20. Its 15,000 lines and about 630 CPU-s per selecting gate went. Its findings stay in the notes citing them; the crate is in git history (`git show a3678cccca:core/test/held-model/README.md`).

What stayed of it is the node closure the sync differential checks against (`harness::node_closure`, 250 lines, written from spec/sync-set.md §2), measured below.

### Node closure (sync differential oracle)
Sites in engine sync/units.rs, set.rs and evidence (14), run against osis-sync, osis-engine and the sim. So far: no plant caught by a model clause (the node closure model) or the reference alone; the one differential hand world that failed did so on a harness quiet check. Two plants nothing catches: units.rs `c == Class::Stub` as `true`, `tx.core.node_root != Some(y)` as `true`.

The oracle's cost is the reference twins, not the model (model under 1% of a profile): the twins' ingest was about 8% of all osis-sync `it` instructions while only 18 tests read it; now only `oracle_world` hands commits to them.

### perm
Sites in perm paths and graph (10), against osis-perm (with osis-engine and osis for the first two). Every plant caught by a perm hand world was caught by the roles-model properties as well, and the reverse; one plant (`walk.rs` `it.live` as `true`) nothing catches.

# Test design
> Summary: The test architecture by measurement: every test system in core/, what it claims, what it costs, what planted faults show it catches alone and why; the target set per subsystem and the steps toward it.

Principle (notes/principles.md, Tests are designed like the system): each subsystem states its few properties; each property is checked by the cheapest system that can reach it, and no two systems check one property unless the second catches what the first cannot. A system stays while planted faults show it catching what nothing else does, or while it is the only check of a stated property; else it goes.

## Inventory
Gate cost: CPU-s per gate that selects it (properties, `~/.cache/osis/prop-costs`) or G instructions (default tests, `/home/ai/osis-profiles/`, by module).

| system | claims | gate cost | shares with |
|---|---|---|---|
| default tests per crate (hand worlds, one rule each) | each spec rule has a test that fails without it | engine lib 835 G, engine `it` 1,103 G, osis-sync `it` 1,662 G, osis 227 G, others under 100 G each | everything below |
| debug end checks (rebuild, index, verdicts, rows: notes/test-harnesses.md, Debug checks) | incremental state equals state from scratch, in every debug test | about 15% of engine and sync instructions | every engine test is also one of these |
| crdt-model's own tests | the reference CRDT obeys its laws | 21 G | nothing in production |
| perm `paths_*_agree` against roles-model | the incremental walk equals roles-model's walk | about 200 CPU-s (osis-perm or below) | perm hand worlds (`paths/hand*.rs`, a copy of roles-model's), engine index check |
| roles-model's own searches | the role rules meet their liveness and safety laws | 2,300-4,800 CPU-s, only when roles-model changes | nothing in production |
| engine rotation lib tests (`rotation::tests*`) | spec/keys.md rules one by one | 424 G (the costliest module) | rotation properties, keys `it` |
| engine rotation properties (`rotation_holds`, forks, without-history, derived, left-out, ...) | no departed holder reads later content; every holder ends reading everything | about 900 CPU-s | rotation lib tests |
| engine apply and retention properties (paged, addenda, forged copies, waits, parts, shred, covered drops, tree ends) | what a node shows is a function of the commits it holds | about 300 CPU-s | engine `it` validity, shred, setting |
| order harness (`held_set_decides`, `rotations_first_or_last_read_alike`) | the same, over random histories in every order | 600-700 CPU-s | the properties above |
| osis-sync `it` modules on `LocalPeer`-free product nodes (notes/sync-test-harness.md) | each sync rule end to end | 1,662 G | engine sync facade tests |
| reference check (`history::check`) over hand worlds (`reference::`, a few `flows::`) | a node reads a thing only as its account's twin, handed every commit, reads it | in osis-sync `it` | sync `it` |
| sync sims (`sims::scenarios_hold_their_closure_plain`) | the same under named fault schedules | 0 (disabled on issues/sims-lossy-storm.md) | the reference check |
| osis-sim sweep (core/test/sim) | engines converge under faults with an oracle gossip standing in for sync | about 220 CPU-s | engine order properties |
| disputes and caught-up properties (osis-sync) | stores serve every side of a fight; caught up holds what the source holds | about 130 CPU-s | sync `it` disputes, streams |
| TLA (`converge`, `forks`, `net`) | design questions still open | by hand only | nothing in production |
| conformance vectors, fuzz | wire bytes; peer bytes never panic | 7 G; fuzz check build only | codec tests |

Harnesses: `LocalPeer` (engine delivery by unit, notes/test-harnesses.md), the sync `World` and `history::world_of` (fixtures copied per test).

## Measurements
Method: random `tools/plant_sites.py` sites per subsystem (seeded), each run by `tools/mutate.py` (each plant runs only the tests that reach it) against the subsystem's crate tests, default and properties at gate size (`--include-ignored`, every non-property ignore skipped); a system that might catch alone is run against the plants others miss. A catch is attributed by the failing test's module, its property, or the panic's place (an end check). Unique: no other system fails. Ten plants per subsystem is a sample that finds systems catching nothing; it cannot prove a rare unique catch absent, so a cut on it is of a system shown redundant on every plant it caught, its reason argued below.

### held-model (retired)
Planted faults in every engine path it judged (apply, pend, validity, retention, purge, history, evidence, kept-unit scopes; 123 sites) found no catch by held-model that another test lacked: `held_set_decides_plain` with the model caught 14 of 79, 12 by the harness's own checks, 1 by a coverage floor, 1 by the model alone in the harness but by 15 engine default tests too; the evidence differential 5 of 24, each also by the counts, walk or engine tests; the kept-unit scope property none of 20. Why: it modelled what the engine computes from the same spec sentences the engine's own tests cite, at the level of whole node outputs, so every fault it could see shows first in a hand world or a debug check. Its 15,000 lines and about 630 CPU-s per selecting gate went; its findings stay in the notes citing them (`git show a3678cccca:core/test/held-model/README.md`).

### Node closure (the sync differential's oracle, retired)
12 sites in engine sync/units.rs, set.rs and evidence, against osis-sync, osis-engine and the sim: 7 caught (by sync `it` modules, engine `closure::` hand worlds, the end checks, the closure property), 2 by one sync `it` module alone; no clause of the node closure model or of the reference fired on any plant. The 5 nothing catches were then run under the disabled random differential with its model (40 seeds from 0, which pass on main): none caught. Why: the engine's closure is checked against its own walk afresh (`closure_kept_as_edits_land_is_its_walk_afresh_plain`) and in hand worlds; what that misses (issues/untested-rules.md, osis-engine) looks, by reading, like cost or fetching (not yet shown), never which things a node holds at quiet, which is all the model judges. Re-measured with the differential running (seeds 0-39 at small size, which pass on main) under 30 plants (the closure sites and 18 osis-sync sites): it failed under 3, 2 of them by breaking the world's setup (no account found, a contact link not redeemed: every sync test's setup), 1 by the entitlement clause (units.rs `written_ref_to(..) == Some(true)` as `false`, which about 10 engine and sync tests catch too); the agreement and no-leak clauses fired on none. The model caught nothing alone here either. Two plants the differential never reached: units.rs `readable`'s `keys_open(t, &y)` is caught by `public::removing_the_public_ends_what_a_reader_of_the_referrer_reads`; the store's in-memory tombstone on a repeated Delete (`mem_tomb`) caught nothing until `store::delete_of_an_entry_not_held_changes_nothing` took an ephemeral entry.

Both went (the random differential, its node closure model and its random history generator): each failing class of the differential is a hand world in `reference.rs` (issues/differential-classes.md), the model's findability and stub classes shown spec-correct by hand worlds there.

### perm (roles-model)
11 sites in perm paths and graph. Every catch by a perm test was by one judging through roles-model (hand worlds `paths::hand*`, `paths::single`, `paths::close`, the `paths_*_agree` properties); 2 also by perm's model-free tests (counts, timeline, shapes: path.rs member check) or by the incremental-equals-afresh tests, whose generator is roles-model but whose oracle is the walk afresh (content.rs `sd.on`, the addendum flip); 5 of the 7 others were caught by engine and osis tests too. Unique: walk.rs `sh.well` as `true` (a stated path's soundness flag) fails only `paths::hand` and `paths_close_agree`: by reading, no engine test states a path whose soundness the flag alone decides (not yet shown). 2 nothing catches (`it.live`, graph.rs's sorted-override search). roles-model stays as perm's oracle; its story search also found a walk rule fault model and walk shared (a void trusted write taking another down: spec/validity.md §5.1 Seeds, roles-model `a_void_trusted_write_takes_no_other_trusted_write_with_it`).

### crdt (crdt-model)
50 sites (10, then 40 more over osis-crdt's non-test files): 36 caught, every one by osis-crdt's default tests (many compare with crdt-model); 20 of those also by the random properties (the model, decoder, stream, paged, placement and forged-copy properties), none by a property alone; 17 nothing catches (issues/untested-rules.md, osis-crdt). Why: the default tests state each rule on a constructed case, and the properties' random histories reach the same rules again with no case of their own. The 14 properties went (about 1,200 lines, about 170 CPU-s per selecting gate); crdt-model stays as the default tests' oracle.

### osis API
8 sites against osis, chat, account and cli: 5 caught, by osis `it` (4) and cli (3), overlapping on 2; cli alone caught `commits.rs`'s in-effect filter, osis `it` alone the retention setting's `after`. 3 nothing catches (issues/untested-rules.md, osis).

### keys and rotation
10 sites: 8 caught, 1 nothing catches (rotation `members.rs`'s fork-or-public clause), 1 reached by no test (`lost.rs` `copy_readable_by`'s loop over kept holders). `departures.rs` `core.is_own(h)` as `false`: only osis `it`, by hanging. `rotation/mod.rs` `!rotator && walk == Walk::Log` as `false`: sync `it` alone (grants, reach). `members.rs` `*role >= r` as `>`: engine rotation lib tests and `left_out_holds_plain`. keys `epoch.rs` `i.rotated()` as `true`: keys and engine rotation lib tests. `lost.rs` `!via.is_empty()`, `!holds_at(..)` and the keyed-timeline clause, and `is_copy`: engine rotation and sync `holding` tests, `claimed_boxes_never_applied_keep_nothing_plain` beside them. No property caught a plant alone. Cost: 1,000-1,700 reaching tests a plant, 500-3,900 CPU-s.

### engine apply and retention
12 sites (and 2 in engine sync): 6 caught, each by default tests (engine `apply::tests_addenda`, `validity`, `scale`, `tests_paged`, osis `sharing`), properties beside them on 4 (`a_removed_writers_writes_read_alike_*`, `paged_apply_matches_whole_plain`, the rotation properties), none alone; 8 nothing catches (issues/untested-rules.md, osis-engine). The order harness (`held_set_decides`, `rotations_first_or_last_read_alike`) caught none of the 18 engine plants.

### osis-sync's own modules
18 sites (streams, opens, read and judgement, store, deposits, status, driver, session): 4 caught (opens' filter width by sync `it` and the disputes property; judge.rs `holds_body` by `deletes::`; opens' named-things check by `grants::`; session's request check by hanging osis and sync binaries); 14 nothing catches (issues/untested-rules.md, osis-sync). Most of osis-sync's own decisions are checked by no test that fails without them: the largest gap measured. Cost: 100-900 CPU-s a plant scoped (osis-sync's and osis's tests).

### osis-sync's module layers
Each module already has a cheap layer: tests over its trait boundary with fake neighbours (`read::`, `status::`, `streams::`, `opens::` scripted, `deposits::`, `driver::` dials, `leave::`; `store::` and `session::` on the real type), together about 1,000 of osis-sync `it`'s 1,662 G less than the world tests in the same files. 72 fresh sites (8 per module, seed 20261211; 2 do not build) run against those layers alone (the module filters, world tests over 3 G skipped; seconds a plant): 36 caught, 31 not, 3 reached by no layer test. By module, caught of built: status 6/8, judge 5/8, leave 5/8, streams 4/8, store 4/7, driver 4/7, session 4/8, opens 2/8, deposits 2/8. The 14 earlier misses: the store layer catches `mem_tomb`; `stamp_under` and status's `h.noted` are reached by no layer test; the rest are missed. Missed (by the layers; the full suite not run on these):
- streams: serve.rs `mem_mark != mark` as `true`, `joins_left.iter().any(shared)` as `false`; pull.rs `p.out..is_none_or(..)` as `false`, `p.listing.is_none()` as `true`.
- opens/mod.rs: `acked_reach.min(tested)` as `max`, `claims(k) != claims(c)` as `false`, `r.kept` as `true`, `!s.is_kept()` as `false`, `*x != pos` as `==`, `to.max(Some(reached))` as `min`.
- judge.rs: `!e.deposited` as `false`, `deleted.is_empty()` as `false`, `(writer && !role)` as `false`.
- status/mod.rs: `!own.remove(&c)` as `false`, `self.passes.is_empty()` as `false`.
- store: mod.rs `moved` as `false`, follow.rs `!woken.is_empty()` as `false` (entries.rs `!names.is_empty()` reached by none).
- deposits: offers.rs `on.is_empty()`, `!self.conns.contains_key(&conn)`, `!matches!(target, Target::On(_))` as `false`, `c.src == src` as `false`; held.rs `promotion(..) == Promotion::Yes` as `!=`, `matches!(act, Some(Act::Promote))` as `false`.
- driver/dials.rs: `c.wait == Some(wait)` as `false`, `at <= now` as `<`, `c.state == State::Idle` as `!=`.
- session.rs: `next_low >= TOP_BIT - 1` as `>`, `id == oldest` as `!=`, `taken >= written` as `>` (`TOP_BIT + 1` reached by none).
- leave.rs: `!left.contains_key(&t)` as `false`, `!g.removal_waits(s)?` as `true` (`entries > 0` reached by none).

Rows and logs: `<scratchpad>/davit-test-arch-3-ee037a/` (table-all.md, out-all/), while it lasts.

### Not yet measured
The sim (osis-sim sweep).

## Target
- **One oracle per property, at its layer.** The node closure is the engine's (spec/sync-set.md §2): hand worlds plus the walk-afresh property. Sync's reference check is one-sided (a node reads only as its account's twin reads); what a node must hold is asserted by hand worlds, each sync rule's own test.
- **Models stay where they catch alone:** roles-model (perm), crdt-model (inside osis-crdt's default tests). A model's own searches run only when it changes and settle its design questions.
- **No duplicate properties:** a property that catches nothing its crate's default tests miss over its subsystem's plants is cut (the crdt properties went so); slow properties are measured first (rotation, order).
- **A rule nothing catches** gets a focused test or is shown cost-only and listed (issues/untested-rules.md).
- **osis-sync: one layer per module, at its boundary.** Each module is a state machine over a trait of the neighbours it reads and acts through (read `read::Ground`; status `status::Ground`/`Net`; streams `streams::Ground`/`Wire`/`Shared`; opens `opens::Wire`/`Holds`; deposits `Net`/`Judge`; dials `Peers`; leave `leave::Ground`); store and session are tested on the real type over the in-memory store. Each decision its spec section states gets one test there, on a fake neighbour of stamped values (milliseconds), named for the rule and citing its §. A planted fault in a module's decision fails its layer; a fresh-plant sweep of the layer alone (cheap) is how a layer is judged done. The product's implementations of each trait (`read::live`, `status::live`, `EngineGround`, `NodeHolds`, ...) are thin adapters, checked with the cross-module flows by a small set of world tests; a world test whose rule a layer now checks goes. Order of work, weakest layer first: opens, deposits, streams (serve, pull), then session, driver, store, judge, leave, status; per module: list its spec decisions, fill the layer, re-plant (the module's misses above plus fresh sites), delete the world tests the layer makes redundant (each named in the commit with its cover).
- **The order harness** (`held_set_decides_plain`, `rotations_first_or_last_read_alike_plain`, 600-700 CPU-s a selecting gate) caught none of 18 engine plants: cut to what it alone checks, or delete it, with the reasoning here (arrival-order independence is made structural by verdicts; two-order hand tests cover the cases).

## Duplicated test code
Every test under core/ has been read for duplicates and vacuous checks; a merged test takes the deleted one's `§` citations with it (`tools/spec_map.py`). What could still go or merge:
- **One forger** of a commit "as received" along a path whose grants are held, for the engine's and sync's hostile commits along paths nobody granted.
- **osis-sync streams `Pair` helpers** (sync `tests/it/streams.rs`): restart b and rejoin (restart, close, join each), release and retake of a side's record, the count of Pulls joining S from the start; 8, 7 and 14 hand-written sites.
- **roles-model hand worlds as pub builders**: perm's `paths/hand*.rs` rebuild 43 of roles-model's 70 named worlds line for line (about 270 lines) and 27 differently; a builder per world costs about 3 lines, so about 140 lines go.

Kept on purpose: keys `props.rs departures_and_current_holders` (the keys crate's only default random check of rotation, and the only one of `snapshot_keyed` / `unvouched` agreeing on the newest epoch); engine `rotation/tests_departs.rs self_removal_uncovered` (its `Forge::None` baseline is one iteration of the forgery loop). `Engine::hand_secrets` is not for the remaining `osis_commit::Secrets` impls: they sit where no engine exists (commit's unit tests, the vectors' fixed bytes, bench's engine-free byte count).

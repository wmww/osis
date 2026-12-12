# Test and gate time
> Summary: Target: the whole gate within 10 minutes on ostrich (`gate`, notes/time-limits.md), by less CPU, never by smaller sizes. A full gate (`--all`) at ad95b2448a held the lock 295 s for 4,227 CPU-s (default tests 2,509, properties 1,717), the gate 560 s without its build (237 s of lints after a rebase); gates reaching the engine since hold about 250 s for 3,400 CPU-s, the gate 300-530 s, the worst 677 s. The hold is CPU-bound; default tests are about 70% of an engine gate's hold, three binaries 80% of those. Where the cost goes, the levers, the method.
> Priority: normal
> Tags: tests, performance, sync, engine

Each binary's budget is its line in tools/test_cost.txt; each new default test needs a cut beside it. Limits: notes/time-limits.md. Profiles: `/home/ai/osis-profiles/` (newest `pertest-*`).

## Where it goes
**The hold is CPU-bound**: its stages (default tests, properties) share one slot pool, the box near 16 busy threads throughout, so its wall is its CPU over the share other agents' work leaves. Only less CPU cuts it; starting a long property sooner only moves the wait.

**A full gate** (`--all`, every crate, roles-model with it) at ad95b2448a, ostrich at load 11-75: before the hold, policy and the instant checks 19 s, then side by side 237 s (clippy 196 s and the Android check 192 s, both cold after a rebase; GUI tests 70 s); hold 295 s, 4,227 CPU-s: default tests 295 s, 2,509 CPU-s (4,505 G); properties 287 s, 1,717 CPU-s. The gate 560 s, 4,873 CPU-s; its build not counted. The cold lints are what a rebase onto a moved main costs (Builds).

**Gates reaching the engine** (21 gates from the afternoon of the same day, limits.log): hold median 248 s, 3,408 CPU-s (default tests about 2,400 CPU-s, properties about 900-1,000); the gate median 349 s, the slowest 677 s (a gate with roles-model selected at load 63, or a cold clippy after main moved).

**Default tests by binary** (G, that gate's counts): osis-sync `it` 1,326, engine `it` 1,157, engine lib 966, osis `it` 329, osis-app 245, osis-kit 145, osis-cli 86, osis-crdt 61; the rest under 40 each; 4,505 in all. Each of the three largest runs about 300 s of the hold's wall, so they end it.

**By module** (`pertest-042aee397-modules`, what a gate pays: a cached fixture once per process): engine lib `rotation` 509 G, engine `it` `scale` 252 G, engine lib `apply` 230 G, osis-sync `growth` 196 G, `holding` 156 G, `reference` 149 G, `deletes` 123 G; engine lib `engine` 120 G, engine `it` `validity` 119 G. Against 9 December (`pertest-aaa135323-modules`, same modules): +7.5%, most of it engine lib `rotation` (+85 G, the forks tests) and osis-sync `flows` (+50 G: `a_reader_joining_after_role_compaction_judges_alike`, under the verdicts review).

**Over the `test` limit alone** (about 27 G): `apply_order::validity_alike_in_every_arrival_order` 32 G (ingest of about 900 arrivals across its order trees, each a copy's).

**Properties** (CPU-s, one gate, costliest first): roles-model `small_family_holds_large` 368 and `random_worlds_hold_large` 286 (only when roles-model is selected); the world driver `promises_hold_of_any_history_plain` 220-284; osis-sync `forks::a_store_serves_every_side_of_a_fork_plain` 134-139 (4 seeds on 4 threads, so the properties' wall tail at 250-300 s under load); engine `forks::orders_read_alike_large` 62-79 and `_plain` 26; perm `paths_purge_agree_large` 49. The fix differentials whose controls default tests catch went (about 140 CPU-s, the incremental-against-afresh checks with them); the three left and why: notes/test-design.md, Target.

## Levers, by evidence
1. **osis-sync per-delivery work** (issues/derived-state-recomputed.md): every step settles the node (`driver::Node::settle`, about two thirds of a delivery; `Read::settle` 28%, `Follow::settle` 9%, `Status::settle` 11%), about 10 M instructions a message in debug. osis-chat's relay test, 867 messages among four nodes, is 10 G of it. `may_log` reads roles through `held::Timelines::role_now`, which stamps every holder's read, so any holder's role change moves every `may_log` under the unit.
2. **Cheaper fixtures**: osis-sync's `world_of` (mostly `introduce`'s redeems over real sync, so lever 1) and the engine lib rotation setups; fewer distinct fixtures. A builder several tests call without `LocalPeer::cached` pays per test: find them where a module's per-test sum is close to its module count (`tools/pertest.py`, both modes).
3. **Work that grows past the change** (issues/derived-state-recomputed.md): read re-judges every role body as secrets and keysets move per rotation (`growth::rotations_keep_keysets_flat`), `Core::unread_derived`, `head_keys_derived`; a part's date and own covers O(n) per write; `Core::bound_to_horizon`, `may_rotate` read a component's whole timeline.
4. **Debug end checks with super-linear cost**: `check_walks(false)` rebuilds the whole blob-wait index per transaction; `checked_verdicts`, `check_seals` and `check_walks(true)` at every drop with changes are O(held). Check what a transaction touched, the whole where the engine's work covers it (`whole_check_due`, which copies now follow too: a copy shares its original's whole check only where the original's own work owes it).
5. **Held-writes dating** (`leaving::date_due`, about 18% of a random rotation history's instructions; `bounds::settle_index` most of it). A page is written once per transaction in 98% of writes, so keeping changes across a transaction's flushes saves nothing. Of `date_due`: the debug `check_rows` (joining each row's part into the state again, O(part) each) about a quarter, page navigation (`page_of`) about a sixth, encode and decode about a sixth, `built_fresh` 8%. Measured not to help: pages of 256 B, bodies' own-writes rows in pages of their own, no `pack` at all. What would cut it: pages kept decoded across transactions, a decoded page as one buffer, or `check_rows` comparing instead of joining again (a check weakened: Tess).
6. **`LocalPeer::packages_hashed`** (3.5-12% of rotation runs): a sender's package list rebuilt at every engine move; an `Effects` per commit, sound only once every read there is stamped (check under `memo::check_effects(true)`).
7. **Allocation**: glibc's malloc family is 10-21% of self samples; ours to cut: `Value` trees for epochs and schema reads, fragment clones, `kdf_key` formatting per call.
8. **Each CLI call opens the store** and judges every held body (issues/start-cost-grows-with-held.md), so a CLI test of k calls is O(k²).
9. **Fixed-seed loops in default tests** (engine lib `engine::pages` `seq_placement_differential_*`, 10-20 G each): a pinned sample of a property; plant its rule's code with `tools/mutate.py`, keep a hand test for what it alone catches, delete it.
10. **Properties whose controls default tests catch** go (notes/test-design.md, Target, step 1): plant each named control with `tools/mutate.py` against the crate's default tests, narrowest module first. Left: the three that alone catch a control, each waiting on a hand test or the world driver's forks.

11. **osis's named world tests** (`promises`, built on tests/it/world): 64 tests, 305 G of osis/it's 610 G, each starting from a copied world (`World::new`, `World::sharing`), so what is left is their own steps. Of the module: deliveries 69% (lever 1), redeems (`World::hand`, every `share`) 33%, the copies' debug end checks at drop 6% (lever 4), `Engine::refresh_dial` at every pass end 4% (it reads and decodes the node's `DIAL_ON` and each named thing's `DIAL` whatever the pass brought).

12. **A C allocator** (mimalloc or jemalloc; no maintained pure-Rust one): perhaps 5-10% of the heaviest binaries, unmeasured.

Rejected: workspace `opt-level` 2 or 3 for dependencies (a few percent); fake or memoized crypto in tests (debug and release differ; every forgery test must opt out).

## Builds
- **The engine compiles twice** (library, then with its 700-odd lib tests): the build's critical path on every engine edit. Moving the lib tests into `it` saves at most about 15 s of wall per edit and is not mechanical (about 1,500 `pub(crate)` items reached, `cfg(test)` code in the library); count what they reach before deciding.
- Main moving under a low crate rebuilds every dependent's test binaries after a rebase (up to `build`'s limit).

## Method
Per test or module: `tools/pertest.py` (`top`, `compare`, `run --modules`). Whole binaries: `tools/icount <bin> -q` under `tools/heavy`. Profile: `tools/cpuprof OUT <bin> -q`. Why a judgement re-ran: `osis_base::costs::take()` (notes/engine.md, Why a key went due). Compare instructions, not CPU seconds (they move 20-40% with load). A slow test is fixed, never turned down (notes/principles.md, Slow tests are fixed, never turned down). Test-writing patterns that keep cost down: notes/testing.md, notes/test-harnesses.md.

## Recommended decision (coordinator to confirm)
Lever 11 is not Tess's (a build dependency, not the model): measure first (`tools/icount` on the three largest binaries); if it saves 5% or more, use it for test binaries only, product builds keeping the system allocator. Remove `tess-call`.

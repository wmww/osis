# Test and gate time
> Summary: Targets: the whole gate within 10 minutes on ostrich, and default tests 4x cheaper than the 8,553 G per-test reference profile (about 2,140 G), by fixing perf, not shrinking sizes. With the gate's crate selection a sync change gates in 120-260 s (its hold about 70 s, the rest lints) and an engine or perm change in 360-470 s at load 40-70; default tests are about 0.9x the reference. Where the cost goes, the ranked levers, the levers that need Tess, and the method.
> Priority: normal
> Tags: tests, performance, sync, engine, tess-call

Each binary's budget is its line in tools/test_cost.txt; each new default test needs a cut beside it. Limits: notes/time-limits.md. Profiles: `/home/ai/osis-profiles/` (newest `pertest-*`).

## Where it goes
Gates by what a change reaches (default tests and properties of the crates the change touches and their dependents, notes/gate.md, The selection), a one-line probe edit each, ostrich, wall and CPU without the build and lock wait (limit 598 s):
- osis-sync (11 binaries; at 93017c2540, load 20-50): 259 s, 1,364 CPU-s, of which lints 131 s (clippy 66 s and the Android check 53 s, both cold after main moved); hold 66 s, 902 CPU-s: default tests 53 s, 736 CPU-s (2,033 G); 7 properties 13 s, 165 CPU-s; GUI tests 45 s, 211 CPU-s.
- osis-engine (15 binaries, the sim with them; at 93017c2540, load 50): 430 s, 5,149 CPU-s; hold 319 s, 4,852; default tests 141 s, 2,153 (4,215 G); 48 properties 163 s, 2,535; sim 14 s, 163; GUI tests 46 s, 212.
- osis-perm (18 binaries; at 8999834442): 472 s, 5,412 CPU-s; hold 385 s, 5,117; default tests 139 s, 2,056; 62 properties 212 s, 2,876 (at load 69); sim 33 s, 183. GUI tests 42 s, 215 CPU-s, over their share at load 24 with the package-cache lock contended.
In the engine and perm gates the four costliest properties (order `held_set_decides_plain` and `_exhaustive`, `rotation_holds_large`, `deep_departure_holds_large`) are 1,720-1,910 CPU-s, two thirds of the properties stage; the stage's wall is theirs (each 125-210 s in the gate).

The full gate before the selection:
Measured on ostrich at 938d0584b2, gating an engine and osis-sync change (`--base 8e1c6327ef^`; the box at load 80 from other agents): the gate 683 s wall, 5,385 CPU-s, plus its build, 104 s, 688 CPU-s. The hold took 578 s, 5,123 CPU-s: default tests 245 s, 2,151 CPU-s; properties 242 s, 2,586 CPU-s; sim 41 s, 188 CPU-s; rate replays up to 49 s after the rest. Before it: GUI tests 84 s, 238 CPU-s. With the replays beside the stages (f8533ab247), the same gate at load 3-100: 478 s wall, 5,335 CPU-s, build 252 s; hold 373 s, its stages' sum (default tests 163 s, properties 196 s, sim 14 s).
- **The hold is CPU-bound**: on a quiet box its stages keep about 15.5 of 16 threads busy (hold about 310 s), so its wall is its CPU over the threads other work leaves. Walls of twice that are other agents' unlocked runs (single-crate `cargo test -p`, `tools/mutate.py` without `MUTATE_HEAVY`: each a whole test binary on every core). Only less CPU, or less of the gate run, cuts its wall.
- **Default tests**: engine lib 1,013 G, engine `it` 1,194 G, osis-sync `it` 1,087 G of 4,586 G. Heaviest modules (`tools/pertest.py --modules`, `/home/ai/osis-profiles/pertest-938d0584b-modules`): engine lib `rotation` 509 G, `apply` 307 G; engine `it` `scale` 194 G, `order` 142 G, `validity` 132 G; osis-sync `growth` 164 G, `holding` 156 G, `deletes` 143 G.
- **Properties**: four take 1,789 of the 2,586 CPU-s: `order::held_set_decides_plain` 548, `rotation_holds_large` 465, `held_set_decides_exhaustive` 448, `deep_departure_holds_large` 328. A property's wall is set by its CPU over the threads it uses: one on a single thread is the stage's tail (held-model's `addresses_histories_large`, 495 s of a 519 s stage in a gate selecting osis-base, until it ran on every core).
- **The end checks** (`OSIS_NO_END_CHECKS=1`, whole binaries): engine lib 19%, engine `it` 27%, osis-sync `it` 14% of instructions (675 of 3,294 G); rotation and order properties 14-15% (`checked_index` alone). In engine `it`, `checked_index` is 29%: its two loads 46% of it, `rows_exact` 23%, `check_states` 12%, the open's sweep `reopen_all` 11%; each part checks what the others do not (issues/index-check-rebuild-cost.md).
- Per-process fixtures (`history::world_of`, `LocalPeer::cached`) are about a third of the per-test figure; a gate pays them once per binary, so only a cheaper fixture cuts gate time.

## Levers, by evidence
1. **Cheaper fixtures**: osis-sync's `world_of` (mostly `introduce`'s redeems over real sync, so lever 2) and the engine lib rotation setups; fewer distinct fixtures.
2. **osis-sync per-delivery work** (issues/read-rejudges-per-delivery.md): `Read::settle` about 27-40% of a world test; `may_log` reads roles through `held::Timelines::role_now`, which stamps every holder's read, so any holder's role change moves every `may_log` under the unit.
3. **Debug end checks with super-linear cost**: `checked_index`'s rebuild and sweep; `flows::addenda::missed` scans every held commit after each durable transaction; `check_walks(false)` rebuilds the whole blob-wait index per transaction. Check what a transaction touched, the whole at drop.
4. **O(n) per rotation** (osis-sync `growth::rotations_keep_keysets_flat_spec_commits_5`, the longest default test): read's re-judgement of every role body as secrets and keysets move, `Core::unread_derived`, `head_keys_derived`. Each derivation rebuilt whole per rotation.
5. **Held-writes dating** (`leaving::date_due`, 11-21% of rotation runs): per body joined; what is left is `PagedRows`' per-row cost (page `decode` per transaction, `encode` per page written).
6. **`LocalPeer::packages_hashed`** (3.5-12% of rotation runs): a sender's package list rebuilt at every engine move; an `Effects` per commit, sound only once every read there is stamped (check under `memo::check_effects(true)`).
7. **Facts derived again per write** (issues/derived-state-recomputed.md): a part's date and own covers O(n) per write; `Core::bound_to_horizon`, `may_rotate` read a component's whole timeline.
8. **Allocation**: glibc's malloc family is 10-21% of self samples; ours to cut: `Value` trees for epochs and schema reads, fragment clones, `kdf_key` formatting per call.
9. **Each CLI call opens the store** and judges every held body (issues/start-cost-grows-with-held.md), so a CLI test of k calls is O(k²).

Rejected: workspace `opt-level` 2 or 3 for dependencies (a few percent); fake or memoized crypto in tests (debug and release differ; every forgery test must opt out).

## Levers that need Tess
- **A C allocator** (mimalloc or jemalloc; no maintained pure-Rust one): perhaps 5-10% of the heaviest binaries, unmeasured. For test binaries only, every build, or not at all?
- **The drop's index check** sampled, or whole at a cadence and incremental between: up to the end checks' 14-27% of the three big binaries and 14-15% of the engine properties, about 900 of a gate hold's 5,100 CPU-s; keeps some bug classes only at the cadence. Allowed?
- held-model judged after a sample of a clocked order's ingests, not every one (a quarter to a third of the two order properties, which are a fifth of a hold).

## Properties and builds
- **If the gate drifts over its cap**, the first to judge for a cut (by mutation checks: `tools/mutate.py` faults in rotation and order code, each property alone): `held_set_decides_exhaustive` (300-480 CPU-s; its one recorded find, an addenda trigger missed (bb6090a00e), `_plain` found too) and `deep_departure_holds_large` (about 330 CPU-s; no recorded find, only perf commits). Sampling (fewer seeds at the gate) only after that, and only of a property whose finds cluster at seeds a smaller sample still reaches.
- **The engine compiles twice** (library, then with its 600-odd lib tests): the build's critical path on every engine edit. Moving the lib tests into `it` saves at most about 15 s of wall per edit and is not mechanical (about 1,500 `pub(crate)` items reached, `cfg(test)` code in the library); count what they reach before deciding.
- Main moving under a low crate rebuilds every dependent's test binaries after a rebase (up to `build`'s limit).

## Method
Per test or module: `tools/pertest.py` (`top`, `compare`, `run --modules`). Whole binaries: `tools/icount <bin> -q` under `tools/heavy`. Profile: `tools/cpuprof OUT <bin> -q`, or callgrind. Why a judgement re-ran: `osis_base::costs::take()` (notes/engine.md, Why a key went due). Compare instructions, not CPU seconds (they move 20-40% between identical runs). Test-writing patterns that keep cost down: notes/test-design.md, notes/test-harnesses.md.

# Test and gate time
> Summary: Targets: the whole gate within 10 minutes on ostrich, and default tests 4x cheaper than the 8,553 G per-test reference profile (about 2,140 G), by fixing perf, not shrinking sizes. Both are missed (gates over the 598 s cap at the median; default tests about 0.9x the reference). Where the cost goes, the ranked levers, the levers that need Tess, and the method.
> Priority: normal
> Tags: tests, performance, sync, engine, tess-call

Each binary's budget is its line in tools/test_cost.txt; each new default test needs a cut beside it. Limits: notes/time-limits.md. Profiles: `/home/ai/osis-profiles/` (newest `pertest-*`).

## Where it goes
- Default tests: nearly all in osis-sync `it`, the engine's `it` and the engine lib; most in tests of 5-20 G (about 300). Heaviest modules: engine lib `rotation`, `apply`; osis-sync `differential`, `holding`, `growth`, `deletes`; engine `it` `validity`, `order`, `scale`.
- Per-process fixtures (`history::world_of`, `LocalPeer::cached`) are about a third of the per-test figure; a gate pays them once per binary, so only a cheaper fixture cuts gate time.
- The properties are the gate's largest stage: `order::held_set_decides_plain`, `rotation_holds_large`, `held_set_decides_exhaustive`, `deep_departure_holds_large`, roles-model `small_family_holds_large`.
- The drop's debug `checked_index` is the largest single cost: 15-28% of the engine binaries and properties, 11% of osis-sync `it` (issues/index-check-rebuild-cost.md).

## Levers, by evidence
1. **Cheaper fixtures**: osis-sync's `world_of` (mostly `introduce`'s redeems over real sync, so lever 2) and the engine lib rotation setups; fewer distinct fixtures.
2. **osis-sync per-delivery work** (issues/read-rejudges-per-delivery.md): `Read::settle` about 27-40% of a world test; `may_log` reads roles through `held::Timelines::role_now`, which stamps every holder's read, so any holder's role change moves every `may_log` under the sync ID.
3. **Debug end checks with super-linear cost**: `checked_index`'s rebuild and sweep; `flows::addenda::missed` scans every held commit after each durable transaction; `check_walks(false)` rebuilds the whole blob-wait index per transaction. Check what a transaction touched, the whole at drop.
4. **O(n) per rotation** (osis-sync `growth::rotations_keep_keysets_flat_spec_commits_5`, the longest default test): read's re-judgement of every role body as secrets and steps move, `Core::unread_derived`, `path::earlier` (O(n) verifies per refused stamp), `head_keys_derived`, `steps::placed_depths`. Each derivation rebuilt whole per rotation.
5. **Held-writes dating** (`leaving::date_due`, 11-21% of rotation runs): per body joined; what is left is `PagedRows`' per-row cost (page `decode` per transaction, `encode` per page written).
6. **`LocalPeer::packages_hashed`** (3.5-12% of rotation runs): a sender's package list rebuilt at every engine move; an `Effects` per commit, sound only once every read there is stamped (check under `memo::check_effects(true)`).
7. **Facts derived again per write** (issues/derived-state-recomputed.md): a part's date and own covers O(n) per write; `Core::bound_to_horizon`, `may_rotate` read a component's whole timeline.
8. **Allocation**: glibc's malloc family is 10-21% of self samples; ours to cut: `Value` trees for epochs and schema reads, fragment clones, `kdf_key` formatting per call.
9. **Each CLI call opens the store** and judges every held body (issues/start-cost-grows-with-held.md), so a CLI test of k calls is O(k²).

Rejected: workspace `opt-level` 2 or 3 for dependencies (a few percent); fake or memoized crypto in tests (debug and release differ; every forgery test must opt out).

## Levers that need Tess
- **A C allocator** (mimalloc or jemalloc; no maintained pure-Rust one): perhaps 5-10% of the heaviest binaries, unmeasured. For test binaries only, every build, or not at all?
- **The drop's index check** sampled, or whole at a cadence and incremental between (10-20% of every engine property; keeps some bug classes only at the cadence). Allowed?
- held-model judged after a sample of a clocked order's ingests, not every one (a quarter to a third of the two order properties).
- Default tests of only the crates a branch's paths select, as properties are (changes the gate in notes/agents/common.md).

## Properties and builds
- **The engine compiles twice** (library, then with its 600-odd lib tests): the build's critical path on every engine edit. Moving the lib tests into `it` saves at most about 15 s of wall per edit and is not mechanical (about 1,500 `pub(crate)` items reached, `cfg(test)` code in the library); count what they reach before deciding.
- Main moving under a low crate rebuilds every dependent's test binaries after a rebase (up to `build`'s limit).

## Method
Per test or module: `tools/pertest.py` (`top`, `compare`, `run --modules`). Whole binaries: `tools/icount <bin> -q` under `tools/heavy`. Profile: `tools/cpuprof OUT <bin> -q`, or callgrind. Why a judgement re-ran: `osis_base::costs::take()` (notes/engine.md, Why a key went due). Compare instructions, not CPU seconds (they move 20-40% between identical runs). Test-writing patterns that keep cost down: notes/test-design.md, notes/test-harnesses.md.

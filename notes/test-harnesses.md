# Test harnesses
> Summary: Running and replaying seeded tests, seed runners and coverage floors, copied worlds, hand worlds, skips that miss, debug checks, why-kept dumps, `LocalPeer` delivery, measuring (icount, cpuprof, memprof), default-test cost, forged writes, mutation probes, harness footguns.

## Env vars and seeds
- Harness env vars (`OSIS_*_START`/`_SEEDS`, ...) are read through `osis_base::testenv`, which panics on an unparsable value, zero seeds, or any set `OSIS_*` variable not in core/base/testenv-known.txt (add new ones at its end). A set variable is echoed past capture: check that line on a passing run, not only `1 passed`. Sizes: notes/testing.md, Sizes.
- **Every property and its variable**: `python3 tools/test_select.py --all`. Each harness prints its own replay line for a failing seed: use it as printed.
- **Per-iteration seeds**: `testenv::seed_at(&[seed, round, i])`, a hash of coordinates; never `seed * k + i` (collides once `i` reaches `k`).
- **`_plain` and `_large`**: a seed runner's `_plain` runs the gate-sized sample (a fixed covering set chosen by planted faults, or an offset range); its `_large` the full range.
- Engine lib harnesses: `cargo test -p osis-engine --lib <path> -- --ignored --exact`.
- Crate-wide seeds: osis-crdt `OSIS_CRDT_SEED`; osis-perm `OSIS_PERM_SEED` (16 shards, the panic names the shard's seed); the order harness `OSIS_ORDER_DUMP=1`; a shrink's `OSIS_SHRINK_MATCH`/`_ANY` (`testenv::shrink`) choose what counts as the same failure; seq cold edits `OSIS_SEQ_COLD_SHRINK=1`; osis-sync `OSIS_SYNC_SALT=<n>` (XORs every world's seed); the world driver `OSIS_WORLD_SHRINK=1` (notes/test-design.md, The world), and a failing world's printed script replayed by hand as printed: `OSIS_WORLD_START=<seed> OSIS_WORLD_SCRIPT='<script>' cargo test -p osis --test it -- --ignored --exact promises::replay_a_world_script_by_hand` (`driver::parse`; `OSIS_WORLD_DUMP=1` prints each node's `World::dump` after each step). Replaying the script and dumping is often quicker than a shrink, which has no time limit sized for it.
- For a node-holds-or-drops difference, a dump of the shrunk history usually names the cause; probe the drop decision rather than shrinking further.

## One test on origin/main
- **Once**: wip-commit, `tools/bin-at origin/main $SCRATCH/<task>-main-it -p <crate>` (`--lib` for lib tests), run it with `<module>::<name> --exact` from the crate's directory. While it builds your tree is main's: edit nothing.
- **Repeatedly**: a second worktree, `M=$(tools/claim <task>-main)`, test there, `wt release`. Never point a build at another checkout's target.

## Seed runners
- `testenv::run_seeds`/`Seeds::run`/`run_jobs` run a seed per thread per core. Multi-seed runs go through them, never hand-rolled workers: a panic ends a worker, so every case after its first failure never runs.
- **Hung seeds**: `OSIS_SEED_TIMEOUT_SECS` (default 600) is CPU time per run; a hung thread prints its backtrace at its next `testenv::checkpoint()` (each world step, `ManualNet` delivery and `LoopGuard` round is one). A `ManualNet` fails as a storm past `MANUAL_STANDING_CAP` deliveries with the clock standing (over every run, so a storm at one instant fails alike under `OSIS_WORLD_SHRINK=1`), past `MANUAL_CAP` in one run, or delivering when its seed is marked hung (`testenv::hung`). A hung seed's trace is captured: rerun it alone with `--nocapture`.
- **Coverage floors** (`testenv::reach_floor`): a property over a range checks what its seeds reached at every size and offset. Rate at most what one seed reaches and about a quarter of the mean where seeds vary, set from runs at offsets. A case drawn on purpose is asserted per seed; a fixed covering set asserts its cases exactly. A case too rare for a rate gets more seeds or a draw on purpose, never a floor of 0.
- **Converting a fixed-seed loop to a range**: the seed may index nothing but an RNG or a modulus (a value sized by the raw seed aborts the binary); a thread-local setting is set inside the per-seed closure. Run it once at an offset before committing.

## Copied worlds
A setup many tests share is built once per process and each test gets an exact in-memory copy that goes on as the original would (same next commit IDs, rng draws, connections, memo hits). Reopening stores is not a copy.
- Adding one: `LocalPeer::cached(key, ..)`, `LocalPeer::cached_world`, or `osis_base::copying::cached` (its module doc). osis's world (`World::copy`) copies each node with `internals::test_copy_node` on a copy of its `ManualNet` (`ManualNet::test_copy`), its store with `internals::test_copy_store`; watchers are not copied, and a copy prints no node trace, so `OSIS_NODE_TRACE` builds each world afresh (checked: `world::a_copied_world_goes_on_as_its_original`).
- Hooks are test-only (`Engine::test_copy`, `Store::test_copy`, `NodeRng::test_copy`, `Peer::copy`, `LocalPeer::copy`); policy.py keeps them out of product code, since two live copies are one node twice. `World::probe(i, input)` steps a node outside the network. Commit listeners are not copied.
- **A test passing fresh and failing on a cached setup** has found a copy that is not its original: rerun it fresh before suspecting the edit. A copy's gap may be a state a product path also reaches (a rollback): check before fixing only the copy.

## Hand worlds
A rule judged on an order of arrival (a verdict, a keep bound, a purge) is tested in the engine's hand world (tests/it `common::hand`): peers write on one thing D, `hand::write` commits and moves the clock on, `hand::pack` takes a commit's package, and `Base::fresh(d, order, at)` makes a node of an account granted read on D, handed what every node held at setup and then the packages in the order given, at the time given; the test reads its verdicts. Built once per process (`world`).

## Skips that miss
A skip on process-wide writes (`memo::Quiet`, a `Cutoff`'s due keys) must save work alone (notes/engine.md, Quiet). Debug builds make skips miss at random: on one thread in `copies::a_copied_world_goes_on_as_the_original` (a copy with skips missing must make the same commits, bytes and counts), process-wide with `OSIS_QUIET_MISS=1` by hand. A count test whose count moves under it counts work other threads decide; reads, store or commits moving is a bug. A debug check's schedule counts only what the node's own history decides, and its answers are not kept.

## Counts beside neighbours
`osis_base::costs::beside(target, neighbours)` (by hand) runs a count test alone, beside each neighbour and after them, and panics at the first difference; `OSIS_NEIGHBOURS=a,b` bisects. A difference during but not after is shared state: rerun under `OSIS_QUIET_MISS=1`, then split counters by caller (`costs::by_caller`). `OSIS_TRACE_CALLERS=<text>` prints who began each transaction or wrote each stamp (about 1 ms a line: filter and run one test).

## Debug checks
Every debug-build test runs these, so every test is also an incremental-equals-from-scratch test. A whole check runs once at the end of history; per transaction only what costs about what the transaction did. All are invisible to scale counts.
- **Rebuild check** (`apply::atomic::check_rebuilt`): a touched aspect's state equals `rebuilt`. A test hook writing a state no body gives sets `Core::unchecked_tx`.
- **Index check** (`Engine::check_index`): an open and a rebuild, each with the open's sweep, equal the running node; panics with the first differing field. O(the history held).
- **Verdict checks**: every held commit's flags are what judging gives now; a re-judge settling within twice the held passes, else it panics naming what is still stale.
- **Row check** (`retention::leaving::rows_exact`): history rows of the aspects changed against held writes built from nothing; each row written is checked against the state where it is dated (`leaving::check_rows`, the state's pages read once per aspect and transaction).
- **The end of history** is the engine's drop: the index and verdict checks where their cost is in proportion to the engine's own work (`Engine::whole_check_due`: its transactions changed as many commits as it holds since they last ran, one rolled back, or a past it shares with a copy is unchecked), else only what changed (states and rows). A copy takes on its original's unchecked work: where that work owes the whole check, as one past its copies share, checked by the first to end (`Pasts`), so a cached fixture is not checked again per test; else as its own, in proportion as for any engine. Caught only where the whole check runs: an index row derived wrongly from records other than those a transaction changed, and memory unlike the store with nothing rolled back; a copy changing little meets them only in an engine that did as much as it holds. Skipped under `OSIS_NO_END_CHECKS=1` (by hand only; also skips `World::run`'s quiet checks, so a failing world returns for inspection; never while shrinking), while a panic unwinds, or on a closed node. `Engine::check_every_tx(true)` runs the index check after every transaction, to find the one that diverged; costly.
- Rejected: sampling by transaction counts (no small test then saw a fault that grows).
- Planted faults no default test catches: a forgotten addendum's thing not judged again; a dropped part missing again not judged again; a rebuilt aspect not dated whole; a replay's raise ignoring the holder's own level.

## Probes of state in the world
`osis::internals::held_entries(db, unit)`: the entries a node's sync store holds under a unit, with their wraps; the world's `read_secrets` and `opened_by` try a node's read secrets on them (notes/test-design.md, The world). `internals::record_history` and `forensic` (the world's `record`, `forensic`): the forensic attack on a node's `MemStore`. `World::dump(i)`: node i's held commits (`Engine::describe_commit`), pending commits with their reasons, and per thing of the log whether it is pending on a fork, each unit's sync status (`internals::unit_status`) and each epoch it knows, established, current and how its secret is held. Trace lines (`osis_base::trace`) name the epoch a wrap opens under where an entry is opened (`Engine::open_entry`) or logged (read's `log_own`), by `Engine::wrap_epoch`.
`Engine::pends_at_quiet(excluded)`: the commits a node pends that the pending rule does not allow at quiet (notes/pending.md); the one quiet check of pending, used by the osis world's `nothing_pends` and the osis-sync harness's `unreached_must_holds`, each saying which epochs its side excludes.
`Engine::own_written_partway()`: own commits a node made partway through an input since its open (spec/validity.md §5.2 Own writes, notes/engine.md); the osis world's `own_writes_at_input_ends` and the osis-sync `World`'s end checks hold it at zero.
`Engine::noted`: the notifications an engine noted and has not closed, each with its count, written or not (engine and sync layer tests, where nothing writes them); an `osis` test reads the node thing's fires instead (tests/it `common::notified`).

## Module layer hooks
`#[doc(hidden)] pub` on osis-sync's module types, for their layer tests (notes/test-design.md, Target): `Session::last_ids` (the last request ids given, so a wrap is reachable), `Leave::judged`, `Read::pieces_followed`, `Dials::why`/`work`.

## Why kept and row dumps
Debug builds, for a count, retention, role or read failure (`engine/explain.rs`); osis-sync's `World` has each per node.
- `Engine::why_kept(t)` (rooted, or the chain of needs), `Engine::rows(prefix, tid)` (decoded rows; `World::rows` adds the sync store's), `Engine::why_role(t)` (roles, paths, secrets, `lost_due`'s clauses, the retain decision), `Engine::describe_commit(c)`, `World::unit_tids_of(t)`, `World::members_of(t)`.
- `World::view(i, t)`: node i's roster, held commits, units and open members of `t` in one dump. Start a sync failure here before adding prints.
- Dump the unshrunk history too: a shrink drops words and grants that matter.

## Loop guards
A fixpoint loop a bug could keep going panics in debug builds past a bound from its size (`osis_base::loop_guard::LoopGuard`, naming its last rounds): `Node::settle`, `LocalPeer::wake`, `Engine::run`'s end loops; the sync `World` caps delivery (`RULE_CAP`, `STORM_CAP`, `ROUND_CAP`) and duty writes (`WRITE_CAP`, counted by `Engine::own_commit_count`). Compute the bound inside its closure. A loop deciding "something entered" from a cloned `Feed` checks the key is still present (a rolled-back key stays in the feed).

## Delivery by unit over `LocalPeer`
- `LocalPeer::sync`/`sync_all` send what a sync sends, nothing more: per held commit the parts its bodies under the receiver's units hold, certificate copies among them (`Engine::sent_parts` over `local_peer::Synced`; under a stub only role entries and the walk's copies), and the record blobs logged there (`Engine::sent_records`, `LocalPeer::send_records`). A wanted thing is found as node-sync's Found does (`local_peer::answer_wants`, run by every `LocalPeer::synced`): within an open covering it in the stub class, else where the public holds a role on it. Opens are judged by roles, a stand-in for credentials (`local_peer::open_between`: no sync epochs or claim keys; the asker acts for its node and held link keys, and a followed link or locator opens its point). So a node holds nothing of a thing it has no role on and was not told of, and a test gives what a user would: `synced` first tells a peer of its grants (`tell_unless_held`); `sealable` shows a new actor to every peer (a thing others grant to); `refer` and `told` tell a holder's reader of a thing granted to the holder (a grant to a thing tells nobody); `show`/`show_thing` show a thing's record and keys; two peers syncing are shown each other's node keys once (`meet_keys`, `show_keys`); an observer of a thing's commits reads it. A node apart is served by `LocalPeer::serve_apart`. Hand deliveries pick the same (`LocalPeer::package_carried`, `packages_to`, `packages_to_peer`, `take_from` for a node apart, `common::packages_for` and kin, `flows::send_carried`, each documented where defined); one handing packages alone to a node lacking records sends them with `send_records`. In debug builds `LocalPeer::deliver` panics unless the package was handed out trimmed by those (`package_carried` for that receiver; `packages_under` and `trimmed` for any; in any order) or another peer holding the commit sends all its parts under the receiver's units now. `LocalPeer::deliver_any` skips the check, with a one-line comment saying why: input that is the point (forged, hand-built, a copy taken before a purge or lowering, content ahead of its record or outside the node closure on purpose), or a package trimmed in another `LocalPeer`.
- **Fetching**: `LocalPeer::fetch(i)` is node-sync's ask by ID: what peer i counts missing (`Engine::parts_counting_missing`), from every other peer sending it under i's units. `deliver` never fetches (the ask is a round of its own, and a test may look at the state between): a test reaching a part counted missing again calls `fetch`, never re-delivers by hand, so it fails where the engine does not count the part missing.
- **A busy box's clock**: `LocalPeer::ticking(ms)` (`ManualClock::ticking`) moves every peer's clock on at each wall reading, as a loaded box's moves between any two readings; forks and copies keep it. For rules that must judge at the step's one time (notes/engine.md, The time inside a judgement).
- An observer is an account granted read and holding the thing (`common::reader`, `LocalPeer::fresh_reader`); a role-less node keeps no content, so comparing its reads compares nothing.
- A test's receive of forged or partial input goes through `common::unless_refused`, never `let _ =`.
- `Package`/`deliver`/`sync` hand over plaintext: "who can read" claims use the sealed mode (`LocalPeer::sealed`, `deliver_sealed`). So a stub's role entries reach the receiver opened even where it holds no sync secret of the thing and node-sync would leave them unopened: a test of such a node leaves that thing unit out of the `Synced` it sends under.

## Store-contents differential
For a refactor that must not change stored bytes or write order: seeded memory stores are byte-deterministic once the index tag is pinned. A throwaway patch hashes each batch in `MemoryBackend::commit` and writes the hash per store to a probe file; run on main and the branch, sort, diff, ruling out tests that differ run to run on one build.

## Measuring
Compare old and new code by instruction counts, never wall time. Usage is in each tool's header.
- `tools/icount CMD...` prints `INSTR <n>` (repeats to under 0.1%; it does not say whether tests passed). Old binary: `tools/bin-at`; after a rebase compare against the rebased main. Multi-threaded properties: `OSIS_SEED_THREADS=1`. An `--exact` run counts its fixture: compare module counts.
- `tools/cpuprof` with `CPUPROF_INSTR=N` (N above instructions / 100,000); `--report` with `--inlines`, `--callers FN`, `--under FN`. Its stacks mislead for spawned threads: confirm with `tools/icount` on a gated variant.
- `tools/memprof OUT CMD...`: allocations live at exit by owner, and the bytes ever allocated (the head line; between n and 10n, the churn per unit, map paths copied under marks included); `--report A B --per N` for bytes per unit between n and 10n.
- `Effects::held_reads` lists a followed key's reads by container; sync `memory::held_reads_by_container_probe` prints them.
- `tools/pertest.py`: every default test or module alone; compare against the last profile (under `/home/ai/osis-profiles/`) to catch a storm that landed passing.
- A test comparing work per round sets `memo::check_effects(false)` and `memo::prune_removals(false)` on its thread: neither a debug comparison nor a removal-stamp prune (amortized over the removals of many rounds) then lands in one round.
- osis-crdt `seq_wire::RUN_RECORDS` (tests only, per thread): the records the run decoder made before coalescing.
- osis-sync `growth::today_table` (what a make costs, notes/thing-cost.md) and `growth::probe_counts` (what grows per round, by arm).

## Default-test cost
Each binary's budget is its line in tools/test_cost.txt (notes/gate.md); where time goes: issues/test-time.md. Only less work shortens the default tests. Measured not to help: oracles from kept copies, harness threads at 1, opt-level 2. Patterns that keep a test cheap: shared setups copied per case; a size bound checked at its real constant with a cheap fixture; a rare case drawn on purpose; debug checks that compare, never recompute; smaller data where the property is relative.

## Planted faults and refusals
`Core::apply_fault` (a received commit faults on apply, set aside) `Core::open_fault` (opening these blobs as entries refuses with no store failure, as a refusal of a peer's bytes) and `Core::trial_fault` (a trial switch to another side faults: `Engine::trial_sides` refuses): `#[doc(hidden)] pub`, for osis-sync's tests that a fault or a refusal leaves the node open (`World::closes`).

## Forged writes
`Engine::commit_hostile(m)` commits past the writer's rules; `Engine::take_forged(id)` gives the bytes as sent; `Engine::commit_forged(m, bad)` also replaces chosen deltas by undecodable bytes; then `Engine::part_valid(id, ai)` per node. `#[doc(hidden)] pub` in engine/testing.rs; osis reaches them through `osis::internals`; no product code calls them (policy `hostile_hooks`). Engine lib tests set hostile writers on `Core` directly: `junk_boxes` (a grant's junk boxes), `lie_facts`, `lie_floor`, `vouch_all` (`secrets.0` snapshots keying every epoch), `snap_swap` (byte strings swapped in its snapshot deltas before hashing: a copy naming another commit).

## Mutation probes
`tools/mutate.py` plants a fault, builds once, runs the given tests that reach the plant (recorded by an unmutated run) and prints which failed; a plant no test fails is a test gap (add a focused test, or an issue). A hung test is killed past a cap and read as a catch ("timed out"). To sweep a file or crate, `tools/plant_sites.py FILE... > SITES.json` lists the mechanical plants (boundaries, flips, dead `if`s, dropped clauses, `± 1`, `min`/`max`), then `tools/mutate.py --sites SITES.json -- <cargo test args>`; both headers have the details. Reference-graph rules are caught by focused tests, never a differential alone. Open gaps: issues/untested-rules.md.

## Harness footguns
**Engine and `LocalPeer`**
- `Engine::local_census` keys keep the family's trailing `/` (`"pc/"`): a bare prefix reads no rows and a zero assert passes vacuously. Probe every row-count assert with its mechanism off.
- `Hlc::peek` jumps to every received `ts`: a wait "until R's `ts`" ends when R arrives. A rule judging by the time reads `Core::now`, the step's time (notes/engine.md, The time inside a judgement).
- `local_peer::Peer::receive` wakes and re-examines after every ingest, hiding a skipped wake: probe through `Engine::ingest`. The order harness's `fetch_missing` never delivers what a node pulls anew.
- A `local_peer::Peer` alone fetches nothing the engine counts missing but at a restart (`fetch_discarded`); within a `LocalPeer` `fetch` does. Units pulled anew are read from `Engine::take_pulled_anew` (`Peer::pulled_anew`).
- `LocalPeer::sync` carries no ephemeral commit (`memory_blob`, `ingest_memory`). A mutation changing nothing makes no commit.
- A role commit past `grant`'s refusal needs `m.unchecked` plus `skip_writer_rules`.
- A rolled-back `Engine::run` keeps what a trial cached in some `Core` maps: derive secrets from the store, never a trial-filled cache.
- `Meta::missing_parts` counts absent bodies, not unopenable parts: test readability by value.
- A test on what a store holds keeps history on the aspects it probes (else the store compacts).
- A re-entry test passes with `refetch` broken unless the thing re-enters through a kept unit that never left.
- Hand a grant's packages to a node only after it holds the thing; a kept copy syncs nothing.
- A hand-again-until-quiet loop stops once a round applies nothing (a pending commit returns `Pending` every round).
- `PageParams::set_test` shrinks wire and commit pages only (stored states page past 3 KiB whatever is set); a world built under it must not be cached. `Engine::set_claim_page(n)` is memory only: set it after the node's last `power_off`.

**The world (osis `it`, `world/`)**
- **Honest runs notify nothing**: every `ManualNet::run` and `advance` reads each open node's new notification fires and panics at one its test does not expect. A test provoking one says so with `ManualNet::expect(|node, kind| ..)` before the run that fires it (the world's `World::expect`; its steps expect what they provoke: a removal's `lost_access`, a fork, a power loss's `store`, a clock skewed past `OFFSET_REPORT_MS`). An allowance for a bug is an Interim naming its issue, with a focused test ignored on it. osis-sync's `World` checks each engine's `noted` at the end of every `run` alike (`World::expect`, `expect_lost`, `expect_stranded`, `expect_fallen`; its history's lowerings and removals expect theirs).
- **How long a flow waits**: `ManualNet::drive(f)` delivers one input or wake at a time until `f` resolves and returns the simulated time it took; deliveries take none, so that time is all waits on timers. The world times each join (`World::redeem`, `JOIN_MS`) and, at `quiet`, each node back online or started again catching up on what it reads (`BACK_MS`, one redial pause). A `run` to quiet measures nothing: periodic wakes fill its hour.
- **Process lifecycle**: osis-cli `lifecycle::` runs the `osis` binary as separate processes (`serve` and streaming commands stopped by a signal, the store reopened, `notifications` reading the next open's `store` notice).
- **Holding messages back**: `ManualNet::hold(f)` holds each connection's traffic from the first message `f` takes (sender, receiver, decoded `Msg`) on, until `release`: a slow link, so a connection still delivers in order and other connections overtake it; a cut drops what it held. `World::hold(i, kind, thing)` holds node i's messages of a kind (naming the thing's units where the kind names units); a world `run`, `quiet` or join releases what is held once nothing else is due at that instant, before the clock moves (a held link would time out). Messages of one commit travel together (its entry and the record blob it needs share a Stream or FetchReply), so a hold reorders across connections and exchanges, never within one message.
- `internals::ManualNet` routes a dial by the key a node listens under; a node opened again on its store takes its key over from its closed self (`ManualNet::listen`). A dial entry lists only global addresses, so world nodes listen at `203.0.113.x`. `ManualNet::step` delivers one input, so a test reads a node between deliveries; it never settles a node.
- Device faults (`World::run_failing`) fire within a run: a call answering `OutcomeUnknown` on a dead device is one the log cannot judge (issues/sync-tests-owed.md, Built, untested end to end); calls failing so are osis `api::a_write_failing_in_storage_answers_its_outcome_and_closes_the_node`'s.
- A write by a node removed before it heard is undone unless another writer held it in time (spec/validity.md §2.3 Addenda): the log counts a write as superseding only once a quiet passed with its writer still a writer.

**Sync `World`**
- `run` moves the world clock by dial ticks (about an hour on `contacts`) and jumps to every wake within `HORIZON_MS`, so a short `until` or a `MAX_DRIFT` wait passes inside one run: `skew` a node or lower `w.horizon_ms`. `RULE_CAP` is per world: a hand world sets `w.cap`.
- `power_off` restarts the monotonic clock from 0 while wall clocks run on.
- A storm panic in a partitioned world is often dial ticks toward cut-off peers: raise `w.cap` first. `step_or_wake` stays true while a node dials a partitioned peer: bound such loops by world time.
- The quiet checks run at the end of every `World::run`, partitioned ones included. The must-hold checks (`harness/quiet.rs`) judge only units that moved since they last ran (store and engine feeds; verdicts, pending commits, sources and members compared), the whole world where a node was added, opened again, went on or offline, lied, or changed its dial publishing or fork side, and once more at the world's drop while it still stands at its last run's quiet (unless that check was whole). A reader's opening secrets per unit are compared too (commits under other units move them). A blob leaving is not followed itself: each way one leaves moves a followed input (its commit forgotten, entries removed, its row rewritten, a commit pending again). A world dropped past its last quiet gets no whole check: issues/sync-harness-end-check-past-quiet.md.
- No World lever splits a rotation from its step or one fetch over two sources: deliver such a race by hand inside the `w.write` closure.
- A world test of a change made while a peer is away passes with the in-place judgement removed (the reconnect judges everything): mutation-check with the peer away and back.
- A count test on `history::world_of` turns the memo debug comparisons off first.

**Counting**
- `costs::take` counts per thread; the sync `World` splits each count by node. `testenv::Cpu` counts only threads testenv ran.
- A count taken inside a `measured` closure zeroes what the closure is measured by: n/10n checks pass at 0.
- A new `osis_base::costs` count shows in every test comparing all spans: keep a counter one test reads outside the shared table.
- A memo read before its key is inserted computes again at the next look: look once before counting.
- A cost test varying only what the node closure holds cannot see a pass judging every held thing if the filter is uncounted.
- A count test with a tolerance passes with a whole term dropped: mutate each term, make it exact where possible.

**Models and generators**
- roles-model `family_run(stride)`: a stride sharing a factor with a dimension's size fixes that dimension. Probe a failing world by printing it beside its reference, never by shrinking first.
- A generator may build states no encoder writes: check a state decodes from bytes before fixing a rule for it.
- `rng(seed | 1)` over consecutive seeds makes pairs of seeds one history.

**Oracles and isolation**
- A test meant to isolate one mechanism fails with that mechanism alone disabled.
- An oracle choosing subjects by an internal flag breaks across a refactor: choose by a stable fact.
- A differential's exclusion is counted over every world and printed, never applied to failing worlds only.
- A test whose comment claims a state asserts it; a `rejects` case asserting only the error class passes on any earlier rejection.
- A shrunk script of a debug-check failure may shrink to another panic: compare the panic first.

**Other**
- `std::mem::forget` of a redb store as a power cut fails the reopen (the file lock stays).
- osis-perm's `paths/hand*.rs` mirror roles-model's hand worlds by name: grep before renaming. A helper swapped for a "superset" can pass the default tests and fail a `_plain` property.
- Ephemeral bodies do not survive a restart. `tools/ignores.py --run` runs ignored tests alone: confirm an un-ignore in the crate's full run.
- A long by-hand job runs from a copied test binary (notes/build.md, Footguns).
- A failure class in an issue keeps its script, not only its seed.

## Storms and oracle fixes
- A storm seed of the world driver shrinks like any (`OSIS_WORLD_SHRINK=1`): its candidates storm at a quarter of the caps (`ManualNet::storm_sooner`) and the shrunk script is played at the full caps after. Then trace the loop (`OSIS_NODE_TRACE=all`) and print the two rules undoing each other.
- An oracle or harness fix gets a corner test: a small world reaching the corner, asserting the oracle's answer there, checked to fail with the fix undone. A fix no world can reach any more is simplified away.

# Test design
> Summary: What osis-engine's and osis-sync's tests are today, by measurement; the five kinds of test they are to become, each one's boundary, oracle and cost; how an area's tests are replaced when it is rewritten; what keeps the suite small; the path; what it would miss.

A test checks a property or a decision, at a boundary that survives a rewrite, by the cheapest system that reaches it. Marks: **m** measured, **r** read, **g** guessed. "Planned" marks what is not built.

## Today
- **Size** **m**: engine 51,967 test lines for 44,801 of code, osis-sync 24,939 for 19,877, osis 9,491 (`tools/loc.py`). 2,304 engine and sync tests, a median 27 lines each in the engine and 21 in sync. The spec has about 2,500 rule bullets, and these tests cite it 6,100 times: the suite is one test per spec sentence, so it is as large as the rules are many.
- **What they check** **r** (100 drawn at random, each read):
  - 46 check a rule of the keys and permissions design (epochs, boxes, rotation, opens by credential, stubs, certificates, deposits).
  - Of the other 54, one tests the harness; 18 assert what a user can observe (reads, rosters, listings, errors, notifications), 8 count work at two sizes, and 27 assert state no user sees (pending flags, index rows, a fake neighbour's lists, messages sent).
  - 42 of those 53 would pass a rewrite that keeps their rule, 15 of them only while their sync module keeps its trait. 7 would not (they read `core.ix` or count named internal steps); 4 are unclear.
- **Cost** **m**: the four binaries take about 2,900 CPU-s. An engine test costs a median 1.2 G instructions whatever it checks: each builds engines with real crypto and debug checks. Sync's 519 module tests cost 18 G together; its 271 `World` tests 2,400 G.
- **Planted faults** **m**: 13 random sites in the engine's content code, each run against all four binaries: a small sample. 6 of 13 caught, 1 reached by no test. Five sites in retention and paged states were reached by 2 to 17 of 2,600 tests, and four of those went uncaught. No kind of test caught one alone but the engine's keys lib tests (2). Sync sites are unmeasured.
- **Refusal tables** **m** (osis-commit, osis-blob, osis-proto): one table per crate, each row one change to a valid input with the exact error, in place of scattered examples. Uncaught faults fell from 47 of 240 to 4 of 222, 25 of 68 to 0 of 59 and 30 of 145 to 1 of 123, with about 775 fewer test lines. Several old examples had been refused for another reason and never reached the rule they named.
- **How faults were found** **r** (32 fixed product faults of notes/studies/bug-causes.md's sample): 15 by reading (reviews, audits), 10 by random runs, 3 by a model, 2 by using the apps, 1 by hand-written tests failing under a change, 1 unclear. Each one a random run found was caught by a property (nodes holding the same commits read alike; the index equals a rebuild; no storm), never by a rule's own assertion. Hand tests failing during a job leave no record, so that share is undercounted.

So the tests restate rules. Half of past product faults were wrong rules, and a test written from a wrong rule passes. What caught those was a property, checked over a combination nobody had written a test for.

## The harnesses
- **The world** (osis `it`, below): kept. The one place a promise is stated, in the model's words only, so no redesign breaks it.
- **The sync `World`** (4,850 lines of harness): a second world of real nodes, one crate lower. Its tests either state a promise, which belongs on the world, or probe stores and engines for a module's decision at a hundred times the cost of the module test beside them. Not one to build today. Unmeasured: whether its tests catch planted sync faults nothing else does (an earlier sample of 18 had them catching 2 alone).
- **`LocalPeer`** (1,303 lines in product code): not one to build today. An engine test needs commits handed to a node. `sync_all`, `tell`, `refer`, `sealable`, `hold` and `show` instead imitate what a unit carries, which is the keys design, so every test on them breaks with it. Its replacement exists in small: `common::hand` and order.rs's `play` and `check`.
- **Sync's module tests over fake neighbours**: kept. The cheapest tests in core, and they catch what world tests miss.
- **Models**: crdt-model stays as osis-crdt's oracle; roles-model stays as osis-perm's until the permissions rethink, then is judged again. A model computing what the engine computes from the same spec sentences caught nothing else missed (held-model, the sync differential): do not rebuild one.

**One world in place of both** was the plan. The world, the board, the module tests and the audit were built, and nothing left the old harnesses: the world cannot hand commits in a chosen order or say what a node holds, which half the tests assert; nothing forced a move, since old tests kept passing; and deleting one needed evidence per test, which planted faults gave for 5% in a session. So that plan holds for the sync `World` and fails for `LocalPeer`: rule tests need a stable boundary of their own, and deletion has to come with a rewrite.

## Target: five kinds
| kind | boundary | oracle | cost a test | count bounded by |
|---|---|---|---|---|
| **Promise** | the public `osis` API on real nodes (the world) | the world's log (`World::check`) and the promise | 1-3 CPU-s **m** | notes/promises.md |
| **History** | one engine: commits in; reads, listings, rosters, errors and bytes held out | nodes handed the same commits agree; the debug checks; the test's claim | 1.1-1.6 G, about an engine test today **m** | properties and features |
| **Module** | a module's declared boundary: a sync module's traits over fakes, a plain data structure, osis-crdt and osis-perm against their models | the decisions its spec section states | under 0.1 G **m** | the module's code size |
| **Count** | either API | work at n and 10n is flat or linear | its fixture | notes/test-scale.md |
| **Bytes** | encoders, parsers, the store's device | a refusal table; vectors, fuzz, a crash at every write | small | the formats |

Beside them: the debug checks in every test, the oracle for derived state; the world driver, the gate's one random run; planted faults as an audit, never a score. No test reads engine internals (`Core` fields, index rows, memo names): what those guarded belongs to the debug checks or to a count test.

**History tests** (engine `tests/it/history`):
- A history is a list of the model's acts by three writers (`A` made the thing, `B` and `C` may write it), as methods, so what a write says of itself combines with any write: `B.sets("one").expiring(HOUR)`, `A.mints("note")`, `C.removes(B)`, `wait(DAY)`. A value names its write: `A.purges("one")`. Writers have one another's commits as made, unless `apart(B)` holds one away until `meet()`. They are real nodes: a witness answers a removal, a purge on replace is compacted. No units, no keys.
- **A hostile party** acts in the same words, as what one with a role can sign: `C.posts("evil").anyway()` (past its role), `C.misquotes("real", B.sets("forgery"))` and `C.invents(B.adds("evil"))` (a snapshot saying what no one wrote), `B.repeats("one", B.sets("two"))` (a second commit on used counters), `.at_once()` (in the same millisecond as the step before). `.unread()` and `.garbled()` are parts of a later build and of none.
- `play` fails if a step is refused or writes nothing. `play_allowing` returns the refused steps, which the test then states.
- `check(history, claim)` hands the commits, in plaintext, to a reader in each way a node may come by them (`Way`): there all along, the clock moving; the same opened again after every commit; everything at the end, reversed, or as a first sync fetches it; each commit of several parts with the rest late; pages and chunks after everything else; second hand, from the node that was there all along, so what it dropped is nowhere; and `A`'s own node, which made its commits. Every node compacts as it goes and forgets as a synced node may. Each is compared, now and long after, with a node keeping every body (reads, listed history, rosters, what waits, which things are held), values that are purged, expired or on a thing nothing holds must be in no store, and the claim runs at each.
- **What `check` cannot see**: the node keeping every body is the same engine, so a rule every node gets wrong alike passes. Claims answer that for removals and the basic rules (`history/rules.rs`); a pair claims nothing, so only the search of the stores speaks there. A source always serves every commit whole: a body every holder dropped too early shows only second hand.
- **Pairs** (`history/pairs.rs`): a feature (expiry, purge, undo, a writer removed and so on) is a few steps in two halves. One table plays every two, both first halves and then both second halves, in either order, the one writing where the other does (`meet_at`), but for what follows a destruction. Half the wrong rules were where two rules met; the table reaches each meeting on purpose, where the random generators reached them by chance. A pair that fails names its issue there, and fails the table once it passes. A row costs 1.2 G a pair **m**, so a feature earns its place by meeting others: one that touches nothing else (a bad part, a value of several blobs) gets its own histories.

**Where a table fits.** A table fits a judgement of one input alone: a row is a valid input with one change and the exact outcome. In the engine that is what a writer is refused for (`Error::Permission`, `NotHeld`, a setting over its bounds), what makes one delta invalid by itself, and a record or entry blob that is bad input. In sync it is each message a module refuses or closes for, with its `Code`, and each entry a store refuses. It does not fit a rule whose outcome turns on other commits, their order or the clock (retention, pending, validity through removals, what a unit carries), nor a module's decisions over several steps. Those are histories; the pairs table is the same form for them, a row being two features, not one change.

### A rule's test: three examples
**Retention**, spec/history.md Final: "A body that left history never comes back into it, whatever is set later." Today `setting::leaving_history_is_final` is 24 lines over `LocalPeer::sync_all`, in one arrival order, with an assertion on `body_not_dropped`. As a history:
```rust
// spec/history.md Final: what left history stays out, whatever is set later.
#[test]
fn leaving_history_is_final() {
    let h = play(&[A.keeps(2 * DAY), B.sets("one"), B.sets("two"), wait(3 * DAY), A.keeps(u64::MAX)]);
    check(&h, |n| assert!(!n.lists("one")));
}
```
The claim runs at a node that heard the second setting first, one restarted between, and one that never got "one": none is written out.

**Applying commits**, spec/commits.md "Nothing waits for a part": no test of its own. `check` gives every commit of several parts with each part late, so every history checks it. Of parts.rs's 24 tests (1,008 lines) what stays is the fragments whose commit has a part that is invalid, pending or outside the node closure.

**Sync**, spec/sync-judgement.md §4 Dropped bodies ("fetched again where present"): a decision of `read`, so a module test over `read::Ground` with a fake ground. `read::a_missing_body_is_fetched_once_per_connection` is that test today (22 lines, 0.04 G) and stays, rewritten only when `read`'s boundary is. What a user relies on, a body coming back after a lost connection, is promise `[common-synced]` on the world. A sync `World` test asserting store entries between the two, at 9 G, is the shape that goes.

## Rewriting an area
A worker rewriting an area replaces its tests; nothing is ported.
1. Read the area's properties (its spec file's Properties, its promises) and list its decisions. That list is the input, not the old tests.
2. Delete the area's tests that reach internals at the start. Keep running its promise, history, count and bytes tests: they pass unchanged. One that must change means a rule changed, and the commit says which.
3. Build. Each property gets its histories or its promise test, each feature its fragment in the pairs table, each decision of a new module a module test.
4. While building, drive `check` with a throwaway random generator of histories. A failure becomes a constructed history; the generator is not committed.
5. Audit: plant about 50 faults in the new files (`tools/plant_sites.py`, `tools/mutate.py`). Each survivor is a missing history, a cost only a count test sees, or dead code. The commit gives caught of planted.

A job rewriting tests with no code change plants the same faults before and after, and lands only if nothing caught before goes uncaught.

## What keeps it small
- The kinds are closed: a test of none of them is refused in review.
- A fault's reproducer is a history or fragment in a table that exists, never a new function with its own setup.
- One test per decision, at the lowest boundary that sees it. A promise test of what a history shows is refused.
- `tools/policy.py` (`test_reach`): the engine tests' reads of `core.` and `LocalPeer`'s unit calls only fall. Planned: a crate's test lines only fall while its code does not grow.

## Path
1. **Built**: the history harness, the pairs table, the policy counts (about 900 lines).
2. **With the purge and expiry rewrites** (under way): retention's tests (`retention::` lib tests, shred, setting, expiry_model, covers, covered, resnapshot, half of order: about 8,000 lines **m**) become histories, fragments and counts, about 2,500 **g**: 80 histories at 10 lines (the median of order.rs's `check` tests **m**), a dozen fragments, the counts kept.
3. **Now, a job per area, no code change** (about 16,000 lines **g**, from file sizes, to about 5,000 **g**). Apply, the node closure and the waits are histories but for what has no words in the harness: split paths and sealed forms (the keys design), junk and copies of a slot, counts, walks over pages, and what sync is told (carriers, what is pulled anew). Removals took 380 lines for 1,820 **m**; hostile acts, parts, ephemeral aspects, what is held and writes inside what goes took about 750 for 3,200 **m**. Planted faults **m**: 20 of 53 in apply (16 before, none lost); the node closure and waits only in part, 7 of 10 as before: the rest of that audit is owed (`tools/bin-at` before 1a1bba670e has the tests that went). Left: writes and paged states, the hand-fed CRDT orders in order.rs, undo.
4. **With the keys and permissions rethink**: on the day its build starts, delete every test of the old design, about 45% of engine and sync tests (35,000 lines **r**, from the sample), with `LocalPeer` and the hostile hooks nothing then uses (issues/core-structure.md, item 6). The new design gets promise tests (most exist: they speak of grants and removals, never of keys), module tests no larger than their modules, and a model while its design is open.
5. **After it**: the sync `World`. It starts with a planted-fault run on sync sites, to see what its tests catch alone. Each test left states a promise on the world or goes; its harness goes with the last, and `lies` moves behind `osis::internals`. About 7,000 lines **g**.

End state **g**: about 40,000 test lines for engine, sync and osis against 86,400, of which 9,000 is a guess at the new keys design's tests. Most of the fall is steps 4 and 5. CPU falls with the sync `World` (2,400 G) and rotation's tests (570 G); history tests cost about what the engine tests they replace do.

## What it would miss
Measured on 13 engine sites: no planted fault is caught only by a kind that goes without a successor, but the two caught only by the keys lib tests show what step 4 gives up until the new design's tests exist.
- **A slip in a rule no history or pair reaches** **g**. One test per sentence catches it where that test exists, though half the planted faults are uncaught today.
- **Past failures the tests remember** **r**: most tests record one ("Failed when..."). For code that is rewritten the memory is moot. For code that stays (step 3) the before-and-after audit is the guard, and it is a sample.
- **Derived state in rows a test's work does not touch** **r**: the whole index check runs only where a test's own work covers its cost. An internals test that happens to read such a row catches it today.
- **`pairing-rotation-sync`** **r**, the one sampled fault hand tests caught (three sync `World` tests failing under a keys change): no promise names pairing, so the target catches it only once one does.
- **Wrong rules and unbounded hostile input found by reading** (15 of 32): neither today's tests nor the target's find these. Reading does, and the pairs table is aimed at the wrong rules a random run used to find.

## The board
Each promise in notes/promises.md carries an id (`[convergence]`). A test showing it has a `// promise: <id>` line above its `#[test]`. `python3 tools/promises.py` lists every promise as passing, disabled (its tests are ignored on an issue), not testable or untested. A promise is shown through the public `osis` API on real nodes where the world reaches the rule; a rule about a hostile peer's messages, one layer's own judgement or bytes is named by that layer's test.

## The world
`core/osis/tests/it/world/`, with promise tests in `promises.rs`: real `Osis` nodes on one manual net and clock, public calls only, faults, and `World::check` judging from the world's own log. What it offers and what it cannot state: notes/test-harnesses.md, The world harness.

# Test design
> Summary: The five kinds of test, each one's boundary, oracle and cost; the harnesses kept; the history and world harnesses in detail; how an area's tests are replaced when it is rewritten; what keeps the suite small.

A test checks a property or a decision, at a boundary that survives a rewrite, by the cheapest system that reaches it. A test written from a wrong rule passes, and half of past product faults were wrong rules: what caught those was a property (nodes holding the same commits read alike; the index equals a rebuild; no storm) over a combination nobody had written a test for, or reading.

## Five kinds
| kind | boundary | oracle | cost a test | count bounded by |
|---|---|---|---|---|
| **Promise** | the public `osis` API on real nodes (the world) | the world's log (`World::check`) and the promise | 1-3 CPU-s | notes/promises.md |
| **History** | one engine: commits in; reads, listings, rosters, errors and bytes held out | nodes handed the same commits agree; the debug checks; the test's claim | 1.1-1.6 G instructions | properties and features |
| **Module** | a module's declared boundary: a sync module's traits over fakes, a plain data structure, osis-crdt and osis-perm against their models | the decisions its spec section states | under 0.1 G | the module's code size |
| **Count** | either API | work at n and 10n is flat or linear (notes/test-scale.md) | its fixture | notes/test-scale.md |
| **Bytes** | encoders, parsers, the store's device | a refusal table; vectors, fuzz, a crash at every write | small | the formats |

Beside them: the debug checks in every test, the oracle for derived state; the world driver, the gate's one random run; planted faults as an audit, never a score. No test reads engine internals (`Core` fields, index rows, memo names): what those guarded belongs to the debug checks or to a count test.

**Where a table fits.** A refusal table (osis-commit, osis-blob, osis-proto) judges one input alone: a row is a valid input with one change and the exact outcome. In the engine that is what a writer is refused for, what makes one delta invalid by itself, and a record or entry blob that is bad input; in sync, each message a module refuses or closes for with its `Code`, and each entry a store refuses. A rule whose outcome turns on other commits, their order or the clock is a history.

## The harnesses
- **The world** (osis `it`): the one place a promise is stated, in the model's words only, so no redesign breaks it.
- **The engine's `Peer`**: a node to which a test hands commits. Keep it to handing packages over: one that imitated what a unit carries broke every test on it when that changed.
- **Sync's module tests over fake neighbours**: the cheapest tests in core, and they catch what world tests miss.
- **The sync `World`**: a second world of real nodes, one crate lower, to go. Its tests either state a promise, which belongs on the world, or probe stores for a module's decision at a hundred times the cost of the module test. It starts with planted faults on sync sites, to see what its tests catch alone. Each test left states a promise on the world or goes.
- **Models**: crdt-model is osis-crdt's oracle, roles-model osis-perm's. A model computing what the engine computes from the same spec sentences caught nothing else missed: do not build another.

## History tests
Engine `tests/it/history`:
- A history is a list of the model's acts by three writers (`A` made the thing, `B` and `C` may write it), as methods, so what a write says of itself combines with any write: `B.sets("one").expiring(HOUR)`, `A.mints("note")`, `C.removes(B)`, `wait(DAY)`. A value names its write: `A.purges("one")`. Writers have one another's commits as made, unless `apart(B)` holds one away until `meet()`. They are real nodes: a witness answers a removal, a purge on replace is compacted. No units, no keys.
- **A hostile party** acts in the same words, as what one with a role can sign: `C.posts("evil").anyway()` (past its role), `C.misquotes("real", B.sets("forgery"))` and `C.invents(B.adds("evil"))` (a snapshot saying what no one wrote), `B.repeats("one", B.sets("two"))` (a second commit on used counters), `.at_once()` (in the same millisecond as the step before). `.unread()` and `.garbled()` are parts of a later build and of none.
- `play` fails if a step is refused or writes nothing. `play_allowing` returns the refused steps, which the test then states.
- `check(history, claim)` hands the commits, in plaintext, to a reader in each way a node may come by them (`Way`): there all along, the clock moving; the same opened again after every commit; everything at the end, reversed, or as a first sync fetches it; each commit of several parts with the rest late; pages and chunks after everything else; second hand, from the node that was there all along, so what it dropped is nowhere; and `A`'s own node, which made its commits. Every node compacts as it goes and forgets as a synced node may. Each is compared, now and long after, with a node keeping every body (reads, listed history, rosters, what waits, which things are held), values that are purged, expired or on a thing nothing holds must be in no store, and the claim runs at each.
- **What `check` cannot see**: the node keeping every body is the same engine, so a rule every node gets wrong alike passes. Claims answer that for removals and the basic rules (`history/rules.rs`); a pair claims nothing, so only the search of the stores speaks there. A source always serves every commit whole: a body every holder dropped too early shows only second hand.
- **Pairs** (`history/pairs.rs`): a feature (expiry, purge, undo, a writer removed and so on) is a few steps in two halves. One table plays every two, both first halves and then both second halves, in either order, the one writing where the other does (`meet_at`), but for what follows a destruction. A pair that fails names its issue there, and fails the table once it passes. A row costs 1.2 G a pair, so a feature earns its place by meeting others: one that touches nothing else gets its own histories.

```rust
// spec/history.md Final: what left history stays out, whatever is set later.
#[test]
fn leaving_history_is_final() {
    let h = play(&[A.keeps(2 * DAY), B.sets("one"), B.sets("two"), wait(3 * DAY), A.keeps(u64::MAX)]);
    check(&h, |n| assert!(!n.lists("one")));
}
```

## Rewriting an area
A worker rewriting an area replaces its tests; nothing is ported.
1. Read the area's properties (its spec file's Properties, its promises) and list its decisions. That list is the input, not the old tests.
2. Delete the area's tests that reach internals at the start. Keep running its promise, history, count and bytes tests: they pass unchanged. One that must change means a rule changed, and the commit says which.
3. Build. Each property gets its histories or its promise test, each feature its fragment in the pairs table, each decision of a new module a module test.
4. While building, drive `check` with a throwaway random generator of histories. A failure becomes a constructed history; the generator is not committed.
5. Audit: plant about 50 faults in the new files (`tools/plant_sites.py`, `tools/mutate.py`). Each survivor is a missing history, a cost only a count test sees, or dead code. The commit gives caught of planted.

A job rewriting tests with no code change plants the same faults before and after, and lands only if nothing caught before goes uncaught. Owed so: writes and paged states, the hand-fed CRDT orders in order.rs, undo, the sync `World`.

## What keeps it small
- The kinds are closed: a test of none of them is refused in review.
- A fault's reproducer is a history or fragment in a table that exists, never a new function with its own setup.
- One test per decision, at the lowest boundary that sees it. A promise test of what a history shows is refused.

## The board
Each promise in notes/promises.md carries an id (`[convergence]`). A test showing it has a `// promise: <id>` line above its `#[test]`. `python3 tools/promises.py` lists every promise as passing, disabled (its tests are ignored on an issue), not testable or untested. A promise is shown through the public `osis` API on real nodes where the world reaches the rule; a rule about a hostile peer's messages, one layer's own judgement or bytes is named by that layer's test.

## The world
`core/osis/tests/it/world/`, with promise tests in `promises.rs`: real `Osis` nodes on one manual net and clock, public calls only, faults, and `World::check` judging from the world's own log. What it offers and what it cannot state: notes/test-harnesses.md, The world harness.

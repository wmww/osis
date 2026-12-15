# The world and the promise board
> Summary: The promise board, the world harness that states promises on real nodes, what it cannot express, and what planted faults showed about which test systems earn their place.

Each subsystem states its few properties, and each property is checked by the cheapest system that can reach it. A system stays while it catches what nothing else does, or is the only check of a stated property (notes/principles.md, Tests are designed like the system).

## The board
Each promise in notes/promises.md carries an id (`[convergence]`). A test showing it has a `// promise: <id>` line above its `#[test]`. `python3 tools/promises.py` lists every promise as passing, disabled (its tests are ignored on an issue), not testable or untested. A promise goes through the public `osis` API on real nodes where the world reaches the rule. A rule about a hostile peer's messages, one layer's own judgement or bytes is named by that layer's focused test.

## The world
`core/osis/tests/it/world/`, with promise tests in `promises.rs`.
- **Nodes**: real `Osis` nodes over in-memory stores on one `internals::ManualNet`, with one manual clock and a skew per node. A world is a function of its seed and the calls on it. `contact(i, j)` lets `j` dial `i`. `World::new` has every contact, `strangers` none, `sharing` one shared thing; all are copied from one built per process.
- **Doing**: public calls only (`mint`, `grant`, `hand` a locator, `share`, `remove`, `lower`, `write`, `clear`). The one exception is a hostile node's commit (`forge`, `take` in promises.rs), since no honest node makes or serves one.
- **Faults**: `online(i, false)`, `restart`, `power_loss`, `run_failing` (the n-th durable write fails), `skew`, `hold` (a slow link), lost bytes. `quiet()` brings every node online and delivers until nothing is due.
- **The log** records what the world did: roles given, removals, values written and superseded, who had received what. Checks judge from it alone, never from what a node says about itself.
- **`World::check`**, after a quiet, on any history: readers reached by one another read alike; nobody reads what it was never given, or what was written after its removal; overwritten values are gone; standing values are read; nothing pends without a reason. Each node's debug end checks run as it closes.
- **Named tests** build a short history, call `check` and assert their own promise. Grants through things and to the public are outside the log (`mint_unlogged`): the test asserts on them itself.
- **Removed is never held** (`World::removed_never_held`): a node that lost a role is compared with a twin that never had it. Off in the driver (`driver::NEVER_HELD`) until issues/removed-holds-what-never-held-lacks.md closes.
- **State probes** (`read_secrets`, `opened_by`, `record`, `forensic`) are for a named test whose promise no read shows, never for `check`.
- **The driver** (`promises_hold_of_any_history_plain`) plays seeded histories on three or four nodes and checks at each quiet. It also makes forks: two admins cut off from each other, each removing the other, with the other nodes hearing one or the other first. A failure prints its seed and script; replaying and shrinking: notes/test-harnesses.md, Env vars and seeds. Its coverage floors are set at most at half the least any window of seeds reached.

**What the world cannot state**, each a gap to settle and not a reason for a second harness:
- hostile peers beyond forged commits, and boxes sealed to a removed holder (only a node trying every box it gets would show one);
- in the driver: grants through things, two forks of one thing, a fork party switching sides, clocks that drift at a rate;
- a device failing inside a call, whose outcome the log cannot judge (issues/sync-tests-owed.md);
- no strip of a purged part from a stored blob shows in a read: osis-sync `deletes::` and engine `sync::tests_facts` check it.

The engine's `LocalPeer` and osis-sync's `World` stay for rule tests, which assert state no read shows, and for what this world lacks (accounts of several nodes, lies). A promise among their tests moves here once this world can set it up.

## What planted faults showed
Random mechanical faults (`tools/plant_sites.py`, `tools/mutate.py`) were run against every subsystem's tests. They are an audit, run on a module after its tests are rewritten: never a score, and never the reason a test exists. A fault no test catches shows the tests are not sensitive to that line; many such lines only bound cost. What is left uncaught: issues/untested-rules.md.
- A model computing what the engine computes from the same spec sentences caught nothing the hand worlds and debug checks missed. held-model, the sync differential and the crdt properties went for that reason: do not rebuild them.
- roles-model and crdt-model catch faults nothing else does, and stay.
- osis-sync's own decisions were the least tested. Each of its modules now has a layer of tests over its trait boundary with fake neighbours, for seconds of cost. Those catch faults the world tests miss, not the reverse.
- The randomized properties that stay are the only test failing under a named control: osis-sync `forks::a_store_serves_every_side_of_a_fork_plain` and engine `forks::orders_read_alike_plain`. Whether the world driver's forks cover them is not measured.

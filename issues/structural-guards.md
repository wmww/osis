# Structural guards: what would have made the recent faults impossible
> Summary: Seven guards against whole classes of fault. Built: an ear for every party in the engine and sync test worlds, no-progress as an error in release, a ledger of AEAD use, reopen as a no-op in the engine. Open: every act counted beside ballast, a control for every checker, one reading type, and the rest of the first four. Rejected: a type for outside names, shredding by default, a seal-once key type.
> Priority: normal
> Tags: tests, security, engine, sync, crypto, store

Marks, in 5 to 7: **d** the fix's diff was read, **c** its commit message or issue only, **g** guessed. Their lines are guesses.

## What the faults have in common
Of the branch's faults, most were found the day a test first reached them, by an oracle that already existed: the node keeping every body, the search of the store, the eavesdroppers of `tests/it/keys.rs`, the counts at n and 10n, `LoopGuard`. Three things let them be written and stay:
- **The oracle was asked per test.** `World::hears` was an assertion a test must think to make; the counts are of operations someone listed.
- **No hostile act reached it.** The eavesdroppers stood beside every node while a writer could name another thing's key; no history had a writer who did.
- **The guard was off where it matters.** `LoopGuard::round` returned at once in release; the search for erased bytes ran over a store whose one leaf was rotated by any shred.

So the guards below are mostly oracles made unconditional, in the way `memo::Checks` is: stated once, on in every test, with a control showing each can fail. Only 2 and 7 change product structure. What lies open in 1 to 4 is under each; 5 to 7 are not built.

## The guards
### 1. The ear: built in the engine's keys worlds and the sync `World`
**What.** `common/ear.rs` (engine tests, shared by osis-sync's harness; notes/test-harnesses.md, The ears). Every secret any party ever had is tried on every ciphertext the world made, and what each party opens, holds a key of or is served is judged by a replay of the role commits, never by a node. `keys/swapped.rs` puts every ID a hostile writer names for every other of its kind.
**Found.** A role commit whose basis names one of another thing: later commits resting on it, a revoke among them, pended for good at every node holding the thing alone. A role joined from two sides of a fork, twice, once through a store's own reading and once through the maps sync serves by. Planted, it finds a key handed on by its name alone, the joined role and the revoke hidden by a held-back grant, in the engine; in the sync `World`, whose nodes are all honest, a rotation left out and a unit named to anyone.
**Not found.** Nonce reuse, loops, cost, bytes on disk; what a header says to who may not read it; a revoked party's reading inside a known window, which is excused. What a hostile node finds in the sync `World`, and what it does not: notes/test-harnesses.md, A hostile node.
**Owed.** The osis world, which comes back with its crate; with it `world/never_held.rs`, which this replaces. A part held back for good as a way of `check`.

### 2. No progress is an error, in release too: built, but for the driver
**What.** `LoopGuard::round` gives an error in every build (notes/test-harnesses.md, Loop guards). What is owed of a thing's keys is bounded thing by thing, and a cover that covers nothing is taken back (issues/false-copies-loop-covers.md has what is left).
**Owed.** With the one driver of the transaction's end (issues/verdict-remnants.md): `Verdicts` gains "set aside until an input it read moves", in place of `Core::covers_aside`, `drops_aside` and the retry of a failed key at every input. A policy count of unguarded `loop`s only falls.

### 3. A ledger of AEAD use: built
In `osis_crypto::aead`. It found no reuse. Planted, it finds the history entry of the first design. It sees two encryptions in one process alone: one key and nonce used before and after a restart of the process are never compared.

### 4. Reopen is a no-op: built in the engine
**What.** `Engine::standing`, generated from `group::indexes!`, `tables!` and the fields of `Core`; compared after every commit of every history, and one node at each rest of a keys world (notes/test-harnesses.md, Opened again).
**Found.** A seal not opened, so a false one not told, until the next start. What a forgotten revoke had gathered, kept until the next start.
**Not found.** What is wrong alike before and after; what the fields of `Core` named there as caches or as this run's hold: sync's waits, the flows' and the compaction trigger's.
**Owed.** The sync `World`: a restart at quiet moves no byte and names the same units. issues/reload-carries-session-state.md and issues/pass-wait-clock-reset-at-boot.md are of that half.

### 5. Every act counted beside ballast
**What.** `counts.rs` generalised: each act of the history vocabulary is run beside n and 10n of each kind of ballast (other things of the same admin, earlier writes of the aspect, role commits of the thing, actors, peers) and must be flat. A new act is counted unasked, as a new phase is today.
**Stops.** Minting judging every thing, a role commit rewriting the history (**c**); every delivery judging every thing's keys and a revoke costing per thing, once the sync `World` has the same ballast (**c**).
**Costs.** About 150 lines; about 100 CPU-s (**g**: 30 acts, 5 kinds, 2 sizes).

### 6. Every checker has a control
**What.** For each oracle (the search for erased bytes, the node keeping every body, the ear, the ledger, reopen, the guard, the counts) one test plants its violation through `Core::faults` or a harness hook and expects the failure. A guard above lands with its control. Two workflow checks beside it: a push names every test it removes (a policy count of test names against the commit messages), and the revert check of `tools/land` runs before a push to a shared branch.
**Stops.** The search that searched nothing (**d**); 139 tests gone unsaid; a push landing an older tree (**c**).
**Costs.** About 15 lines a checker.

### 7. One reading
**What.** "Whose reading" is three types today: `Option<&SideWalk>` in `keys/read.rs`, `enum Reading` in `sync/peers.rs`, and each function answering own and side by separate code. One `Reading` in `sides.rs` answers stands, valid, grants, grant and keys for both; an answer over several readings is made only by one combinator that returns a verdict, never a map.
**Stops.** A role joined from two sides (**d**: two maps, each a maximum over sides, were joined), in part: the combinator refuses the map. **Not** the destroyed actor or a key counted with no record.
**Built of it.** What a peer is served as is keyed by `sync::By`: an actor in the node's own reading, or the thing itself, each side judged whole. The two never match.
**Costs.** About net zero lines; forks code is touched whole.

## Rejected
- **Names from outside as a type.** Every field of every part is its writer's choice, so the wrapper would be on everything and unwrapped by habit. What fixed the fault stands: a secret store whose every getter takes the thing (`Ring`, `ix.opened`). The class goes to the swap generator of 1.
- **Deletion by default.** Shredding every replaced content row stops both store faults (**d**) and deletes `Shred` from about 160 call sites, but rotates the root at every commit, and the root may sit in slow hardware (issues/root-key-erasure-tier.md). Measure root writes first; undecided until then. A body under its own key does not fit state rows, which merge bodies. "Shred where the transaction erases the aspect" stops neither fault. The search of the store is the oracle; it failed by being vacuous (6).
- **A key that seals once.** Deriving the same key again defeats it; the ledger sees that.
- **"Not held" as a third answer everywhere.** issues/fault-classes.md stands; the keys rules have their own three (counts, void, frozen).
- **A detector of loops across nodes in the product.** Needs causes carried in commits; the models find these before they are built.

## Order
Built: the ledger, the ear in the engine and the sync `World`, loops, reopen in the engine, each with its control.

**After the merge**: the end's driver and set-aside (2), ballast (5), the osis half of 1 and the sync half of 4, one reading for the rest (7) when forks are next touched, the shred measurement.

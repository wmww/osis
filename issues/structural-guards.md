# Structural guards: what would have made the recent faults impossible
> Summary: Design study. Seven guards ranked by faults stopped per line added: an adversary's ear in every test world, no-progress as an error in release, a ledger of AEAD use, reopen as a no-op, every act counted beside ballast, a control for every checker, one reading type. Four are worth doing before `ballast-simple-keys` merges. Rejected: a type for outside names, shredding by default, a seal-once key type.
> Priority: normal
> Tags: tests, security, engine, sync, crypto, store

Marks: **d** the fix's diff was read, **c** its commit message or issue only, **g** guessed. Nothing here was run. Lines are guesses.

## What the faults have in common
Of the branch's faults, most were found the day a test first reached them, by an oracle that already existed: the node keeping every body, the search of the store, the eavesdroppers of `tests/it/keys.rs`, the counts at n and 10n, `LoopGuard`. Three things let them be written and stay:
- **The oracle is asked per test.** `World::hears` is an assertion a test must think to make; the counts are of operations someone listed.
- **No hostile act reached it.** The eavesdroppers stood beside every node while a writer could name another thing's key; no history had a writer who did.
- **The guard is off where it matters.** `LoopGuard::round` returns at once in release; the search for erased bytes ran over a store whose one leaf was rotated by any shred.

So the guards below are mostly oracles made unconditional, in the way `memo::Checks` is: stated once, on in every test, with a control showing each can fail. Only 2 and 7 change product structure.

## Ranked
### 1. The ear: what a party could open, checked at every quiet
**What.** One ear per party in each world (engine `tests/it/keys.rs`, sync `World`, osis world). It is given every byte the party is delivered and every secret its node ever held. At each quiet it tries every secret on every ciphertext it has (wraps, sections, boxes, history entries, derived and actor keys; `osis_crypto::blob::Trial` exists for this), to a fixpoint, looking nothing up by a name. Then, from the world's own log of grants and removals, never from a node's answer:
- a party with no role ever, on any side, opens nothing of the thing and is delivered nothing of it;
- a party holding the sync role and no more opens nothing;
- once a removal is told and nothing is due, the removed party opens nothing written after;
- a grant without history opens nothing from before.

Reach comes with it: a hostile party is a node with an ear; one generator swaps every ID a hostile writer puts in a role commit for each other ID of its type in the world; a part held back for good is a way of `check`.

**Stops.** A secret found by another's name (**d**: with the swap; today's ears open through `Ring::open`, by the names). A part held back hiding a removal (**c**). A reader keeping keys of the side it left, one lowered to sync reading on (**c**). Served through a destroyed actor, or by a role joined from two sides (**d**): by "delivered nothing", where a world makes the fork. **Not**: nonce reuse, loops, cost, bytes on disk.
**Unknown ones.** Any way a key or a unit reaches the wrong party, whatever the mechanism: it states the promise, so it survives the next keys design.
**Deletes.** About 60 `hears` assertions; `world/never_held.rs`, which probes epochs of the old design (**d**).
**Costs.** About 400 lines. Each (secret, ciphertext) pair is tried once, so run time follows what is made.
**Rots by.** An excuse added to the oracle; each names an issue and fails once that passes, as the pairs table does. A format the ear cannot parse opens nothing: its control (6) is a planted leak.

### 2. No progress is an error, in release too
**What.** `LoopGuard::round` returns an error with the loop's name and last rounds in every build; its 17 loops pass it up. The step fails as any fault of its input does, and rolls back. Then, with the one driver of the transaction's end (issues/verdict-remnants.md): `Verdicts` gains "set aside until an input it read moves", so a key still owed after its own act is reported once and not tried at every input. A policy count of unguarded `loop`s only falls (102 `loop`/`while` against 17 guards, **g** by grep).
**Stops.** issues/false-copies-loop-covers.md (critical, open: any writer hangs every other writer inside one transaction, an admin too, again at every open). A floor above every key (**d**: rotations bounded per input instead of endless). issues/read-judgement-loop-unguarded.md. **Not**: loops across nodes or steps (sides rotating against each other, a destroyed thing wanted and let go): those are the models' and the storm check's.
**Unknown ones.** Every fixpoint hostile input can keep from settling becomes one refused item, not a node dead for good.
**Costs.** About 80 lines for the guard, the driver as that issue says. A wrong bound now refuses honest work; every debug test already runs the same bound.
**Rots by.** A bound raised to quiet it (notes/arbitrary-values.md applies); a new loop with no guard.

### 3. A ledger of AEAD use
**What.** In debug builds `aead::seal` records, for each fixed or derived nonce, (key, nonce) against a hash of AD and plaintext, and panics when a second plaintext comes under the same pair. `aead::seal` and `ZERO_NONCE` become private to osis-crypto; other crates get a seal that draws its own nonce.
**Stops.** The history box (**c**): its first test with two entries at one key. **Unknown ones.** Six fixed-nonce sites each rest on a comment today (blob, wrap, section, path entry, KEM body, history entry); the wrap's holds only while a blob's order is a function of the blob.
**Costs.** About 40 lines, one place, every test of every crate. **Rots by.** A seal written outside `aead`, which the private API refuses.

### 4. Reopen is a no-op
**What.** `group::indexes!` gives an equality of the facts in memory and `group::derived!` the keys each table follows, so neither can leave a field out. The harness's "opened again after every commit" way compares the reopened node with the one that stayed open: facts, followed keys, and what the facade says is owed. In the sync `World`, a restart at quiet moves no byte and names the same units. State that is the session's is declared so, per field.
**Stops.** Owing nothing after an open (**c**); a grant's public keys lost from its index row (**d**); a restarting reader shredding its kept units, a start opening every entry (**c**). It shows issues/redeliver-reopens-at-every-open.md, reload-carries-session-state.md and pass-wait-clock-reset-at-boot.md as failures.
**Costs.** About 150 lines. The same equality serves "forgetting changes no answer" beside the node keeping every body.
**Rots by.** A field declared session state to pass.

### 5. Every act counted beside ballast
**What.** `counts.rs` generalised: each act of the history vocabulary is run beside n and 10n of each kind of ballast (other things of the same admin, earlier writes of the aspect, role commits of the thing, actors, peers) and must be flat. A new act is counted unasked, as a new phase is today.
**Stops.** Minting judging every thing, a role commit rewriting the history (**c**); every delivery judging every thing's keys and a removal costing per thing, once the sync `World` has the same ballast (**c**).
**Costs.** About 150 lines; about 100 CPU-s (**g**: 30 acts, 5 kinds, 2 sizes).

### 6. Every checker has a control
**What.** For each oracle (the search for erased bytes, the node keeping every body, the ear, the ledger, reopen, the guard, the counts) one test plants its violation through `Core::faults` or a harness hook and expects the failure. A guard above lands with its control. Two workflow checks beside it: a push names every test it removes (a policy count of test names against the commit messages), and the revert check of `tools/land` runs before a push to a shared branch.
**Stops.** The search that searched nothing (**d**); 139 tests gone unsaid; a push landing an older tree (**c**).
**Costs.** About 15 lines a checker.

### 7. One reading
**What.** "Whose reading" is three types today: `Option<&SideWalk>` in `keys/read.rs`, `enum Reading` in `sync/peers.rs`, and each function answering own and side by separate code. One `Reading` in `sides.rs` answers stands, valid, roster, grant and keys for both; an answer over several readings is made only by one combinator that returns a verdict, never a map.
**Stops.** A role joined from two sides (**d**: two maps, each a maximum over sides, were joined), in part: the combinator refuses the map. **Not** the destroyed actor or a key counted with no record.
**Costs.** About net zero lines; forks code is touched whole.

## Rejected
- **Names from outside as a type.** Every field of every part is its writer's choice, so the wrapper would be on everything and unwrapped by habit. What fixed the fault stands: a secret store whose every getter takes the thing (`Ring`, `ix.opened`). The class goes to the swap generator of 1.
- **Deletion by default.** Shredding every replaced content row stops both store faults (**d**) and deletes `Shred` from about 160 call sites, but rotates the root at every commit, and the root may sit in slow hardware (issues/root-key-erasure-tier.md). Measure root writes first; undecided until then. A body under its own key does not fit state rows, which merge bodies. "Shred where the transaction erases the aspect" stops neither fault. The search of the store is the oracle; it failed by being vacuous (6).
- **A key that seals once.** Deriving the same key again defeats it; the ledger sees that.
- **"Not held" as a third answer everywhere.** issues/fault-classes.md stands; the keys rules have their own three (counts, void, frozen).
- **A detector of loops across nodes in the product.** Needs causes carried in commits; the models find these before they are built.

## Order
**Before the merge**, each finds faults in the branch as it stands:
1. The ledger (3): smallest, and the branch wrote new sealing code.
2. The ear in the engine's key worlds and the sync `World` (1), with its control and the erased search's (6).
3. `LoopGuard` in release (2, first half): `keys::act::finish` is new and a hostile writer reaches it.
4. Reopen equality in the engine (4): the keys' indexes are all new.

**After**: the end's driver and set-aside (2), ballast (5), the sync and osis halves of 1 and 4 as those crates come back, one reading (7) when forks are next touched, the shred measurement.

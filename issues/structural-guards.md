# Structural guards: what would make whole classes of fault impossible
> Summary: Oracles made unconditional, on in every test with a control showing each can fail. Built: an ear for every party, no-progress as an error in release, a ledger of AEAD use, reopen as a no-op in the engine. Open: the rest of those, every act counted beside ballast, a control for every checker, one reading type.
> Priority: normal
> Tags: tests, security, engine, sync, crypto, store

Most faults were found the day a test first reached them, by an oracle that already existed. Three things let them stay: the oracle was asked per test; no hostile act reached it; or it was off where it matters. So these are mostly existing oracles, stated once and always on.

### 1. The ear
Built (notes/test-harnesses.md, The ears; `keys/swapped.rs` puts every ID a hostile writer names for every other of its kind). Planted, it finds a key handed on by its name alone, a role joined from two sides of a fork, a revoke hidden by a held-back grant, a rotation left out, a unit named to anyone. It does not see nonce reuse, loops, cost, bytes on disk, or what a header says to who may not read it.
**Owed**: the osis world, where it would replace `world/never_held.rs`; a part held back for good as a way of `check`.

### 2. No progress is an error, in release too
Built (notes/test-harnesses.md, Loop guards). **Owed** with issues/verdict-remnants.md, One driver. A policy count of unguarded `loop`s only falls.

### 3. A ledger of AEAD use
Built, in `osis_crypto::aead`. It sees one process alone: a key and nonce used before and after a restart are never compared.

### 4. Reopen is a no-op
Built in the engine (`Engine::standing`; notes/test-harnesses.md, Opened again). **Owed**: the sync `World`, where a restart at quiet moves no byte and names the same units. issues/reload-carries-session-state.md is of that half.

### 5. Every act counted beside ballast
Not built. `counts.rs` generalised: each act of the history vocabulary run beside n and 10n of each kind of ballast (other things of the same admin, earlier writes of the aspect, role commits of the thing, actors, peers), and flat. A new act is counted unasked. About 150 lines.

### 6. Every checker has a control
Not built as a rule: for each oracle one test plants its violation through `Core::faults` or a harness hook and expects the failure.

### 7. One reading
Not built; when forks code is next touched. "Whose reading" is three types: `Option<&SideWalk>` in `keys/read.rs`, `enum Reading` in `sync/peers.rs`, and separate code for own and side elsewhere. One `Reading` in `sides.rs` answers stands, valid, grants and keys for both, and an answer over several readings is made only by one combinator that returns a verdict, never a map. That stops a role joined from two sides.

## Rejected
- **Names from outside as a type**: every field of every part is its writer's choice, so the wrapper would be on everything and unwrapped by habit. A secret store whose every getter takes the thing does it.
- **Deletion by default** (shred every replaced content row): deletes `Shred` from about 160 call sites, but rotates the root at every commit, and the root may sit in slow hardware. Measure root writes first.
- **A key that seals once**: deriving the same key again defeats it; the ledger sees that.
- **"Not held" as a third answer everywhere**: tried on 8 sites, fits 2. The reasons are usually three or more and particular, so each wants its own enum.
- **A detector of loops across nodes in the product**: needs causes carried in commits.

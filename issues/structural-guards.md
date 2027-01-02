# Structural guards: what would make whole classes of fault impossible
> Summary: Oracles made unconditional, on in every test, each with a control showing that it can fail. What is left to build of them, and what was rejected.
> Priority: low
> Tags: tests, security, engine, sync, crypto, store

Most faults were found the day a test first reached them, by an oracle that already existed. Three things let them stay: the oracle was asked per test; no hostile act reached it; or it was off where it matters. Built: the ears, loop guards, reopening as a no-op in the engine (notes/test-harnesses.md), a ledger of AEAD use (`osis_crypto::aead`).

## To build
- **The ear in the osis world**, where it would replace `world/never_held.rs`; a part held back for good as a way of `check`. The ear does not see nonce reuse, loops, cost, bytes on disk, or what a header says to who may not read it.
- **Loop guards**: the rest with issues/verdict-remnants.md, One driver. A policy count of unguarded `loop`s only falls.
- **The AEAD ledger** sees one process alone: a key and nonce used before and after a restart are never compared.
- **Reopening in sync's `World`**: a restart at quiet moves no byte and names the same units.
- **Every act counted beside ballast**: engine `counts.rs` generalised, each act of the history vocabulary run beside n and 10n of each kind of ballast (other things of the same admin, earlier writes, role commits, actors, peers). A new act is counted unasked.
- **Every checker has a control**: for each oracle one test plants its violation through `Core::faults` or a harness hook and expects the failure.

## Rejected
- **Names from outside as a type**: every field of every part is its writer's choice, so the wrapper would be on everything and unwrapped by habit. A secret store whose every getter takes the thing does it.
- **Deletion by default** (shred every replaced content row): deletes `Shred` from about 160 call sites, but makes for good the root write that nearly every commit costs now, and need not (issues/a-write-costs-a-new-root.md). What only grew has nothing to shred. Removals all shred: notes/local-store.md, Shred semantics.
- **A key that seals once**: deriving the same key again defeats it; the ledger sees that.
- **"Not held" as a third answer everywhere**: tried on 8 sites, fits 2. The reasons are usually three or more, so each wants its own enum.
- **A detector of loops across nodes in the product**: needs causes carried in commits.

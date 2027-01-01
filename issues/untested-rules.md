# Rules no test catches
> Summary: Rules that can be broken in the code with no test failing, by crate: each wants a small test that fails without the rule, or the rule shown to be redundant and removed.
> Priority: low
> Tags: tests, sync, crdt, store, perm

Found by planting faults (`tools/mutate.py`, `tools/plant_sites.py`). A plant that survives says the tests are blind, not that the rule is dead: read every path that reaches it first. Of sites drawn at random the tests caught 13 of 42 in the engine and 24 of 40 in osis-sync; more than half of the misses changed only a cost. Where one was a rule, it was about bytes held or sent that no read shows.

Swept whole: osis-base, osis-commit, osis-proto, osis-blob, osis-store, osis-transport, osis-perm's timeline, graph and types, and osis-crdt's walk, shape, seq_wire, wire and fragment. What peers' bytes are refused for has tables (`core/commit/src/tests/refusals.rs`, `rejections` in `core/proto/src/msg/tests.rs`): a new rule there takes a row.

## osis-engine, by weight
- `keys/act.rs` `seeds_missing`, `waits`: while a cause of a succession is not held, no seal of its keys is added for whom it may have left out (spec/actors.md §7). `actors::nobody_seals_to_who_a_cause_not_held_yet_took_out` passes without the rule too: something else stops the seal there, untraced.
- `keys/lost.rs` `read_then`: an ended grant saying retain keeps a copy only for a node that read by it just before (spec/keys.md §13).
- `retention/snapshot.rs`: an invalid snapshot gives nothing (`live_part`, `valid_at`, five sites; spec/validity.md §2.4).
- `retention/purge.rs` `rejudge_carried`: only a valid snapshot's facts count (spec/history.md §8); whose purge it is; `want == had`.
- `retention/pending.rs` `strip_carried_waiting`: a waiting snapshot that carries a purged value loses it on disk while it waits. `stripped_joined`: a part no request drops is fetched again.
- `retention/freed.rs` `lost`: a piece another source still links is not released.
- `engine/roles.rs` `closed`: an actor that expired or was released is no actor.
- `flows/grants.rs`: whoever may only grant on may not grant without history.
- `closure/mod.rs`: only a thing held read reaches by its strongs; only one pending on a fork tells the difference.
- A part stamped after a thing's destruction, arriving while the creation is held, waits as on an unknown thing (spec/history.md §11).
- A held commit whose author's key unit goes, so that it can no longer be judged, pends again, and one's own stays held (spec/commits.md §4).
- Bounds at equality in `retention/leaving.rs` `own_gone`, `bounds.rs`, `mod.rs`, `snapshot.rs` `ending_before`.
- osis-crdt's `Fragment::read_needs`, which the engine's references rest on: another record of the key that the delta does not name (`joined_with_another` of what is held), and an element loaded below a key that names a reference (`ReadNeeds::Any`).
- `retention/freed.rs` `part_links`: two links of a body to one blob, one of them false, both count.
- `engine/reads.rs` `replaced_at` read later in the transaction that moved it.

Reached by no test: a fault at a step's own end, outside any unit's work; damaged caches rebuilt at an open; a purge whose authors are misnamed; `final`; a thing with several actors, acting as each; a lying store, end to end; the cost of what keys do at n and 10n.

## osis-sync
- `opens/share.rs` `gives`: a node wanting a thing serves its unit to whom the thing's grants give a role. `opens/show.rs`: `passed_on`, a thing kept until the end of the node's own role went to every connected peer; `shows`, nothing shown to a peer that shares the thing already.
- `streams/pull.rs` `r.whole` with no cursor, `pl.stopped`, and the row of an entry held here; `streams/serve.rs` an event larger than a page, and an ephemeral delete listed; `read/owed.rs` the count of full units.
- `read/live.rs`: a blob without bytes counts as none. `store/follow.rs`: a carrier whose blob's row goes before its entry.

## Others
- osis-crdt: `codec.rs` `derived_ok`'s deletion clause (a snapshot whose deletion is stamped `Derived`); `delta.rs`, the key and dot clauses of a removal's match.
- osis-transport: LAN sockets, run only by hand; `listen_all` keeping a listener at an unchanged address; the writer pump stopping at a failed write; `p2p.rs`, the end of a relayed stream, a parked direct connection, the punch loop; `unix.rs`, the peer's user ID against ours (no test can run as another user).
- osis `syncing.rs`: an actor's `connected` counts only connections that share a thing it reads.
- osis-store: `btree.rs` `shred || !merged` (a page left by a merge while shredding); `root.rs`'s magic bytes, a failed sync of the root file, and of its directory when created.
- osis-schema: `check.rs`'s `MAX_CHECK_WORK`; reserved names and identifiers checked in a schema given as a value.

## Promises
Tests that name a promise of notes/promises.md and would pass without a part of it, by weight:
1. **nothing-discarded**: that a node hands on what it cannot read, and reads it once it can.
2. **sealed-secrets**: that every secret on the wire is sealed. The test is of one seal.
3. **history-verified**: that a version forged by a reader or a revoked writer is listed nowhere as valid.
4. **closure-collected**: a thing synced again after its release. **offline-returns**: a node back after `ROLE_KEEP`.
5. **app-engages-any-state**: any state but an aspect of a wrong shape.
6. **wrong-clock**: a clock far behind. **tids**: a second creation record for one tid is ignored.

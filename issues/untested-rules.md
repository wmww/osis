# Rules no test catches
> Summary: Rules that can be broken in the code with no test failing, by crate: each wants a small test that fails without the rule, or the rule shown to be redundant and removed.
> Priority: low
> Tags: tests, sync, crdt, store, perm

Found by planting faults (`tools/mutate.py`, `tools/plant_sites.py`). A plant that survives says the tests are blind, not that the rule is dead: read every path that reaches it first. Plants that only change cost, or that are equivalent, are not listed; expect many when sweeping a file again.

What osis-commit, osis-blob, osis-proto and osis-crypto refuse of a peer's bytes is held by tables naming each rule's exact refusal: `core/commit/src/tests/refusals.rs`, `rejections` in `core/proto/src/msg/tests.rs` (with `differential`, a second decoder written from the spec), and each module's own tests in the other two. A new rule there takes a row. Left without one, as no peer can cause them: a derived signing key of small order (`sign.rs` `derive`, 2^-125), the verifying key y = p (refused as small order too).

Swept whole: osis-base, osis-commit, osis-proto, osis-blob, osis-store, osis-transport, osis-perm's timeline, graph and types, and osis-crdt's walk, shape, seq_wire, wire and fragment. The rest of osis-crdt was not.

## osis-crdt
- `codec.rs` `derived_ok`'s deletion clause: a snapshot whose deletion is stamped `Derived`.
- `stream.rs`: where a page is cut, and how records are grouped.
- `delta.rs`: the key and dot clauses of a removal's match.
- Not read through: `held.rs` `h.wins`, `row_pages.rs` `nest`, `page_view.rs`'s graft reset, `page_join.rs` `x < c`.

## osis-transport
- LAN sockets, only run by hand: the multicast destination, the fallback send, which send errors are skipped.
- `listen_all` keeping a listener at an unchanged address; the writer pump stopping at a failed write.
- `p2p.rs`: the end of a relayed stream, a dial item with no address, a parked direct connection, the punch loop.
- `unix.rs`: the peer's user id against ours (no test can run as another user).
- The test net itself: stream closing, NAT mappings and filters.

## osis-engine
Judging and dropping:
- `retention/snapshot.rs`: an invalid snapshot gives nothing (`live_part`, `valid_at`, five sites; spec/validity.md §2.6).
- `retention/purge.rs` `rejudge_carried`: only a valid snapshot's facts count (spec/history.md §8). Needs a valid one beside an invalid one stating less of who may purge. Also whose purge it is (`*who == purge_author`).
- `retention/pending.rs` `stripped_joined`: a part no request drops is fetched again. Needs a purge that falls while the part waits.
- `retention/freed.rs` `lost`: a piece another source still links is not released.
- `retention/leaving.rs` `own_gone`, `retention/bounds.rs` and `retention/mod.rs`'s bounds at equality.
- `engine/reads.rs` `replaced_at` read later in the transaction that moved it.

Keys: planted at random in `keys/` and `engine/roles.rs`, 20 faults, 7 caught. The rest are guards another check repeats, or turn on a commit only a hostile writer signs: a key added at one that does not rest on its ends, a removal saying retain counted as a grant of read (`boxes_its_grants`). What sync asks the engine about is left to its own tests: `per_unit/facts.rs` `holds_entry`, `unit_body`; `per_unit/own.rs`; `waits/missing.rs`.
- `closure/mod.rs`: only a thing held read reaches by its strongs. Only a thing pending on a fork tells the difference.

## osis-sync
- `read/live.rs`: a blob without bytes counts as none (the fake already says so).
- `store/follow.rs`: a carrier whose blob's row goes before its entry.

## osis
- `syncing.rs`: an actor's `connected` counts only connections that share a thing it reads.

## From samples, not read through
Planted at random and caught by no test of their own crate. The crates above were not run against them, so read each first; some will be equivalent or only cost.

osis-commit `builder.rs` (the writer): a split path missing a thing written.

osis-crdt `seq_wire.rs`: a run longer than `MAX_RUN`; a writer's run starting at a `Derived` source; a run's positions and undeletes outside the writer's counter range. `codec.rs` (about line 1180): a snapshot whose reset, value removal or enum case is stamped `Derived`; `Slots` differing from the register's embedding (`carried != ..`). `lifecycle.rs` and `undo.rs`: several sites of `remove_writes` and of what an undo copies.

osis-store: `btree.rs` `shred || !merged` (a page left by a merge while shredding); `root.rs`'s magic bytes, a failed sync of the root file, and the sync of its directory when created.

osis-schema: `check.rs`'s `MAX_CHECK_WORK`; reserved names and identifiers checked in a schema given as a value (`schema.rs`).

osis-engine (its lib and `it` tests):
- `apply/walks.rs` `w.missing.contains_key(..)`; `apply/validity.rs` `h.kind != Kind::Role` and `at == p`; `apply/unindex.rs` `m.holds(*ai)`.
- `engine/write.rs`: the record's expiry (`rec.expires()`) and `form == Form::Commit`.
- `retention/`: `drops.rs` and `mod.rs` `why == DropFor::Cover`; `mod.rs` `purged_unlisted` and `m.holds(ai)`; `purge.rs` `i.ak() == &t.ak`; `forget.rs` `Fate::Stays` and `Scope::Whole`; `snapshot.rs` `snapshot_valid`; `compact.rs` `role_kept`.
- `undo/mod.rs` `!memory` beside the undo expiry.
- A later sample of the content files (its content tests alone): `apply/atomic.rs` `n.dropped(ai)`, `h.kind.has_own_writes()`, `grants`; `apply/walks.rs` `p.nest + 1`; `engine/pages.rs` a key named twice (`keys.iter()..len() != keys.len()`) and an edit against a length no longer the text's (`pl.shown() != e.base_len()`); `engine/view.rs` `!self.knows(tid)`; `retention/bounds.rs` `a.ak.signal()`, `setting_body_held`; `retention/mod.rs` `m.valid_at(ai)`, `!lasting(..)`; `retention/compact.rs` `is_gone`; `retention/freed.rs` `m.stripped(ai)`, `refs.blobs.contains(..)`; `retention/forget.rs` `read_path`.

## The engine, from the keys rewrite
Rules main's old engine tests reached and no test reaches now:
- a fault at a step's own end, outside any unit's work; damaged caches rebuilt at an open;
- a purge whose authors are misnamed;
- an own invalid write shown to its author, and `final`;
- a thing with several key actors, signing as it; `take_unresolved`;
- absolute bytes of a thing and of a small commit; memory held by ephemeral lists;
- what sync asks the engine of an entry (engine `per_unit/facts.rs`, `per_unit/own.rs`, `waits/missing.rs`): osis-sync's tests alone reach it;
- a lying store, end to end; the cost of what keys do at n and 10n.

**Counted again** once the permissions unit was built, at sites drawn at random over the whole crate (tools/plant_sites.py; walk.rs and sides.rs left out), each against its own crate's default tests:

| crate | planted | caught |
|---|---|---|
| osis-engine | 42 | 13 |
| osis-sync | 40 | 24 |

Of the engine's 29 misses 17 change nothing a user could see: a shortcut or a cost (`carriers.rs` 172, `receipt.rs` 173, `walks.rs` 380, `closure/mod.rs` 279, `closure/units.rs` 198, `commits.rs` 286, `listing.rs` 548, `refs.rs` 428, `keys/act.rs` 99, `bodies.rs` 51, `leaving.rs` 429), the tests' own means (`checks.rs` 109, `write.rs` 261 and 1208), a dump (`explain.rs` 155), a more careful form than needed (`write.rs` 592), a clause another repeated (`facts.rs` 326, gone). Three led to more: what a blob anyone opens may hold (`units.rs` 296, now tested) and the header of a compacted purge request (`units.rs` 230, `purge.rs` 712: issues/compacted-purge-reaches-nobody-new.md). Left, by weight:
- `retention/purge.rs` `want == had`: what a request takes of a forgotten commit, judged again as a role moves (`rejudge_carried`, above).
- `retention/pending.rs` `strip_carried_waiting`: a waiting snapshot that carries a purged value loses it on disk while it waits. No engine test reaches it. One that only looks once the snapshot joined passes without it.
- `engine/roles.rs` `closed`: an actor that expired or was released is no actor.
- `retention/snapshot.rs` `ending_before` at equality; `retention/drops.rs` `bounded` of a part not held; `retention/mod.rs` `unanswered`: a commit nobody answered for goes.
- `flows/grants.rs`: whoever may only grant on may not grant without history. `apply/validity.rs` `perm_ak` of `created.0`; `refs/kept.rs` `counted` (issues/ephemeral-history-holds-nothing.md).

Of osis-sync's 24, four were caught by a run that never ended. Of its 16 misses, `opens/share.rs` `r.open.insert(s, c) != own`, `s.kind == UnitKind::Permissions && now.is_some()`, `read/judge.rs` `toward`'s first guard, `read/pieces.rs` `e.by.is_empty()`, `store/entries.rs` `unmade` and a cap at equality read as cost or as a guard another repeats. None was traced further than its own function. Left, by weight:
- `opens/share.rs` `role < Some(Read)`: a peer whose role is read is not told that its role ended.
- `status/live.rs` `other_bodies`: only another blob of the same body counts as that body held elsewhere, on which a leaving node drops its own.
- `streams/pull.rs` `p.pending.len() >= REPORT_WINDOW` at a Stream: what a source that ignores the window can leave in hand. A flood of plain entries does not reach it, as each settles in its own step.
- `streams/pull.rs` `r.whole` with no cursor (reached by no test), `pl.stopped`, and the row of an entry held here; `streams/serve.rs` an event larger than a page, and an ephemeral delete listed; `read/mod.rs` an idle role body; `read/owed.rs` the count of full units.

What both crates' misses have in common: they are shortcuts, equalities and second guards. Where one was a rule, it was about bytes held or sent that no read shows.

## Promises
Each promise of notes/promises.md is named by a test, but these tests would pass without a part of it. By weight:
1. **deleted-stays-deleted, blind-store-learns**: that no value, key or name is in clear in what a node keeping a thing in a blind store is given, and that a purge leaves nothing at a node that was away (issues/sync-tests-owed.md, Security).
2. **nothing-discarded**: that a node hands on what it cannot read, and reads it once it can. The tests see a part wait and the user told once.
3. **sealed-secrets**: that every secret on the wire is sealed. The test is of one box.
4. **history-verified**: that a version forged by a reader or a removed writer is listed nowhere as valid.
5. **closure-collected**: a thing synced again after its release. **offline-returns**: a node back after `ROLE_KEEP`.
6. **app-engages-any-state**: any state but an aspect of a wrong shape.
7. **wrong-clock**: a clock far behind. **tids**: a second creation record for one tid is ignored.

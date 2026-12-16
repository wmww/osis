# Rules no test catches
> Summary: Rules that can be broken in the code with no test failing, by crate: each wants a small test that fails without the rule, or the rule shown to be redundant and removed.
> Priority: low
> Tags: tests, sync, crdt, store, perm

Found by planting faults (`tools/mutate.py`, `tools/plant_sites.py`). A plant that survives says the tests are blind, not that the rule is dead: read every path that reaches it first. Plants that only change cost, or that are equivalent, are not listed; expect many when sweeping a file again.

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
- `retention/purge.rs` `rejudge_carried`: only a valid snapshot's facts count (spec/history.md §8). Needs a valid one stating no facts beside an invalid one that does. Also whose purge it is (`*who == purge_author`).
- `retention/pending.rs` `stripped_joined`: a part no request drops is fetched again. Needs a purge that falls while the part waits.
- `retention/freed.rs` `lost`: a piece another source still links is not released.
- `retention/leaving.rs` `own_gone`, `retention/bounds.rs` and `retention/mod.rs`'s bounds at equality.
- `engine/reads.rs` `replaced_at` read later in the transaction that moved it.

Keys, to leave for the rethink:
- `rotation/members.rs` `record_taken`; `rotation/mod.rs` `role_boxed`'s `lowered` clause (the record grant lowered and given again in one sync); `rotation/claimed.rs` `gives`; `copy_readable_by`'s loop over kept holders, reached by no test.
- `closure/mod.rs`: only a thing held read reaches by its strongs. Only a thing pending on a fork tells the difference.

## osis-sync
- `opens/mod.rs` `of_head` and `proof_of_head`: opening the head with one head key alone. `opens/holds.rs` `holds_role`: proofs judged without their copies.
- `opens/mod.rs` `acks_moved`: nothing tells its readers when only the position moves.
- `read/live.rs`: a blob without bytes counts as none (the fake already says so).
- `sync/stranded.rs` `take_stranded_from`: a stranded report on a unit kept in a blind store.
- `store/follow.rs`: a claim page arriving after its blob (a blob parked for it opens only when something else wakes it); a carrier whose blob's row goes before its entry.
- `Engine::blob_awaits_secrets`: a part held from a certificate copy goes missing when access is lost, and the secrets come back later.

## osis
- `syncing.rs`: an actor's `connected` counts only connections that share a thing it reads.

## From samples, not read through
Planted at random and caught by no test of their own crate (osis-commit's also not by osis-vectors). The crates above were not run against them, so read each first; some will be equivalent or only cost.

osis-commit, all checks on bytes from a peer unless said:
- `blob.rs`: a path key its entry does not commit to; path keys in order; an empty path key list; a part's delta that is no array; a section that is not canonical (`canon != pt`); a header-only copy carrying path keys of things it does not destroy.
- `header.rs`: a derivation list past `MAX_CHAIN_DEPTH`; an aspect group with nothing after its head.
- `path.rs`: a path entry's padding being zeros; a listed path breaking its rules (`listed_ok`).
- `tree.rs`: a tree node's hash against its link (`node_hash(..) != link.hash`); a tree with more than one root.
- `builder.rs` (the writer): a split path missing a thing written.

osis-crdt `seq_wire.rs`: a run longer than `MAX_RUN`; a writer's run starting at a `Derived` source; a run's positions and undeletes outside the writer's counter range. `codec.rs` (about line 1180): a snapshot whose reset, value removal or enum case is stamped `Derived`; `Slots` differing from the register's embedding (`carried != ..`). `lifecycle.rs` and `undo.rs`: several sites of `remove_writes` and of what an undo copies.

osis-store: `btree.rs` `shred || !merged` (a page left by a merge while shredding); `root.rs`'s magic bytes, a failed sync of the root file, and the sync of its directory when created.

osis-schema: `check.rs`'s `MAX_CHECK_WORK`; reserved names and identifiers checked in a schema given as a value (`schema.rs`).

osis-engine (its lib and `it` tests):
- `apply/walks.rs` `w.missing.contains_key(..)`; `apply/validity.rs` `h.kind != Kind::Role` and `at == p`; `apply/unindex.rs` `m.holds(*ai)`.
- `engine/write.rs`: the record's expiry (`rec.expires()`) and `form == Form::Commit`; `per_unit/blobs.rs` `MAX_CHAIN_DEPTH` at equality.
- `retention/`: `drops.rs` and `mod.rs` `why == DropFor::Cover`; `mod.rs` `purged_unlisted` and `m.holds(ai)`; `purge.rs` `i.ak() == &t.ak`; `forget.rs` `Fate::Stays` and `Scope::Whole`; `snapshot.rs` `snapshot_valid`; `compact.rs` `role_kept`.
- `undo/mod.rs` `!memory` beside the undo expiry.
- A later sample of the content files (its content tests alone): `apply/atomic.rs` `n.dropped(ai)`, `h.kind.has_own_writes()`, `grants`; `apply/walks.rs` `p.nest + 1`; `engine/pages.rs` a key named twice (`keys.iter()..len() != keys.len()`) and an edit against a length no longer the text's (`pl.shown() != e.base_len()`); `engine/view.rs` `!self.knows(tid)`; `retention/bounds.rs` `a.ak.signal()`, `setting_body_held`; `retention/mod.rs` `m.valid_at(ai)`, `!lasting(..)`; `retention/compact.rs` `is_gone`; `retention/freed.rs` `m.stripped(ai)`, `refs.blobs.contains(..)`; `retention/forget.rs` `read_path`.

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
- `sync/units.rs`: only a thing held read reaches by its strongs. Only a thing pending on a fork tells the difference.

## osis-sync
- `opens/mod.rs` `of_head` and `proof_of_head`: opening the head with one head key alone. `opens/holds.rs` `holds_role`: proofs judged without their copies.
- `opens/mod.rs` `acks_moved`: nothing tells its readers when only the position moves.
- `read/live.rs`: a blob without bytes counts as none (the fake already says so).
- `sync/stranded.rs` `take_stranded_from`: a stranded report on a unit kept in a blind store.
- `store/follow.rs`: a claim page arriving after its blob (a blob parked for it opens only when something else wakes it); a carrier whose blob's row goes before its entry.
- `Engine::blob_awaits_secrets`: a part held from a certificate copy goes missing when access is lost, and the secrets come back later.

## osis
- `syncing.rs`: an actor's `connected` counts only connections that share a thing it reads.

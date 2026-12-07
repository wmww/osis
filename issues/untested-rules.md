# Rules no test catches
> Summary: Rules whose plant (`tools/mutate.py`) fails no test, one section per crate: each wants a small test that fails without the rule, or the rule shown redundant and removed. A surviving plant shows the tests are blind, not that the rule is dead: decide by reading every path that reaches it.
> Priority: low
> Tags: tests, sync, crdt, store, perm

## osis-crdt
Plants that fail no osis-crdt lib test (run without `winners_from_scratch`/`seq_winners_from_scratch`, osis-engine's tests not tried; files swept: access, codec, copies, delta, page, page_index, page_join, page_view, paging, row_pages, seq_wire, shape, stream, walk, most of fragment and wire):
- `walk.rs` (about 30: most of the write visitor's arms dropped) and `shape.rs` (10: the plain-struct and put-only-map tests): likely seen only through osis-engine's tests.
- `stream.rs`: the stream's page cut (`d.top.len() > params.target` as `>=` or `false`), `!derived_ok(&f)`, the record grouping (`rid == id`, `g.dot != id.dot`, `!found.is_empty()`), `a < b`.
- `seq_wire.rs` decode: an undelete's chars against its range (`cs.len() as u64 != j - i + 1`) and a list run's content length (`fs.len() as u64 != n`) dropped, `overlaps(..)` dropped, `chars.is_some()`/`!flag` as `true`: the canonical re-encode seems to refuse the same inputs; deleting them wants every path that decodes untrusted runs shown to re-encode.
- `wire.rs`: `note_bare`'s snapshot exemption (`self.kind == DeltaKind::Snapshot`) and `self.collecting`; the own-source and session checks (`*s == self.own`, `s.dot.src == self.own`, `*b == self.own`, `sessions.len() == rest.len()`, the commit-source clause), `!c.bad`, `q.is_empty()`, `a < b`, `a == b`.
- `delta.rs`: the key and dot clauses of a removal's match (`!a.keys.contains_key(k)`, `a.of_dot(..).next().is_none()`); `page_join.rs` `x < c`; `page_view.rs` `*c >= r`.
Not yet swept: held, lifecycle, linearize, ops, seq, seq_diff, seq_lin, seq_ops, seq_place, seq_span, stamp, state, touch, undo, view, winners (about 1,000 plants at about 10 s each).

## osis-transport
Swept about 100 of 270 plants (lan, lib, link, manage, mem, multi); fail no osis-transport default test:
- `lan.rs` socket paths, seen only by the by-hand networking tests (not tried): the multicast destination check (`to == multicast(..)`), the fallback send when no scope sent (`!sent && !scopes.is_empty()`), the send errors skipped (`EMSGSIZE`, refused/reset kinds).
- `listen_all`: a listener kept by `relisten` (planted `false`: every URL listened afresh); `link.rs`: the writer pump stopping at a failed write (`r.is_err()`), `serve`'s exit once no session lives.
- `manage.rs` `Backoff`'s jitter (`min(d / 2)`, `d / 2 + 1`); `mem.rs` test net: stream closing, `fin`, the opener, an empty read; `multi.rs` a listen URL of another scheme.

## osis-base
Cost-only plants left (each changes work, never a result; no counter to see it by):
- `cbor` `check`: a map key or set element holding a link sends `check` through a full decode (`self.links_read != links` planted as `true`: every map and set decodes).
- `PageCutter::feed` stops hashing once the content condition held (`if self.hit` planted away).
- `Tid::parse`'s length check before decoding; `ValueMap::insert`/`ValueSet::insert`'s append when the new key sorts last.
- `promise`: `self.promised > self.buf.len()` planted as `>=` is equivalent (every promised item takes a byte, and the top item is promised by none).
- `memo/`: about 100 plants survive osis-base's own tests (debug checks, `costs` counters, prune thresholds, `read_log`'s fast path, the clock's horizon); not yet run against osis-engine's, osis-sync's and osis's tests (about 700 CPU-s a plant), nor read.
- `loop_guard` (debug diagnostic): re-deriving the bound one round early or late.

## osis-store
`pager.rs` and `store.rs` plants that fail no osis-store test (not yet read; osis-engine's tests not tried), by function:
- `Pager::recover_in_place`: `self.next_ver.max(meta.next_ver)` as `min` (versions reused after a failed write: wants a fault-injected write, then a commit whose rows must not collide); `Retry::failed`'s `min(RETRY_MAX)` as `max`; `begin`'s `Instant::now() < r.at` as `<=`; `check`'s `self.lost.is_some()` dropped.
- `Dirty::rollback_to`: the `dead` spill flag restored (`dead` as `false`), the undo log cleared when no savepoint is left; `Dirty::is_empty`'s `self.spills == 0`; `commit`'s refusal of a page left out for change (`DirtyUnit::Taken`).
- Key tree: `ensure`/`node` at the top (`level == self.top_level()`, `idx == 0` as `true`), the node cache's clear (`self.nodes.len() >= self.cfg.node_cache` as `>` or `false`: an unbounded cache), the commit's tree growth (`entry.is_none()`, `grows`, `level < old_top`, `old.is_some()`, `self.ensure(level, idx)?`), the erase walk (`!self.ensure(..)`, `level > 0`); `spill_if_due`'s `>` as `>=`.
- `store.rs`: the memory overlay's table bit (`t.0 & MEM_TABLE != 0` dropped in five places), its row and blob removals (`gone`, `self.mem.blob_remove(id)`), savepoint and undo guards (`open_savepoints() > 0`, `!self.mem.undo.is_empty()`, `!self.d.is_empty()`), `*v == val`, `durable`, the row counts' `+ 1`, `n < PAGE`, a unit state's `u32` length check, a range's empty end (`start >= e`), the catalog's `catalog == u64::MAX`, the blob kind's index, the key display (`*b == b'/'`, `min`s).
- Forensic support (the shredding tests' attacker): `forensic_unit_slot`, `forensic_clear_row` and the padding check of a row it opens: weakening the attacker passes every test, so the oracle wants a test that it recovers each kind of row.

## osis-perm
Plants (timeline.rs, graph.rs, types.rs) that fail no osis-perm, osis-engine or osis-keys test but the two already listed in tools/known_failures.txt (osis's own tests not tried):
- `standing_since`, `standing_since_all`, `standing_on_holders`: each `v.is_some_and(|e| !e.says_retain())` planted as `v.is_some()` (a retain grant counted as standing).
- `lowered`: `(*r).max(e.role)` as `e.role`, and `e.role < *r` as `<=`.
- `audits`: `*r == Role::Admin || new.is_some_and(|v| v.may_grant)` without the admin clause.
- `edges_at`: `self.paths.closed_by_part(&g, at)` as `false`.
- `key_grants`: `ts.is_none() || e.alive_at(ts)` as `true` (an expired key grant listed).
- `merge` (two updates of one reading): the grants' `min` and the cuts' `max` each planted as the second update's key.
- `lowered_unaudited`: `v.filter(|v| v.lets_grant())` as `v`.
- graph `set`: a record grant's explicit copy kept (`*e != RECORD_GRANT` as `true`).
- types `earliest`: `a.min(b)` as `a.max(b)`.

## Covered so far
Swept this way, survivors fixed or listed above: osis-commit (validate, verify, header, path, tree, lists), osis-proto, osis-blob, osis-store (btree, overlay, record, nodelog, cipher, root, file, pager, store.rs), osis-perm's timeline, graph and types (a sample), osis-base (but `memo/`: osis-base's tests only). Plants were generated by a script over every comparison (boundary and flip), `if` condition (never true), `&&`/`||` clause (dropped), `+ 1`/`- 1` and `min`/`max`. Partly swept: osis-crdt and osis-transport (sections above).

## osis-sync
- **`Engine::blob_awaits_secrets`** parks an entry under every thing whose section of its blob did not open, held part or not; planting the old clause back (only parts counting missing, `body_missing`) fails no sync test nor 6 differential seeds. Its case: a part held from another blob (a certificate copy) goes missing with no move of the entry (dropped as access is lost), and the thing's secrets come back later: only the parking reopens the entry. A test builds that by hand.

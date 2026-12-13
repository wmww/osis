# Rules no test catches
> Summary: Rules whose plant (`tools/mutate.py`) fails no test, one section per crate: each wants a small test that fails without the rule, or the rule shown redundant and removed. A surviving plant shows the tests are blind, not that the rule is dead: decide by reading every path that reaches it.
> Priority: low
> Tags: tests, sync, crdt, store, perm

## osis-crdt
From the test-design sample (notes/test-design.md), left after a pass (none fails an osis-crdt or osis-engine test):
- Equivalent or cost-only: `held.rs` `above`'s memo hit (`*lo <= *st` as `<`: computed afresh alike); `state.rs` `opt_value_cmp`'s `has_link(x)` (links on one side only compare alike by `Value`'s order), `join_meta`'s `a >= b` and the record pass's `en.created.is_some()` (a spurious change report: `Changes` may over-report, and does on many joins, so no oracle can require the converse); `seq_ops.rs` `op`'s empty-insert returns (an empty run writes nothing, the builder drops it); `seq_lin.rs` the work and arena bounds; `row_pages.rs` `to <= prefix` as `<`, `from < to` as `<=` (an empty range reads nothing either way).
- Not read through: `held.rs` `h.wins` in `held` and in the dating filter (as `true`); `row_pages.rs` `nest`'s `named != id`; `page_view.rs` the graft's reset `max()` as `min()` (maybe equivalent: prune keeps one reset per map dot); `codec.rs` `derived_ok`'s deletion clause (`ok(e.deleted..)` as `true`: a test builds a snapshot whose deletion is stamped `Derived`).
Plants that fail no osis-crdt lib test, properties included (`_large` at full size for stream; osis-engine's tests not tried). shape, seq_wire, wire and fragment are read through; what is left there is cost-only (`wire` `q.is_empty()`, the collecting and checking short cuts, `src_order`'s early return; `fragment` `index_id`'s membership check), equivalent (`check_tables` `a < b`: a repeated source is refused on reading), or unreachable for every input as read:
- `wire.rs` `is_own`'s source clause and `add_commit`'s own-source clause (a foreign stamp at the delta's `ts` cannot occur: sibling keys lie below it), `has_source`'s own clause.
- `wire.rs` a counter below its commit's base, a repeated source: the full check refuses both (`check_tables`), a decode-only read reads them, bounded; untested there.
- `fragment.rs` `is_live`'s presence clause; `part_at`/`reach_with`'s encoding matches (a delta of another encoding writes its `W`, which reaches whole first).
- `stream.rs`: the stream's page cut (`d.top.len() > params.target` as `>=` or `false`), `!derived_ok(&f)`, the record grouping (`rid == id`, `g.dot != id.dot`, `!found.is_empty()`), `a < b`.
- `delta.rs`: the key and dot clauses of a removal's match (`!a.keys.contains_key(k)`, `a.of_dot(..).next().is_none()`); `page_join.rs` `x < c`; `page_view.rs` `*c >= r`.
- `walk.rs`: a sample of 17 plants, all caught; the rest of walk and winners unswept.
Not yet swept: held, lifecycle, linearize, ops, seq, seq_diff, seq_lin, seq_ops, seq_place, seq_span, stamp, state, touch, undo, view, walk, winners (about 1,000 plants at about 10 s each).

## osis-transport
Every file swept; plants that fail no osis-transport default test:
- `lan.rs` socket paths, seen only by the by-hand networking tests (not tried): the multicast destination check (`to == multicast(..)`), the fallback send when no scope sent (`!sent && !scopes.is_empty()`), the send errors skipped (`EMSGSIZE`, refused/reset kinds).
- `listen_all`: a listener kept by `relisten` (planted `false`: every URL listened afresh; over the in-process net a connection the old listener took lives on through a fresh listen at its address, so only real sockets show it); `link.rs`: the writer pump stopping at a failed write (`r.is_err()`), `serve`'s exit once no session lives.
- `p2p.rs`: a relayed stream's end (`self.fin`, `self.gate.is_closed()`, an empty read, `r.read(..)? > 0`), a relay's registrations dropped with their connection (`r.0 != i`) and its buckets kept only for a source with a connection (`*s == src` flipped: equivalent while another source holds one), the bucket's rounding (`b.units < 0` as `<=`, its `+ 1`), a dial item with neither addresses nor relays, a parked direct connection (`!r.gate.is_closed()`), the punch loop (`i > 0`, `ended.is_closed()`, `sock.has_v6()`), an unspecified address as a destination, the ALPN match.
- `quic.rs`: `verify_sig`'s Ed25519-only scheme check (rustls refuses a scheme the verifier did not offer, and the raw key is Ed25519, so redundant twice over: kept as the stated rule), `relisten`'s same-address check, an IPv6 bind.
- `unix.rs`: the peer's uid against our own (a test cannot run a listener as another uid), a socket file's removal on drop, `WouldBlock` on a probe; `sched.rs` the step cap's `>=`.
- `mem.rs` and `nat.rs` (the test net and its NAT model: about 25 plants of stream closing, mappings and filters, multicast); `multi.rs` a listen URL of another scheme.

## osis-base
Cost-only plants left (each changes work, never a result; no counter to see it by):
- `cbor` `check`: a map key or set element holding a link sends `check` through a full decode (`self.links_read != links` planted as `true`: every map and set decodes).
- `PageCutter::feed` stops hashing once the content condition held (`if self.hit` planted away).
- `Tid::parse`'s length check before decoding; `ValueMap::insert`/`ValueSet::insert`'s append when the new key sorts last.
- `promise`: `self.promised > self.buf.len()` planted as `>=` is equivalent (every promised item takes a byte, and the top item is promised by none).
- `memo/`: 98 plants survive osis-base's own tests (debug checks, `costs` counters, prune thresholds, `read_log`'s fast path, the clock's horizon, the cutoff's skips). Run against osis-engine's and osis's tests for 15 of them (cutoff.rs and the start of effects.rs; osis-sync's tests are too slow under these plants, its binary past 7 minutes): one fails a test (`cutoff` `unrecorded(..)` as `false`: `apply::tests_addenda::answered_removals_hold_no_role_rows`), the rest only the known order failures. The other 83 are not run there (about 300 s of the heavy lock a plant).
- `loop_guard` (debug diagnostic): re-deriving the bound one round early or late.

## osis-store
Cost-only plants left in `pager.rs` and `store.rs` (each changes work or memory, never a result):
- `Dirty::rollback_to`'s undo log cleared when no savepoint is left (memory within a transaction); `spill_if_due`'s and the unit cache's `>` as `>=`.
- The memory overlay's table bit (`t.0 & MEM_TABLE != 0` dropped in `pure`, `table_get`, `table_remove`, `table_rows`: a durable lookup of a memory table finds nothing) and `table_rows`' empty range (`start >= e`).
- The row counts' `+ 1`, `cat_any`'s `n < PAGE` as `<=` (one more empty page), the census's key display (`*b == b'/'`, `min`s, the blob kind's index: a diagnostic).
- `forensic_open`'s padding pre-check (the AEAD pass decides alike).
- `ensure`'s answer at and above the top (`level == self.top_level() && idx == 0` as `true`): equivalent, `node` reads the same check and gives none.
- `put_aspect`'s 4 GiB length check: a test would allocate 4 GiB.

## osis-perm
Cost-only plants left (timeline.rs, graph.rs; no osis-perm, osis-engine, osis-keys or osis test fails):
- `edges_at`'s skip of a thing closed before `at` (`self.paths.closed_by_part(&g, at)` as `false`): its grants there read none either way, as `now` holds them closed.
- graph `set`: a record grant's explicit copy kept (`*e != RECORD_GRANT` as `true`): memory only, every read gives the record grant alike.

## osis-engine
- **Node closure plants nothing catches** (engine `it`, lib, osis-sync `it`, the sim, and the sync differential over 40 seeds; notes/test-design.md): the roster-holder want's `gives_holders(tx.core, &y)` as `true`, `evidence/mod.rs` `!self.ix.copies.contains_key(c)` as `false`, `sync/set.rs` `at.is_empty()` as `true`.
- **From the test-design sample** (engine, osis, sync and sim tests, properties at gate size): `retention/purge.rs` `*who == purge_author` as `!=`; `retention/snapshot.rs` `t <= ts.wall_ms().0` as `<`; `retention/pending.rs` `h.kind.is_compaction()` as `true`; `retention/leaving.rs` `!m.own_gone(ai)` as `true`; `retention/bounds.rs` `!h.kind.is_compaction()` as `false`; `retention/mod.rs` `x.0 < ts` as `<=`; `rotation/members.rs` `forks.is_empty() || holder.is_public()` as `false`; `rotation/lost.rs` `copy_readable_by`'s kept-holder loop reached by no test.
- **From the fix differentials' controls** (engine `lib` and `it` default tests, which the plants below all pass; notes/test-design.md, Target step 1). Reachable, untested:
  - `rotation/members.rs` `record_taken(tx.core, c)` as `true` (a grant's left-out record counted with a cause not held). Left for the keys work (left-out records, derived roles).
  - `rotation/mod.rs` `role_boxed`'s `lowered` clause as `false` (a grant giving the mint admin less makes the role boxed): it alone decides where the record grant was lowered and given again before any box or rotation of the role applies here (both arriving in one sync). An outside holder at `r` or above boxes the role by `by` alone, so the case needs the record grant lowered and given again by no outside holder: left for the keys work (derived roles).
  - `retention/mod.rs` `drop_body`'s `crate::apply::rejudged(tx, false)?` dropped: reached where the dropped body is a `keys.0` part whose drop rebuilds keysets; the covering snapshot carries the same keysets, so maybe cost-only (the marks wait for the next apply's re-judge).
  - `rotation/claimed.rs` `gives`'s `!grant_held(..)` dropped: likely redundant with `claimed::settle`, which drops the claims at every re-judge once a grant is held.
  - `sync/units.rs` `strong && reads` as `strong` (only a thing held read reaches by its strongs): a thing lowered to sync loses its references with its readable values, so only a thing pending on a fork (class `Kept` with its read secrets, `class_of`) tells them apart: for the forks work. The detach loop's `f.fx.unwant(&(x, y))` dropped.
  - `engine/edits.rs` `time_passed`'s `tx.core.refold.insert(k)` as `false`: `edits::` tests pass without it (an original past its keep drops its body, a meta change, which refolds anyway); it is reached only where a listing ends with no drop in its transaction (a purge floor past the keep bound), not shown.
- **apply, retention and undo plants no engine test catches** (36 of the 75 from the held-model measurement, notes/test-design.md; the order harness's random generator, since deleted, missed them too). Each wants a hand test or the rule shown redundant (some are likely cost-only); the code is under the verdicts rebuild (notes/engine-verdicts.md):
  - `apply/validity.rs`: `m.entries().all(|(d, r, _, f)| r.is_none() && f.is_some() && own(d))` as `true`; `x == d` as `x != d`; `m.holds(ai)` as `false`; `*k == holder_key(m)` as `*k != holder_key(m)`.
  - `apply/atomic.rs`: `grants` as `true`; `a.ak.as_str() == "secrets.0"` as `true`.
  - `apply/mod.rs`: `matches!(&r, Err(e) if e.is_fault())` as `true`; `n > 0` as `false`; `origin == Origin::Local` as `true`; `fresh` as `false`; `a.ak.as_str() != osis_commit::retention::CREATED` as `false`.
  - `apply/walks.rs`: `t.is_some_and(|t| w.refused(t))` as `false`; `!seen.insert(link.blob)` as `false`.
  - `retention/mod.rs`: `tx.core.mintings(&a.tid).nth(1).is_some()` as `false`; `history::permanent(core, &m.header, a)` as `false`; `m.header.aspects.get(ai).is_some_and(|a| a.ak.signal())` as `true`.
  - `retention/snapshot.rs`: `live_part(tx.core, &x.1, ai)` as `true`; `m.valid_at(ai)` as `true`; `x.1 != *c` as `true`; `h.kind.has_own_writes()` as `true`.
  - `retention/purge.rs`: `!crate::apply::copies::snapshot_valid(tx.core, &s, tid, ak)` as `false`; `self.wide.is_empty()` as `false`; `on(tx.core, &a.tid)` as `true`; `writes_of(&m.header, &c, ai).is_empty()` as `false`.
  - `retention/pending.rs` `stripped_joined`: the purges of a part joined stripped that no held request drops now judged again (`rejudge_purges`) dropped: a purge falling while the part waits, then the part joining.
  - `retention/compact.rs`: `s != c` as `s == c`; `level - 1` as `level`.
  - `retention/freed.rs`: `refs.blobs.contains(&l.blob)` as `false`; `done.is_empty()` as `false`.
  - `retention/bounds.rs`: `last > k` as `true`; `m.aspect(tid, ak).is_some_and(|ai| !m.body_gone(ai) && !m.missing(ai) && m.valid_at(ai))` as `true`; in `engine/reads.rs` (`Reads::replaced_at` for `Tx`) `crate::retention::leaving::dating_due(self.core, tid, ak)` as `false`.
  - `retention/leaving.rs`: `crate::engine::listing::listened(tx.core, &tid, &ak)` as `true`.
  - `retention/needed.rs`: `minted_here(core, t)` as `true` (in `rooted`; `go`'s `gone.is_empty()` is cost-only: what follows does nothing for none).
  - `undo/mod.rs`: `x.0.has_position_reset()` as `true`; `b.seen.contains(&p.1)` as `false`.

## osis
From the test-design sample (notes/test-design.md; osis, chat, account and cli tests): `sources.rs` the multi-thread runtime check (by reading, a thin client on a current-thread runtime runs its own: likely equivalent either way), `syncing.rs` `acting.is_some()` as `false` (an actor's `connected` counting only connections with a thing it reads open; a test needs two networked nodes sharing a thing the actor cannot read).

## Covered so far
Swept this way, survivors fixed or listed above: osis-commit (validate, verify, header, path, tree, lists), osis-proto, osis-blob, osis-store (btree, overlay, record, nodelog, cipher, root, file, pager, store.rs), osis-perm's timeline, graph and types (the survivors: perm `timeline::` tests over a hand-built held set), osis-base (but `memo/`: osis-base's tests only), osis-crdt's walk, shape, seq_wire, wire and fragment, osis-transport. Plants were generated by a script over every comparison (boundary and flip), `if` condition (never true), `&&`/`||` clause (dropped), `+ 1`/`- 1` and `min`/`max`. Partly swept: osis-crdt (section above).

## osis-sync
- **Store under a fork, caught by nothing** (osis-sync's and osis-engine's default tests and `forks::a_store_serves_every_side_of_a_fork_plain`): `opens/mod.rs` `of_head`'s `self.heads.contains(k)` and `proof_of_head`'s `adm.heads.contains(&b)` as `false` (an open of the head by one head sync key alone: a side's members served outdated, which they catch up from, so no end state shows it); `opens/holds.rs` `holds_role`'s proofs judged without their copies (`&proven.copies` as empty).
- **From the test-design sample** (osis-sync's and osis-engine's default tests): `read/live.rs` `blob_len(b)?.is_none()` as `false` at all three sites (the live `Ground` alone: the read layer's fake states an entry without bytes as none; only a world test reaches the live one); `opens/mod.rs` `acks_moved`'s `(*a).min(*b)` as `max` (an `acked_pos` move with the record's names unchanged stamps no peer reader: stale until something else stamps them; an opens-layer test reading who acknowledged owed), `known..is_none_or(.. *x != pos)` as `false` (cost-only, a statement sent again changes nothing); `deposits/offers.rs` `c.src == src` as `false` (cost-only). Engine sync: `sync/stranded.rs` `take_stranded_from`'s `read_head(s)?.is_none()` as `false` (a node keeping S in a blind store may re-seal sync, so `may_reseal` alone does not refuse it; a test of a stranded report on a unit kept in a blind store owed).
  Cost-only, read through: `streams/serve.rs` `offered`'s `!from_start.contains(s)` as `true` (a lift of one entry after the lift of every refusal of S) and `!ops.is_empty()` as `false` (a save of nothing); `read/judge.rs`'s strip loop `out.contains(b)` as `false` (a blob judged twice is one act: `acts` is a set); engine `sync/mod.rs` `asked.now.is_empty()` as `true` (an in-memory cache of derived claim keys forgets an ask: derived again).
- **A claim page arriving after its blob** (`store/follow.rs` `!woken.is_empty()` as `false`, caught by no osis-sync test): the blob, parked for want of the page, is opened again only when something else wakes it. A test needs a commit whose claim pages a peer serves after its blob.
- **`Engine::blob_awaits_secrets`** parks an entry under every thing whose section of its blob did not open, held part or not; planting the old clause back (only parts counting missing, `body_missing`) fails no sync test nor 6 differential seeds. Its case: a part held from another blob (a certificate copy) goes missing with no move of the entry (dropped as access is lost), and the thing's secrets come back later: only the parking reopens the entry. A test builds that by hand.
- **Entry carriers, built by reading** (`store/follow.rs` `Carriers::entries`): the carrier goes once no blob of its commit is named or shown whole, whichever goes last; no test makes a blob's row go before its entry (an entry opened again bad, `open_held`), the order the verdict exists for. Tried in the osis-sync world (pieces.rs' framed blob, its writer a day ahead so it stays pending): an entry logged by hand at the reader is not opened by a live step, and a restart drops it before it pends (a direct `Engine::open_entry` of it pends on `WaitBlobs`); with the writer serving it, the reader's entry leaves by the grace before the lists come. A test needs the framed entry pending at the reader through a pass that does not end, then its lists.

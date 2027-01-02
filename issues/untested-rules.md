# Rules no test catches
> Summary: Rules that can be broken in the code with no test failing, by crate: each wants a small test that fails without the rule, or the rule shown to be redundant and removed.
> Priority: low
> Tags: tests, sync, crdt, store, perm

Found by planting faults (`tools/mutate.py`, `tools/plant_sites.py`). A plant that survives says the tests are blind, not that the rule is dead: read every path that reaches it first. Of sites drawn at random the tests caught 13 of 42 in the engine and 24 of 40 in osis-sync; more than half of the misses changed only a cost. An entry goes here only where a fault would harm somebody: one that costs work, or a bound moved by one, does not.

What peers' bytes are refused for has tables (`core/commit/src/tests/refusals.rs`, `rejections` in `core/proto/src/msg/tests.rs`): a new rule there takes a row.

## osis-engine, by weight
Keys, words, validity and snapshots wait for issues/design-pass.md:
- `keys/act.rs` `seeds_missing`, `waits`: while a cause of a succession is not held, no seal of its keys is added for whom it may have left out (spec/actors.md §7). `actors::nobody_seals_to_who_a_cause_not_held_yet_took_out` passes without the rule too: something else stops the seal there, untraced.
- `keys/lost.rs` `read_then`: an ended grant saying retain keeps a copy only for a node that read by it just before (spec/keys.md §13).
- `retention/snapshot.rs`: an invalid snapshot gives nothing (`live_part`, `valid_at`, five sites; spec/validity.md §2.4).
- `retention/purge.rs` `rejudge_carried`: only a valid snapshot's facts count (spec/history.md §8); whose purge it is.
- `retention/pending.rs` `strip_carried_waiting`: a waiting snapshot that carries a purged value loses it on disk while it waits.
- A held commit whose author's key unit goes, so that it can no longer be judged, pends again, and one's own stays held (spec/commits.md §4).
- A purge whose authors are misnamed.

The rest:
- `retention/freed.rs` `lost`: as a node loses read, a piece of a large value that something left of the thing still links is not released. At risk: the value in a copy it retains.
- `retention/pending.rs` `stripped_joined`: a part whose purge fell while it waited is fetched again.
- osis-crdt's `View::context` (page_view.rs): what a page two levels down is read below, the outer page's part of it. Left out, no test fails: who reads a state so asks for its writes alone.
- `closure/mod.rs` `judge`: only a thing held read reaches by its strongs. Without it a thing may stay that nothing read here holds; only one pending on a fork tells the difference.
- `retention/bounds.rs` `copied_in`: a header forgotten while a snapshot with a false copy of its writes stays has that copy placed again.
- Caches damaged on disk and rebuilt at an open; a fault at a step's own end, outside any unit's work.

## osis-sync
- `streams/pull.rs` `best_wrap`: a wrap with the key in the clear, shown for a sealed entry, is not taken over the one given. At risk: a lying source shuts a reader out of an entry. A source that shows such a wrap, and gives either it or a false sealed one, does not bring the rule into play in `shown_falsely`; why is untraced, so it may be redundant.
- `opens/share.rs` `found_shared`: a unit this side wants is not dropped as stale where the peer's listing leaves it out.
- `read/live.rs` `log_own`: an entry logged again verbatim counts as logged, so the unlike one it replaces goes (`Act::Rewrite`).
- `streams/want.rs` `judge`: an entry refused for its stamp, which the same source then shows under a good one without its bytes, is fetched. The refusal is judged again as that source's row moves (read); a stamp refused until the grants move, and a second source's good one, are tested.
- `read/live.rs` `blob`: a blob without bytes counts as none. `store/follow.rs`: a carrier whose blob's row goes before its entry.

## osis-store, osis-transport
- `root.rs` `write_slot`, `sync_parent`: the system's own failure to sync the root file, or its directory, is a failure (the tests' planned ones take the same way out). At risk: a deletion reported done that a power cut undoes.
- `unix.rs` `dial_within`: a listener of another user is refused though the address names that user's key. No test can run as another user.

## osis-crdt
- `codec.rs` `derived_ok`'s deletion clause (a snapshot whose deletion is stamped `Derived`); `delta.rs`, the key and dot clauses of a removal's match.

## Promises
A promise with a part no test shows says so at its line in notes/promises.md ("Untested"), by weight: nothing-discarded, sealed-secrets, history-verified, closure-collected, app-engages-any-state.

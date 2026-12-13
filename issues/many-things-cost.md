# Minting with many things held: work per make grows with them
> Summary: Minting one more thing costs about 4x the CPU at 2,000 things held as at 200 (debug). Two causes, both checked. Sync's bodies of home's record are read again under every unit that certifies it, O(n) per make with no bound (26% of the growth). Compaction of the account's `holds.0` is O(n) per snapshot (about 40%): the old snapshot's cover judgment streams the new one's root once per small group, and freed links and tree refs walk every page.
> Priority: normal
> Tags: engine, sync, performance, tests

Measured with osis `minting::*`, `tools/cpuprof` and `costs::by_caller` probes: 200 makes after n held, less a run without them, at n = 200 and 2,000. The 200 makes add about 2,600 samples at 200 and 11,000 at 2,000. Each test that `minting::*` counts for a single make is flat. The growth is in work that falls on some makes and not others, or that the counters do not see.

## Sync bodies of a record every unit certifies (unbounded)
- Cause (checked: a probe in `sync_bodies_read`): home's record commit (Role kind, Commit form: `keys.0`, `actor.0`, `created.0`, `secrets.0` on home) is named by the certificates of every thing minted with home as admin. Certificates carry the records up the record chain (spec/sync-judgement.md §2). So each make adds one unit to `certified(c)`. `Core::sync_bodies` is one `Cutoff` row per commit, so it runs `bodies_at` again for every unit: 298, 299, ... units on consecutive makes at 300 held. sync `Read::settle_on` then diffs every (unit, copy) key of the row.
- Share: `sync_bodies_read` adds 2,190 samples (+26%), and it keeps growing linearly with n.
- Direction: keep bodies per (commit, unit), with a feed of the units each commit gains and loses, so a new unit costs only its own rows. `Engine::sync_body` already keeps one unit's row. The read module would follow (unit, commit) keys, not whole commits.

## Compaction of home's `holds.0` (O(n) per snapshot)
The trigger (spec/sync-compaction.md §1) writes a snapshot once the bodies it drops cost twice a snapshot. Each body counts about 3.1 KB. The snapshot counts about 7 KB plus 17 B per thing. So a snapshot comes about every 4.5 + n/90 makes. Its cost per make is bounded as n grows, but has a large constant. At 2,000 held, 30 makes stream 6 MB of stored bytes, and 5.2 MB of that is one snapshot's cover judgment.
- **Cover judgment of the old snapshot by the new one** (`covered_join` → `covered_body` → `held_part_at`, about +1,100 samples plus the stream): the body is judged in groups of `room`, the two roots' bytes (about 1.5 KB of body at 2,000). Each group streams the new snapshot's root, its tables and its page again: 118 groups at 2,000, about 34 KB each. The fix is to decode the root and tables once per judgment.
- **Freed links and tree refs** (`freed::settle` +700, `tree_refs::settle` +640, none at 200, where the snapshot's pages are inline rows): every page of the dropped snapshot and of the new one is walked.
- **Weighing and writing** (`Engine::compactions` +360): `snapshot_cost` encodes the whole state; the writer walks it for sources, facts and the encoding.
- A lever for the whole group is a snapshot that reuses the unchanged pages of the last one, by link. This needs spec changes: spec/crdt.md §8 Blobs reuses pages per delta only, as spec/sync-store.md §1 Chunk reuse does for chunks. Then cover judgments, freed links and tree refs could skip any page both snapshots link. Re-encoding would still be O(n) unless the writer also keeps which elements each page holds. A page's bytes name sources by `Src` index, so a page can only be reused while the source tables stay the same.

## Smaller
- Debug whole checks: `checked_changed` adds +510 samples.

## Tests run by hand or disabled
- osis `commits::changes_on_as_many_things` mints 2,000 things (by hand). Its per-thing counts jump by size. Guessed cause: which minting commit passes home's compaction trigger depends on the size. The commit itself is linear at any size: `commits::one_commit_on_n_things_costs_linear_work`.
- osis-kit `layout::a_scroll_costs_the_same_at_any_length` mints 1,100 things in its setup, which goes past the gate's hang limit under load, so it is disabled (`#[ignore]`). Replay: `cargo test -p osis-kit --test it -- --ignored --exact layout::a_scroll_costs_the_same_at_any_length`.

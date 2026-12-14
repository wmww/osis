# Minting with many things held: work per make grows with them
> Summary: Minting one more thing costs about 1.9x the CPU at 2,000 things held as at 200, all of it compaction of the account's `holds.0` (O(n) per snapshot, a snapshot every about 4.5 + n/90 makes): freed links and tree refs walk every page of both snapshots, the old snapshot's cover judgment decodes each page of the new one once per small group, and the writer weighs and encodes the whole state.
> Priority: normal
> Tags: engine, sync, performance, tests

Measured with a by-hand probe (n things minted with home as admin, then 200 more) under `tools/cpuprof`, the 200 makes less a run without them, at n = 200 and 2,000, the eight runs side by side. The 200 makes add about 3,000 samples at 200 and 5,560 at 2,000. Each test that `minting::*` counts for a single make is flat. The growth is in work that falls on some makes and not others.

## Compaction of home's `holds.0` (O(n) per snapshot)
The trigger (spec/sync-compaction.md §1) writes a snapshot once the bodies it drops cost twice a snapshot. Each body counts about 3.1 KB. The snapshot counts about 7 KB plus 17 B per thing. So a snapshot comes about every 4.5 + n/90 makes. Its cost per make is bounded as n grows, but has a large constant. Samples per 200 makes at 2,000 held (at 200 held: under 300 in all):
- **Freed links and tree refs** (`freed::settle` 730, `tree_refs::settle` 720, none at 200, where the snapshot's pages are inline rows): every page of the dropped snapshot and of the new one is walked.
- **Cover judgment of the old snapshot by the new one** (`covered_join` 950): the old snapshot is judged in groups of `room`, the two roots' bytes (about 1.5 KB at 2,000). The new snapshot's root and tables are decoded once per judgment (`apply::PartAt`), but each group decodes the new snapshot's pages holding its positions, and a page holds the positions of several groups, so each page is decoded several times. Direction: groups cut at the snapshot's pages, or the last page decoded kept across groups.
- **Weighing and writing** (`Engine::compactions` 360): `snapshot_cost` encodes the whole state; the writer walks it for sources, facts and the encoding.
- A lever for the whole group is a snapshot that reuses the unchanged pages of the last one, by link. This needs spec changes: spec/crdt.md §8 Blobs reuses pages per delta only, as spec/sync-store.md §1 Chunk reuse does for chunks. Then cover judgments, freed links and tree refs could skip any page both snapshots link. Re-encoding would still be O(n) unless the writer also keeps which elements each page holds. A page's bytes name sources by `Src` index, so a page can only be reused while the source tables stay the same.

## Smaller
- Debug whole checks: `checked_changed` adds +510 samples.

## Tests run by hand or disabled
- osis `commits::changes_on_as_many_things` mints 2,000 things (by hand). Its per-thing counts jump by size. Guessed cause: which minting commit passes home's compaction trigger depends on the size. The commit itself is linear at any size: `commits::one_commit_on_n_things_costs_linear_work`.
- osis-kit `layout::a_scroll_costs_the_same_at_any_length` mints 1,100 things in its setup, which goes past the gate's hang limit under load, so it is disabled (`#[ignore]`). Replay: `cargo test -p osis-kit --test it -- --ignored --exact layout::a_scroll_costs_the_same_at_any_length`.

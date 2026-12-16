# Minting costs more the more things are held
> Summary: With 2,000 things held a new one costs about twice the CPU of one with 200, all of it from compacting the account's `holds.0`, whose snapshots are whole.
> Priority: normal
> Tags: engine, sync, performance, tests

Cause checked by profile. A single make is flat (`minting::*`), and a snapshot of `holds.0` comes every few makes:
- **Freed links and tree refs** (`freed::settle`, `tree_refs::settle`) walk every page of the old snapshot and of the new.
- **Judging the new one to cover the old** (`covered_join`) goes in small groups, each decoding again the new snapshot's pages it needs. Direction: cut the groups at pages, or keep the last page decoded.
- **Weighing and writing** encode the whole state.

The lever for all three: a snapshot that links the unchanged pages of the last one. That is a spec change (spec/crdt.md §8 reuses pages for deltas only), and a page can be reused only while the source tables it names stay the same.

Tests off or by hand: osis-kit `layout::a_scroll_costs_the_same_at_any_length` (mints 1,100 things, past the gate's limit under load); osis `commits::changes_on_as_many_things`.

Not checked since 41232d753f.

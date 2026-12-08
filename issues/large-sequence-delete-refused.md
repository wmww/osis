# A delete or move past MAX_DELTA_BARE elements is refused
> Summary: spec/crdt.md §5.7 refuses whole a delete or move whose delta would hold more than `MAX_DELTA_BARE` (2^18) content-less elements (a move counts written positions, so a scattered range reaches it sooner), and the overview promises a write is never split. An app must not be asked to split it (notes/principles.md, No edge cases pushed to apps or tools): either osis accepts any length (paging content-less runs in one delta, or one commit carrying pages) or this stays an accepted edge case. `replace` and `remove_aspect` already clear any length with one reset.
> Priority: low
> Tags: crdt, engine

- Writer check: `core/crdt/src/seq_ops.rs` (long `Delete`, `DeleteDots`, `Move`); bound on encode in `wire.rs`; test in core/crdt for the writer refusing one past the bound.
- Spec text to change if lifted: spec/crdt.md §3.3 rule 7 and §5.7, spec/wire.md `MAX_DELTA_BARE`, the compaction sweep (spec/sync-compaction.md, which already writes as many commits as the bound needs).

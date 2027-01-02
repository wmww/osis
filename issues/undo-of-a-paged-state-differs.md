# An undo of a state in pages gives a delta where the whole join gives none
> Summary: One seed of the paged-history property: an undo worked out from the state before at the undone positions alone writes something, and worked out from the whole state before it writes nothing.
> Priority: normal
> Tags: engine, crdt

Replay: `OSIS_PAGED_START=300435615964 OSIS_PAGED_SEEDS=1 cargo test -p osis-engine --test it -- --ignored any_history_is_the_same_in_pages_large`

A debug check in core/engine/src/undo/mod.rs fails: `the undo from the state before at its positions differs from the whole join's`, `left` (at its positions) a delta, `right` (whole) none. The whole one is the reference, so a release build would write an undo that should write nothing.

Untraced. Not run without pages. It is the kind of fault notes/engine-paged-design.md is about.

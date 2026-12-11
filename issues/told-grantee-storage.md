# A told grantee does not return to a fresh world's storage
> Summary: osis-sync's releasing-everything tests fail once the grantee is told by a locator: three `bp/` rows (96-221 B, on things a fresh node also holds) stay that a fresh node lacks, a thing with derived epochs leaving keeps a store entry under its unit, and a retained copy erased leaves its thing's record and commits held with nothing rooted needing them.
> Priority: normal
> Tags: sync, engine, tests

Ignored, each failing at `as_fresh` (run at 237627b057):
- `growth::granted_and_redeemed_things_return_storage_to_a_fresh_worlds`, `growth::releasing_a_purged_thing_returns_storage_to_a_fresh_worlds`, `growth::releasing_a_disputed_thing_returns_storage_to_a_fresh_worlds`: "rows a fresh node lacks (0 naming a thing it has no row of, 3 others)", each an `engine bp/c:...` row of 96, 206 and 221 bytes naming a thing the fresh node holds; `why kept` names nothing.
- `growth::a_thing_leaving_goes_while_its_mint_admins_unit_stays` (growth.rs:1160, run at d83f99a628): "rows naming U at node 1": one sync store `w/` row under U; `why_kept`: "[no record, 1 commits on it]: nothing of it is held". The engine holds nothing of U (`needed::holds_any` false: the commit keeps its header, its part on U not held), so the needed table has nothing to judge and widening its keys would not help: the row is sync's, an entry of a body no longer held that its store keeps (spec/history.md §12 A released thing: its entries are forgotten as a body no longer held).
- `growth::releasing_a_retained_copy_returns_storage_to_a_fresh_worlds`: "retained: the other: rows by family", the erased copy's thing kept whole (its record, three commits and their `c/`, `bp/` rows) with the same `why_kept`: a missed note.

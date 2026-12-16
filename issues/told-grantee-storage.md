# Rows stay after a node releases everything
> Summary: After a node releases everything, osis-sync's storage tests still find a few rows that a fresh node lacks, where the node was told of a grant by a locator, held a thing with derived epochs, or erased a retained copy.
> Priority: normal
> Tags: sync, engine, tests

Five tests are ignored on this issue, all in osis-sync `growth::`.
- `granted_and_redeemed_things_return_storage_to_a_fresh_worlds`, `releasing_a_purged_thing_returns_storage_to_a_fresh_worlds`: `bp/` rows too many (three at the minting node after one round). Cause checked: the node took a blob of its own node thing's minting from a peer's entry that no longer exists. `Engine::unnamed_blob` keeps the row while the commit is held, and the carrier stands because the node's own entries name other blobs of that commit. Direction: an unnamed blob that no source shows leaves no row, and a carrier counts only entries taken from peers.
- `a_thing_leaving_goes_while_its_mint_admins_unit_stays`: one entry left in sync's store under a unit of which the engine holds nothing. The row is sync's to forget (spec/history.md §12).
- `releasing_a_forked_thing_returns_storage_to_a_fresh_worlds`, `releasing_a_retained_copy_returns_storage_to_a_fresh_worlds`: stop earlier, at a `ForkFound` and a `LostAccess` notification the test does not expect. Not traced whether those are right. The second last failed with the erased copy's thing still held whole.

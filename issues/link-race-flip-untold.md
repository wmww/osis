# A flipped single-use race reaches neither redeemer by sync alone
> Summary: When the sharer's finalization flips a single-use link race, the winner (which lost by its own view) no longer dials the sharer, and the loser is never served the finalization: neither learns the outcome without outside help.
> Priority: normal
> Tags: sync

Staged in osis-sync: `links::race_flipped` (node 2 redeems first, cut off; node 1 later, reaching node 0, then loses by its view; node 0 finalizes holding node 1's join alone).

- **The winner**: node 1, having lost its role on K by its view, dropped node 0's dial hint with it (spec/permissions.md §7 First contact: the peers stay hints while the account holds a role on the target), and node 0 holds no address of it. The test reconnects them by discovery (`World::discover`); with that, node 1 takes the finalization, fetches what it dropped and reads K (`a_single_use_race_flipped_by_the_finalization_reads_again_spec_permissions_7`). Without it nothing brings them together. Cause checked (the test fails without the discovery: no connection, node 1 never holds the finalization).
- **The loser**: node 2 never holds the finalization and keeps its role on K, and K's old secrets, for good (`..._reaches_its_loser_spec_permissions_7`, ignored: `links.rs` "node 2: {... account of n2: Read ...}"). Guessed cause, from `World::view`: node 0 rotated K for L's departure (node 1's redemption) before finalizing, not boxing node 2 (unknown to it then); node 2's member there is ended at that rotation and served up to it (spec/sync-opens.md §6), and the finalization, carrying no rotation (L already left), is logged after it. Node 2 holds the rotation, not the finalization, and has no open member of K's unit.
- The spec's question: how a party a frontier drops learns of it when the dropping write is no rotation and comes after the rotation that ended its open.

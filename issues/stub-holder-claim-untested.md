# A stub's role through a holder is never found
> Summary: A node following X as a stub (X's record held, no secret of X) never reads X through a holder R it reads, though spec/sync-set.md §2 Stubs and spec/sync-opens.md §4 Admissible have it test R's claim at X's head; the same role is found when X is wanted instead (its record not held).
> Priority: normal
> Tags: sync, tests

**Seen**: osis-sync `stubs::a_role_given_later_through_a_held_holder_opens_a_stub` (known failure). U strongs X and grants X sync, so node 1, reading U by a locator, follows X as a stub; it reads R, told; X grants R read. Node 1 never reads X. It fails the same with X's grant to R written before node 1 arrives. Node 1 holds X's minting commit only (X minted with a key, so a sharing point there).

**Works**: `stubs::a_holder_named_only_by_the_roster_not_held_opens_it`, where X is wanted (nothing covers it for node 1) and is found within R's open.

**Cause** not traced. Suspect: claims are tested (`Engine::claimants`, `unread_claim_keys`) only on sharing points node 1 follows with credentials of its own (`Opens::admissible` reads `changed.at`), and a stub followed within U's open is none; or X's head is never asked of node 0.

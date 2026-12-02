# Readers keep every role commit they take, whoever signed it
> Summary: Entries of role commits giving nothing held are charged to their bringer at stores and readers, and a store forgets such a commit once it keeps no entry of it; a reader keeps every held role commit (a side it may take in a dispute), so a holder of a key grant on T can grow T's readers' engines with role commits no pass applies. The re-charge on a flip to giving nothing is untested.
> Priority: low
> Tags: security, engine, sync, tests

Built: `Meta::gives` (a part valid, or a grant write the walk applies or holds in question); `Opening::Held { gave }` reads it, so such an entry is charged (spec/sync-ids.md §5 Peer budget); `Engine::release_entry` forgets another's non-giving role commit once no entry names it, asked by sync only where no read sync ID carries it (`store::follow::release`). Test: osis-sync `inbox::invalid_role_entries_fill_only_their_bringers_budget_at_a_store_spec_sync_ids_5`.

Left:
- A reader holds a role commit whatever its validity: `Unapplied` in the walk does not mean no side takes it (sharing `disputes_listed_told_and_chosen_spec_permissions_5_1`: the side not chosen is `Unapplied`). A role commit by an actor or key that holds no admin path on any side (a key granted read signing as T) gives nothing on every side, but nothing tells it apart yet; its store entries are charged, its engine rows stay.
- A held role commit flipping to giving nothing (`Engine::gives_feed`) charges its uncharged unvouched entries to their bringers (`Store::charge_unvouched`): no test reaches it (a store's entries of a removed writer's commits are stamped, and stay vouched).

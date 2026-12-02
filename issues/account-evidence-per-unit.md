# What an account's nodes add to every unit
> Summary: Copies of certificates are cut per unit (spec/permissions.md §4 Copies; notes/certificates.md The cut). Left: a held copy holding more than S's cut stays (storage and exposure); `Contents` paging is unbuilt, so a rotation of about 6,000 holders passes `MAX_BLOB`; a removal's box records add about 526 B a node to every unit; the engine is not checked against held-model `copy_cut` and `box_cut`'s sync-only world; a stub holder fetches a holder's rotation commits whole.
> Priority: normal
> Tags: engine, perm, keys, performance

A face of issues/roster-shown-past-promise.md.

Counting: engine `scale::evidence_per_unit_spec_permissions_4`, `scale::an_accounts_key_record_per_unit_*` (by hand `an_accounts_key_record_table`), osis-sync `growth::a_holders_key_record_crosses_the_wire_once_*` (by hand); figures in notes/thing-cost.md (Accounts at n and 10n nodes). Pairing adds nothing per unit; every unit carries the same cuts, so they dedup to one blob each whatever the count of units.

## Copies holding more than S's cut
Such a held blob is no log of the body (`body_held_by` takes exactly the cut) but stays in the required set (`unnamed_copy` in core/sync/src/read/judge.rs drops only copies disjoint from the cut). Judging "other parts than S's cut" outside (spec/sync-judgement.md §2) unlogged a node's own fresh copy: S's body (`bodies_for`) names only parts held as bodies, so a copy opened with a part parked or waiting reads as more than the cut (holding tests `removing_the_only_path_parks_its_entries_*`, `the_last_reader_lowered_to_sync_keeps_the_store_for_a_later_reader_*`, `an_ended_way_found_keyless_drops_its_copy_*` failed so). The judgement wants the cut as named (parts named, held or not) compared against the blob's parts. Cost: storage at every source of S, and exposure: a part once in S's cut stays readable to S's later readers, against "nothing is in it for having been in it" (spec/permissions.md §4).

## Box records
After a removal each unit carries the removal's rotation cut to `keys.0`, about 130 B per box record, four roles a node: 526 B a node. They serve Foreign alone (spec/crypto.md §4 Box records). Lever: one record per holder per rotation, a quarter of the bytes.

## Other gaps
- **`Contents` paging** (spec/wire.md §4 Pieces): a section's `[Part*]` is not paged.
- **Models**: the engine against held-model `copy_cut`'s hand worlds and `box_cut`'s sync-only world: not ported.
- **A stub holder's own rotation pieces**: it fetches a holder's rotation commits whole (spec/sync-store.md §6 Role entries); picking out its piece needs a way to name a holder's piece to it alone.

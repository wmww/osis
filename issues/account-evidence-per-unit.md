# What an account's nodes add to every unit
> Summary: Copies of certificates are excerpted per unit (spec/sync-judgement.md §2 Copies; notes/certificates.md The excerpt). Left: a held copy holding more than S's excerpt stays (storage and exposure); a rotation boxing thousands of holders is unchecked against `MAX_BLOB`; a removal's box records add about 526 B a node to every unit; the engine is not checked against held-model `copy_cut`'s hand worlds.
> Priority: normal
> Tags: engine, perm, keys, performance

A face of issues/roster-shown-past-promise.md.

Counting: engine `scale::evidence_per_unit`, `scale::an_accounts_key_record_per_unit` (by hand `an_accounts_key_record_table`), osis-sync `growth::a_holders_key_record_crosses_the_wire_once` (by hand); figures in notes/thing-cost.md (Accounts at n and 10n nodes). Pairing adds nothing per unit; every unit carries the same excerpts, so they dedup to one blob each whatever the count of units.

## Copies holding more than S's excerpt
Such a held blob is no log of the body (`body_held_by` takes exactly the excerpt) but stays in the required set (`unnamed_copy` in core/sync/src/read/judge.rs drops only copies disjoint from the excerpt). Judging "other parts than S's excerpt" outside (spec/sync-judgement.md §3) unlogged a node's own fresh copy: S's body (`bodies_for`) names only parts held as bodies, so a copy opened with a part parked or waiting reads as more than the excerpt (holding tests `removing_the_only_path_parks_its_entries`, `the_last_reader_lowered_to_sync_keeps_the_store_for_a_later_reader`, `an_ended_way_found_keyless_drops_its_copy` failed so). The judgement wants the excerpt as named (parts named, held or not) compared against the blob's parts. Cost: storage at every source of S, and exposure: a part once in S's excerpt stays readable to S's later readers, against "nothing is in it for having been in it" (spec/sync-judgement.md §2 Evidence of a unit).

## Box records
After a removal each unit carries the removal's rotation excerpted to `keys.0`, about 130 B per box record, four roles a node: 526 B a node. They serve Foreign alone (spec/validity.md §5.5 Box records). Lever: one record per holder per rotation, a quarter of the bytes.

## Other gaps
- **Large rotations**: a rotation's `secrets.0` is one delta, which pages as any (spec/crdt.md §8); no test checks one boxing thousands of holders fits `MAX_BLOB`.
- **Models**: the engine against held-model `copy_cut`'s hand worlds: not ported.

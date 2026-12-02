# A removal by an author new to the reader pends
> Summary: Spec gap. A removed reader's `until` (spec/sync-opens.md §6) covers its removal's rotation, not that rotation's certificate blobs. A reader serving it can log those blobs after the rotation, so the removed reader never gets them. Here: node 2's record, so `MissingChain(node 2)` forever.
> Priority: normal
> Tags: sync, spec

osis-sync `holding::a_reader_judges_its_removal_by_a_signer_new_to_it_spec_crypto_5` (ignored) fails at holding.rs:1175 `nothing pends at Alice: [(<removal>, MissingChain(node 2)), (<node 2's minting copy>, MissingChain(node 2))]`.

Cause (checked by probe):
- Alice lacks node 2's creation record (`knows` false). She holds the grant on Bob's account to node 2. The removal waits in `examine`'s `header_wait`: the signer's record is missing.
- Node 2's record is in T0's certificate records at nodes 1 and 2, ranked at sync epoch 2, which Alice holds. Rank and evidence are right. Node 2 logs record blob {node 1, Bob, T0, node 2} at position 62, before its rotation entries (66, 73).
- Alice's only link is to node 1. Node 1 ends her member with `until` 93: the last first-logged entry of the rotation (`member_until`, `rotations_superseding`).
- Node 1 logs that record blob first at 96, past `until`. Before node 1 holds the removal, node 2's record is not among its certificate records. So the blob ties with node 1's own 3-record blob on what it carries for S, and loses on "fewer others" (spec/permissions.md §4 Logging certificates). Node 1 fetches it only once the rotation is applied, so it lands after the rotation in node 1's log.
- Not traced: why the same setup passes with Alice partitioned during the removal (with or without K's later removal, as in `a_reader_away_judges_its_removal_past_a_later_rotation_spec_crypto_5`).

The spec is inconsistent. sync-opens §6 says "a removed holder ... is served its removal's rotation and the certificate blobs it needs". Its `until` covers only the rotation entries and the step's needs. Nothing makes a reader log a rotation's certificate blobs before the rotation (sync-judgement §3 Own store orders by commit `ts` only, and the record-blob winner depends on evidence the node gets from the rotation itself).

Candidate rules (not chosen):
- Own store logs a commit giving epochs only after the certificate blobs its evidence needs at its rank (evidence before the commit, as wire.md has a receiver ingest it). The rotation's position then bounds them.
- `until` also covers the certificate blobs ranked at an epoch the member's step holds. It must move when one is logged later, and it serves whatever lies between.

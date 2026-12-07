# A holder left out of a thing waits for a writer to meet one of its nodes
> Summary: A holder left out of thing A is re-sealed by any holder of A that learns its next keyset (by reading M, or from a Stranded message of M's node, which goes to every holder it meets); M's nodes, holding no current epoch of A, cannot log the keyset under A, so M stays out until some holder of A and a node of M connect.
> Priority: normal
> Tags: keys, sync

A face of issues/diverged-while-held.md and issues/waits-on-a-designated-node.md.

- Checked by reading (spec/keys.md §12 Reported, Holders; spec/sync-status.md §4 Stranded): a removal carrying M's rotation reaches A's writers through A's log, since M's readers log M's new keyset there (sync `grants::a_removal_from_a_reader_reaches_the_writer_with_its_new_keyset`, `a_self_removal_from_a_reader_reaches_the_writer_as_its_new_keyset`). A writer not reading M never learns a departure inside M but as M's keyset, so it never leaves M out for one. The gap needs a writer that learned the departure apart from M's keyset (it read M) and stopped reading M before M rotated: core/test/tla/rotation Depth0 `D0_gone_live2`, `D0_order_live` (they fail `CurrentOpens` with `Notice = FALSE`; their `Notice` stands for the Stranded message, which reaches a writer only once the two connect).
- Allowed by spec/keys.md §12 Left out (M is left out until M rotates; then A re-seals it), but the wait has no bound when the writer and M's nodes meet only through stores.
- Built: any reader of A re-seals M (spec/keys.md §4 Reader boxes, §14) and takes M's Stranded message. Left (issues/waits-on-a-designated-node.md, Left-out holder): a holder of A's head that will not re-seal M relaying the report under A, so readers that never meet M's node learn the keyset. M's nodes cannot log under A themselves: the head's deposit key moved past them.

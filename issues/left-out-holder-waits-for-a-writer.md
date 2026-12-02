# A holder left out of a thing waits for a writer to meet one of its nodes
> Summary: A writer that leaves holder M out of thing A (it knows a departure from M that M's keyset does not cover, and may not rotate M) learns M's next keyset only by reading M or from a Stranded message of M's node; if it stops reading M first, M's nodes, holding no current epoch of A, cannot log the keyset under A, and M stays out of A until a writer of A and a node of M connect.
> Priority: normal
> Tags: keys, sync

A face of issues/diverged-while-held.md and issues/waits-on-a-designated-node.md.

- Checked by reading (spec/crypto.md §4 Reported, Holders; spec/permissions.md §4 Stranded): a removal carrying M's rotation reaches A's writers through A's log, since M's readers log M's new keyset there (sync `grants::a_removal_from_a_reader_reaches_the_writer_with_its_new_keyset_spec_permissions_3`, `a_self_removal_from_a_reader_reaches_the_writer_as_its_new_keyset_spec_permissions_3`). A writer not reading M never learns a departure inside M but as M's keyset, so it never leaves M out for one. The gap needs a writer that learned the departure apart from M's keyset (it read M) and stopped reading M before M rotated: core/test/tla/rotation Depth0 `D0_gone_live2`, `D0_order_live` (they fail `CurrentOpens` with `Notice = FALSE`; their `Notice` stands for the Stranded message, which reaches a writer only once the two connect).
- Allowed by spec/permissions.md §3 Left out (a holder left out reads nothing under that epoch until a node that may rotate re-seals it), but the wait has no bound when the writer and M's nodes meet only through stores.
- Candidate: M's nodes log M's current keyset under A wrapped under the newest epoch of A they hold (as a rotation commit is wrapped under the epoch it supersedes, spec/crypto.md §5), so A's writers read it from stores; the keyset is public, and the removed party it reaches learns nothing it could use.

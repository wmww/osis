# A removed member's serving end walks the thing's whole certificate history
> Summary: `member_until` (how long a removed member is still served, spec/sync-opens.md §6) looks up every certificate copy whose certificate epoch is at or before the member's epoch, once per change for each ended member, so its work grows with the thing's whole history rather than with what changed.
> Priority: low
> Tags: sync, performance

A face of issues/work-grows-past-change.md.

Measured by count: 27 lookups in the small reproducer world of 45314ea127; before the certificate-blob clause it read rotations only. Keep the covered set incrementally (a member's end moves only when a covered blob is logged) instead of recomputing it. The certificate-copy half of `certificate_blobs_at` is also untested.

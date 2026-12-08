# A record a record blob gave goes with a waiting creation part
> Summary: `atomic::forget_created` drops thing T's record whenever T's `created.0` part waits again, even when a record blob also brought it; the record row keeps no source, so a node that learned it from a blob first reads unlike one that took the rotation first.
> Priority: normal
> Tags: engine, tests

A record from a record blob is held once learned (spec/commits.md §4 Records); a record from a `created.0` part only while that part is held. `forget_created` (called from `wait_again`) cannot tell them apart: `records::CREATED` holds the record alone. Order where it differs: the record blob (something awaiting T), then the minting, then the rotation making the minting's epoch wait: the record goes and what needs it pends until a carrier brings the blob again; with the rotation first, the blob's record stays.

Untested: no order test delivers record blobs beside the minting. Ways to weigh: keep a record's source with its row (blob, or the parts giving it), or keep a loose copy of every blob record learned.

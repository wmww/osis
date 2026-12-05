# A freed link copied from another thing frees that thing's blob here
> Summary: Freed links (spec/sync-compaction.md §1) told a thing's own pieces from another's by the prefix commitments under the thing blind; with per-blob delete keys gone the only check is that the blob opens under the link's key, which a link copied verbatim from another thing passes, so a writer of t1 setting a value to t2's link makes a node drop t2's piece when t1's body drops.
> Priority: normal
> Tags: engine, spec, security

- Failing (checked, by run): osis-engine `retention::freed::tests::a_link_copied_from_another_thing_frees_nothing_spec_crypto_7` (freed.rs:617, "nothing of t2 freed under t1") and `lost_access_keeps_another_things_piece_it_linked_spec_crypto_7`; ignored with this issue.
- Deletes at stores are unaffected (a Delete removes the entry under t1's unit only, by t1's writers); the loss is local bytes of a piece t2's readers still link, fetched again where present.
- Candidate: judge a freed link against the held sources of every thing whose units hold an entry of the blob, or bind a link to its thing without a per-blob key (the old thing blind, kept as a link-level tag no store checks).

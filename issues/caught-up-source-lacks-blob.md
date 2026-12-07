# A node says its source caught up while the source lacks a blob
> Summary: `streams::caught_up_matches_what_each_side_holds_plain` fails on about half its seeds since convergence piece 2's streams half (1bd0a91cfc): a side reports its source caught up, yet the source lacks a blob the side holds.
> Priority: normal
> Tags: sync, tests

- Seen at the snapshot piece 2 review's gate, failing on its base f7aff96afb too: 55 of 100 seeds from 675043171705, e.g. `OSIS_CAUGHT_START=675043171717 OSIS_CAUGHT_SEEDS=1` (`a says its source caught up, yet the source lacks [BlobId(..)]`).
- Not investigated; the streams half is under review (`davit-conv-rows-review`).

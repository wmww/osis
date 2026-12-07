# A late grant round judges two bodies more since readable ends
> Summary: osis-sync `growth::a_declined_grant_returns_storage_to_a_fresh_worlds` fails at growth.rs:889 ("read's judgements per round grow"): with readable ends every round judges 6 bodies more (the removal's readable end, flat), and on most salts one late round (round 10 at 10 rounds; rounds 10 and 15 at 16) judges 2 more, so the last three rounds sum 2 above rounds 2-4. Not growth per round; cause not traced.
> Priority: normal
> Tags: sync, tests

- **Seen** (checked, by run): per round `read: judged` without readable ends `[138, 144, 116, 146, 144, 116, 146, 144, 116, 146]`, with them `[144, 150, 122, 152, 150, 122, 152, 150, 122, 154]` (salt 0); `OSIS_SYNC_SALT` 1, 3, 4, 5 alike at round 10, 2 and 6 pass. At 16 rounds the extra 2 come at rounds 10 and 15 only.
- **Checked**: `Engine::readable_end` gives the same copy, once per round, in every round (the removal with its rotation: body under its rotation's superseded epoch, certificate epoch that of the grant). Round 10's extra judgements against round 7's: a certificate copy of a key commit of node 0's account on another thing under a unit the fixture made (judged once more), and two of round 10's own bodies judged once more.
- **Guessed**: a clock threshold (a keep bound or tombstone of an earlier round's entries) passing at that round, moving what a long-lived unit's bodies read; readable ends seal more blobs, which moves the rng draws and so where such a move lands.
- **Wanted**: the input that moves at round 10 (a probe of the due keys of the extra judgements); then either a fix or the test's window made to compare like rounds.

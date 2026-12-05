# A reader logs record blobs under a kept unit at a start that its session did not
> Summary: With kept units at readers built, a reader holding T's kept unit logs own record blobs (no commit) under it at its first start cut off from every peer, which the session that ended at quiet had not logged: `read::a_start_after_a_session_finds_nothing_owed_at_n_and_10n_spec_sync_judgement_3` fails.
> Priority: normal
> Tags: sync, tests

Failing (core/sync/tests/it/read.rs:2870): `node 0: bodies a start logged that the session did not: {(Unit { tid: .., kind: Kept }, BlobId(..)), ..}`; nodes 0 and 2 (readers of T, each holding T's kept unit found by node 1, a keeper) both log two such blobs per kept unit, `blob_commit` none.

Cause guessed, not traced: certificate record blobs under S (`read::cert_blobs_missing`) are logged only once S's first sync ended or a pass begun after they were followed did, "none connected: at once". In the session node 1's stamped entries carry them, so nothing is missing or the wait holds; at a start cut off from every peer the pass rule passes at once and the reader logs its own. Which of the two judgements is right for a kept unit at a reader (spec/sync-judgement.md §3 Own store) decides the fix.

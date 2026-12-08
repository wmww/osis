# A new reader's source fetches more from it once asks end
> Summary: `first::a_new_reader_logs_no_copy_of_what_its_source_holds` fails since the missing set's forgetting (spec/sync-judgement.md §4 Asked by ID): the minting node fetches from the reader 1 time at n members, 3 at 5n (blobs 2 and 3). Not a regression: before, it fetched nothing because it never converged; what is left is one blob more at 5n, untraced.
> Priority: normal
> Tags: sync, tests

Failing assertion: core/sync/tests/it/first.rs:130. The minting node (node 0) holds role commits from certificate copies with parts it never receives (`created.0`, `secrets.0`, `keys.0` on things it does not read), so it asks for them.

Traced (store entries of nodes 0 and 2 compared at quiet, with the Want gate in `read::judge` set back to `missing`):
- **Before**: node 0 sent 2 and 8 Wants, none answered, and fetched nothing. At quiet it held its old record blob under the root and under every member's unit, where the reader held the blob that replaced it. One stale entry per member: they did not converge.
- **Now**: the asks end after a pass, and node 0 fetches the reader's newer role entries under the root (2 blobs at both sizes, each fetched once per holding). Root and members then match. The fetched blobs are no copies of anything node 0 holds.
- **Left**: at 5n one more blob, under a kept unit that is not a member's (logged by both nodes at the end), and 3 Fetch frames instead of 1. Open: whether this grows with members or depends on timing. Open too: why unanswered Wants kept node 0 from ever taking the reader's entries (a convergence gap with asks by ID, issues/diverged-while-held.md).

The test's bound held before only because node 0 diverged. Fix: trace the leftover blob, then bound the test on what node 0 lacks, not on fetch counts that converging may need.

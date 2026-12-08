# A source keeps stale role entries while its Wants go unanswered
> Summary: In osis-sync `first` (a new reader syncing a closure), the minting node ends quiet holding its old record blob under the root and under every member's unit, where the reader holds the blob that replaced it. Seen while the minting node's Wants by ID go unanswered; with no Wants it fetches the reader's entries and they match. Cause untraced.
> Priority: normal
> Tags: sync, tests

Seen in core/sync/tests/it/first.rs (`a_new_reader_logs_no_copy_of_what_its_source_holds`'s worlds), by comparing the store entries of nodes 0 and 2 at quiet. Node 0 holds role commits from certificate copies with parts it never receives (`created.0`, `secrets.0`, `keys.0` on things it does not read) and asks for them by ID (spec/sync-judgement.md §4 Asked by ID); nobody answers. Node 0 then never takes the reader's newer role entries under the root (one stale entry per member too). With the Want gate in `read::judge` off, node 0 fetches them (2 blobs, once per holding) and the stores match.

So something about unanswered Wants keeps node 0 from judging or pulling the reader's newer entries: a convergence gap (issues/diverged-while-held.md). The test's bound (node 0 fetches no more at 5n than at n) passes only through it: once fixed, node 0 fetches the reader's winners, and the test must bound what node 0 lacks rather than fetch counts.

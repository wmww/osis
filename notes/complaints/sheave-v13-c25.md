# sheave-v13-c25
> Summary: a test-deletion job's per-test dispositions lived only in agent reports; the review dug them out of transcripts.

- sheave-c25-replays deleted 38 tests over 5 commits whose messages name none of them or what covers each; the mapping (hand test, named cover, oracle-only, gone) was only in the worker's and its four helpers' final reports, found by grepping session transcripts. Prevent: a commit deleting tests lists each with its fate (the replacing or covering test, or why none) in its message.

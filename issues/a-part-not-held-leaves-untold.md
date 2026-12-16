# A listed part that is not held leaves the listing untold
> Summary: A commit listener is not told when a part listed as not fetched leaves history, nor when the purged parts of a thing go with its destruction: an app keeps showing a row no read gives.
> Priority: low
> Tags: engine

Found by the listener of `check` at a node given a commit's parts apart (engine `history::node`, `listens`, which lets both by, naming this issue; take `bare` out to see them):
- The pair "commit of two parts + shorter history": a part not yet come read `NotFetched`, and once a shorter setting came it is listed no more.
- The pair "purge + destroyed": a purged value on a note read `Purged`, and once the note is destroyed it is listed no more.

Cause guessed, not traced: what leaves history is told from the history rows (`retention::leaving`), and a part not held may have none.

# A listed part that is not held leaves the listing untold
> Summary: A commit listener is not told when a part listed as not fetched leaves history, nor when the purged parts of a thing go with its destruction: an app keeps showing a row no read gives.
> Priority: low
> Tags: engine

Seen by the listener of `check` where a node gets a commit's parts apart (engine `history::node`, `listens` lets both by, naming this issue; take `bare` out to see them): a part not yet come, then a shorter history; a purged value on a note, then the note destroyed. Guess: what leaves history is told from the history rows (`retention::leaving`), and a part not held may have none.

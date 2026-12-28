# Parts counted missing that no node serves
> Summary: A node counts a part as missing from what headers and the copies in a unit name, though no node will ever serve it, and asks for it. In one fixture a source meanwhile never takes the reader's newer role entries, a convergence gap. Common cause guessed.
> Priority: normal
> Tags: sync, engine, tests

- **Stale role entries** (untraced, not looked at since creation records had entries of their own). In osis-sync `first` (`a_new_reader_logs_no_copy_of_what_its_source_holds`), node 0 ended holding older role entries than the reader, and asked in vain for parts of role commits it held only from copies. With the check for such asks in `read::judge` off, the stores agree. Once fixed, that test must bound what node 0 lacks, not what it fetches.
- **Wants at an idle reconnect**: a node keeping things in a blind store asks each peer for the same few role and minting commits, and nobody answers (`OSIS_SYNC_TRACE=1` on `idle::an_idle_reconnect_sends_reads_and_judges_the_same_at_10n`). Guess: bodies it thinks it must hold that are served only to another class.
- **An expiring write replaced and covered before anyone else held it** counts as missing at whoever gets its header, since no snapshot reaches an expiring delta. The ask ends after a pass; until then that node's snapshots reach nothing later of the same session. No test. A fix needs a cover that can vouch for an expiring delta it does not carry.

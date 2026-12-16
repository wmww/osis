# Parts counted missing that no holder serves
> Summary: A node counts a part as missing from what headers and certificate copies name, though no holder will ever serve it, and asks for it. In one fixture a source meanwhile never takes the reader's newer role entries, a convergence gap. Common cause guessed.
> Priority: normal
> Tags: sync, engine, tests, keys-rethink

- **Stale role entries** (untraced). In osis-sync `first` (`a_new_reader_logs_no_copy_of_what_its_source_holds`), node 0 ends holding old record blobs under the root and each member, where the reader holds newer ones. Node 0 asks in vain for parts of role commits it holds only from certificate copies. With the check for such asks in `read::judge` off, it fetches the newer entries and the stores agree. Once fixed, that test must bound what node 0 lacks, not what it fetches.
- **Wants at an idle reconnect**: a node keeping things in a blind store asks each peer for the same few role and minting commits, and nobody answers (`OSIS_SYNC_TRACE=1` on `idle::an_idle_reconnect_sends_reads_and_judges_the_same_at_10n`). Guess: bodies it thinks it must hold that are served only to another class.
- **An expiring write replaced and covered before anyone else held it** counts as missing at whoever gets its header, since no snapshot reaches an expiring delta. The ask ends after a pass. Until then that node's snapshots reach nothing later of the same session. Repro: `setting::covers_settle_over_mixed_lifetimes_and_skewed_clocks` with an assert that no replaced write is missing. A fix needs a cover that can vouch for an expiring delta it does not carry.

Not checked since cd770ea984.

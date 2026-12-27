# Parts counted missing that no node serves
> Summary: A node counts a part as missing from what headers and the copies in a unit name, though no node will ever serve it, and asks for it. In one fixture a source meanwhile never takes the reader's newer role entries, a convergence gap. Common cause guessed.
> Priority: normal
> Tags: sync, engine, tests

- **Stale role entries** (untraced). In osis-sync `first` (`a_new_reader_logs_no_copy_of_what_its_source_holds`), node 0 ended holding older role entries under the root thing and each of the others than the reader (seen before each creation record had its own entry; not looked at since). Node 0 asks in vain for parts of role commits it holds only from copies. With the check for such asks in `read::judge` off, it fetches the newer entries and the stores agree. Once fixed, that test must bound what node 0 lacks, not what it fetches.
- **A blind store without a rotation's pages.** osis-sync `permissions::repro_the_pages_of_spent_keys_leave_every_node`, ignored: it turns on the seed, at five of six values of `OSIS_SYNC_SALT` (0 to 5) before creation records had an entry each. Cause not traced. Three failures: node 2, keeping M in a blind store, has M's rotation by the permissions unit's copy alone, not the kept unit's blob nor its pages (`[31, 7, 0] of 31`), and counts 34 commits' parts missing; or it keeps the pages once the key is spent; or node 0, which minted M, is told it is stranded on M.
- **Wants at an idle reconnect**: a node keeping things in a blind store asks each peer for the same few role and minting commits, and nobody answers (`OSIS_SYNC_TRACE=1` on `idle::an_idle_reconnect_sends_reads_and_judges_the_same_at_10n`). Guess: bodies it thinks it must hold that are served only to another class.
- **An expiring write replaced and covered before anyone else held it** counts as missing at whoever gets its header, since no snapshot reaches an expiring delta. The ask ends after a pass. Until then that node's snapshots reach nothing later of the same session. No test shows it. A fix needs a cover that can vouch for an expiring delta it does not carry.

Not checked since permissions units were built.

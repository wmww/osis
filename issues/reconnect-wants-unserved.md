# Each reconnect Wants bodies no peer serves
> Summary: in `history::shared(n)` node 1 (keeping the things unread) sends Want for the same few commits (Cf6fcc5, Ca69243, Ce82752, C69ff62, Ca6e160 at the default seed: the accounts' and profiles' role and minting commits) on every connection, each answered with no entry by every peer. A fixed count, so `idle::an_idle_reconnect_*` stays within its byte slack, but bytes and work spent at every reconnect for nothing.
> Priority: low
> Tags: sync, performance

Seen with `OSIS_SYNC_TRACE=1` on `idle::an_idle_reconnect_sends_reads_and_judges_the_same_at_10n_spec_sync_streams_4`: about 120 Wants over the test, each Wanted `entry: None`, node 0 (the writer) answering none since the fixture's setup. Guessed, not traced: bodies node 1 judges must-hold that no source serves it (a stub's unit served role entries alone, or a unit not shared between the two), or one side naming a unit at a class the other does not serve it by.

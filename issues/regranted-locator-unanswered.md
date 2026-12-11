# A node granted again may fail to redeem a locator
> Summary: At full breadth (`OSIS_FULL=1`) world seed 56 fails at `driver::play`: `node 1 granted Write on .. fails to redeem node 0's locator: Err(Network("link: no holder answered"))`, node 1 having been removed from the thing before. Not shrunk, untraced.
> Priority: normal
> Tags: sync, osis

Replay: `OSIS_WORLD_START=56 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (shrink with `OSIS_WORLD_SHRINK=1`, a heavy hold).

Two causes of this face are fixed (each with a focused test): a take sends HeadMoved for each P moved past the record's `acked_pos` (`sync::a_reader_removed_and_granted_again_redeems_a_locator`), and a peer's close crossing this side's unanswered statement of an open made on the peer's Hit closes nothing here, so a close and a reopen crossing no longer echo each other until both ends are closed (`opens::a_peer_close_crossing_this_sides_open_statement_closes_nothing`). Look first for another notice that reaches only connections up at an event (issues/claimants-moved-while-away.md is one).

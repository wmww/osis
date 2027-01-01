# A false copy of another shape dates a write two ways
> Summary: Where history is kept, a snapshot's false copy that gives an expiring write another shape (a text for a list) makes the held writes and the state's deaths disagree on when the write was replaced.
> Priority: normal
> Tags: engine, security

Debug builds fail in `check_rows` (retention/leaving.rs): `dated from the held writes` gives a time, `the state's deaths` none. It happens with and without pages. Replay: osis-engine `history::hostile::repro_a_false_copy_of_another_shape_dates_a_write`.

Untraced: which of the two is right, and so whether a release build lets go of the write's body early or keeps it past its time. Look first at how `Held` and `Killed::note` take two contents of one dot where one is a register (spec/crdt.md §4.1, §7). What ends false copies altogether ends this too (issues/false-copies-loop-covers.md).

The stories of `history::paged::any_history_is_the_same_in_pages_large` hold no false copy where history is kept until this is solved.

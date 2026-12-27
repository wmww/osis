# A reader who grafts makes a read settle in more rounds than its bound
> Summary: osis-sync's `bent::one_bend_plain` seed 70 (part `Reader`, `Signs(Grafts)`) panics at `Read::settle_on`: 8 rounds, past its bound of 7. Only the full run (`OSIS_FULL=1`) plays it.
> Priority: normal
> Tags: sync, tests

Replay: `OSIS_SYNC_START=70 OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact bent::one_bend_plain`. It fails each time, and no fork is in it. The last rounds each move one body of the same thing unit. Untraced: whether the bound is too low for a chain of bodies that wake each other, or a judgement goes round.

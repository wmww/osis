# What a lost answer or a restored store still breaks in opens
> Summary: What a peer holds of our statements is owed again when its answer is lost (built and modelled, spec/sync-opens.md §3). Left: tests of a filter lost by a crash, wanted things that a restored record forgets, and a link redeem that timed out untraced.
> Priority: normal
> Tags: sync, tests

- **A filter's tests are the connection's alone** (read, not replayed). A crash between storing the peer's new filter and answering its hits loses those tests, and the acknowledged position may already be past them. Direction: lower the position below them in the write that stores the filter, and raise it once all are tested.
- **A Wants moves no record position** (read). A record restored from before one resumes as if nothing happened. Then a peer keeps asks the asker forgot, or the asker waits for one its peer forgot. Direction: count a Wants as a statement like any other; that needs the position on it and on its answer (spec/wire.md §11.2).
- **Members leaving and joining again** made a link redeem time out ("link: no holder answered"), on local branch `opens-followup-4`, `promises::a_holder_may_grant_up_to_its_own_role`. Untraced. Nothing does that now, but closing and opening a sharing point within a connection does the same to its units.
- **The net models** (core/test/tla/net) still run a stand-in for the rule. Retarget or retire them (their README).
- Guessed: the note of when a sharing point last changed may outlive the point after a crash, and then hide a change when it is followed again.

# Every start opens again what it could not use before
> Summary: Which commits are still owed a part is kept in memory, so each start opens all their entries again, though the last time brought what it could. A peer can add such entries.
> Priority: low
> Tags: engine, sync

`waits::redeliver` (`Indexes::redeliver_found`). What stays owed: a commit thrown out as bad again, a blob that still opens unchecked, a missing part the blob gives nothing for. The cost is one opening per blob and start.

Direction: a stored fact per commit, what its last reopening covered, which an open takes as `Indexes::redeliver_found`. It is written when sync lets the name go (`Engine::redelivered`), never when the commit is named: names are lost at a restart, so a row written then would leave a reopening cut short unmade. It shrinks and goes with what is owed. About 50 lines (the row, the encoding of `Ground`, a test) that replace none.

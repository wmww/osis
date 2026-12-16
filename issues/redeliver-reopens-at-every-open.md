# Every start opens again what it could not use before
> Summary: Which commits are still owed a part is kept in memory, so each start opens all their entries again, though the last time brought what it could. A peer can add such entries.
> Priority: low
> Tags: engine, sync

`waits::redeliver` (`Indexes::redeliver_found`). What stays owed: a commit thrown out as bad again, a blob that still opens unchecked, a missing part the blob gives nothing for. The cost is one opening per blob and start.

Direction: write a row for what the last reopening covered, and name a commit only where it owes more than that.

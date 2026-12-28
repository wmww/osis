# Every start opens again what it could not use before
> Summary: Which commits are still owed a part is kept in memory, so each start opens all their entries again. A peer can add such entries. One opening per blob and start.
> Priority: low
> Tags: engine, sync

Direction, only if it proves to cost: a stored fact per commit, what its last reopening covered, taken by an open as `Indexes::redeliver_found`. Write it when sync lets the name go (`Engine::redelivered`), never when the commit is named: names are lost at a restart, so a reopening cut short would stay unmade.

# A left member's rows carry a pending copy again though they stand still
> Summary: `Streams::left` clears the connection's `OUTDATED` row of S, but a member that left keeps what its source showed for as long as the connection lasts, told no deletion, so a pending copy made after an outdated member left is carried by rows that never move. Untested; found by review.
> Priority: normal
> Tags: sync

`Store::shown_whole` counts a source's showing of a blob unless the source told S outdated on a connection up (spec/commits.md §4 Pending storage). The row mirrors `Pulling::stood`, and `left` clears it with `stood`. But a member that leaves keeps its position and what its source showed while the connection lasts (spec/sync-opens.md §6 Positions), and as a non-member it is told nothing, deletions included: its rows stand still exactly as an outdated member's do.

Shape: S outdated at node 0 for node 1 (removed), served out, the open closes and S leaves the connection, which stays up for other units. An entry of S node 1 still held pending leaves at a pass's end; `store::release` reads node 0's rows, which show it and are no longer marked, so the copy stays while that connection lasts, possibly for good.

Direction: the row says the rows stand still, which stays true after a leave; clear it at the next join of S on that connection (the source tells outdated again there), at the connection's end, or as S leaves the node. More generally, a carrier read from any non-member's rows has the same problem whether or not S was outdated; `pending-study` (the pending lifecycle model) should decide whether a showing carries only while S is a member at its source.

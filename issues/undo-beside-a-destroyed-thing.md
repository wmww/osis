# Undo of a commit with a part on a destroyed thing is not refused alike
> Summary: A node that never received a commit's part on a thing since destroyed lets the commit be undone; one that had received it refuses.
> Priority: normal
> Tags: engine

Minimal history: `A.keeps(DAY), B.sets("zero"), A.mints("note"), B.sets("one").with(B.sets("two").on("note")), A.destroys("note")`. The note keeps no history, so its part is in none and spec/history.md §14 Whole refuses the undo. A node given the commit by one that had dropped that part answers `check_revertible` with yes (engine `history::pairs`: snapshot and commit of two parts, each with destroyed, at `Way::SecondHand`).

Cause (read, not run): `undo::undone_parts` skips a part that is not valid before it asks whether it is missing, and a part never received on a destroyed thing is not valid there. Refuse on a missing part of a destroyed thing first, or have the spec say what a destroyed thing's part asks of an undo.

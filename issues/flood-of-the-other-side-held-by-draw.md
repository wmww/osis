# What a node holds of the other side's role commits follows how it came to its side
> Summary: In a fork, a reader on b's side holds all of a's later role commits where the walk alone puts it there, and only the first where it trusts b's removal. spec/sync-judgement.md §2 has it hold all of them either way. No read is wrong, as taking a's side brings the rest.
> Priority: normal
> Tags: sync, perm

Admins a and b of T remove each other apart; reader c holds b's removal first. a then makes 12 grants on T, which give nothing on b's side. Once all are connected and quiet, and three days later, b and c hold 12 of them or 1.

**What decides it**: which of the two removals the walk takes by itself, which the seed draws. At each of `world_of` seeds 0 to 9 of `forks::switching_sides_fetches_what_the_new_side_makes_valid`:
- The walk takes b's: c records no side (`Engine::forks` shows a's removal, `side` none), and b and c hold all 12 (seeds 1, 3, 6, 9).
- The walk takes a's: c records b's as trusted, and b and c hold 1 (seeds 0, 2, 4, 5, 7, 8).

Where the code comes to read the trust is not traced.

**What it must do**: a grant of a's could have applied (spec/validity.md §1.9), which reads no side, no lowering and no trust. So it is in T's roster, and every node syncing T holds it at every seed, whichever side it stands on and however it came there. That is also what lets a side be taken with nobody connected. notes/forks.md, Detection and sides (What is kept) says a losing side's role commits are not logged on: one of the two is wrong, and the spec is what other nodes build on.

The test owed with the fix: b and c each hold all 12 before `choose`, at a seed of each kind.

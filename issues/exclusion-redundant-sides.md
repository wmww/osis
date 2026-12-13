# Exclusion misses forks two trusted sides decide together
> Summary: spec/validity.md §5.4 Fork lowerings (and `Paths::fork_lowerings`) take, per trusted R, the open forks of the walk trusting the rest; two trusted sides taking one seed each hide the other, so their seeds are no fork lowerings. Untested.
> Priority: normal
> Tags: engine, security, spec

Cause guessed, not run. Shape: admins a, b, c; a and c each remove b, b removes a and c, a node trusting both removals of b (held first: `forks::two_sides_taking_one_seed_are_both_told`). Trusting either alone drops b's removals, so neither is an open fork of the walk trusting the other, and b's removals (seeds signed with authority) are not defeated: their `keys.0` parts (a rotation leaving a out) are taken in though the reading keeps a admin.

The told rule had the same hole and now judges a counter-removal's choice with every trusted write that cannot stand beside it dropped (`Paths::countered`, spec/validity.md §5.2 The counter-removal is a side). Direction: read the forks a trusted R decides the same way (R's seeds whose choice changes the reading, every trusted write taking them dropped together), first in roles-model (`fork_lowerings`, `Exclusion::Decides`; its `defeat dropped` check should find it in a hand world of this shape).

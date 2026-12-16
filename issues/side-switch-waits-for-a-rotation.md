# A reader that switches sides of a fork reads nothing written there until that side rotates
> Summary: the boxes of the other side's keys were dropped as spent, and nobody knows to make them again.
> Priority: normal
> Tags: engine

On one side of a fork the other side's keys do not count, so a reader drops the `keys.0` and `secrets.0` parts
that box them to it (spec/keys.md §9: a key that does not count is spent, and one needed again is not looked
for). Choosing the other side then leaves it stranded: it sees a rotation due, as it holds no current key there,
but may not make it, and a writer of that side, who holds the key, sees none due. It reads again at that
side's next rotation.

What was dropped is still held by that side's nodes, for which the key is a tip. Letting a drop for a spent key
fall once the key counts again would fetch it like any body whose drop no longer stands (`retention/drops.rs`
`stands`), but the keys a part wrote at go with it, so the node must keep those.

Seen by `forks::switching_sides_fetches_what_the_new_side_makes_valid` (osis-sync), which rotates by hand.

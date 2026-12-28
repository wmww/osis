# A thing counts as read before a node had its grants
> Summary: osis-perm counts a thing as read at the end of the first batch in which its record is held and nothing makes it pending. Whoever shows somebody new the record with one commit alone, and the grants later, makes them skip the question a hidden role commit asks: they read the thing without those grants, and are asked nothing.
> Priority: normal
> Tags: security, perm

Found by `what_is_made_up_moves_nothing_large` (osis-perm), 6 of 17,650 runs. A founder that was revoked had replaced its own keys. It shows one of its texts on T to somebody just let in, who holds nothing else there. The grants come after: all rest on what the founder granted, which is hidden to who comes later. T should be pending (spec/actors.md §5.3), but counts as read, so the node reads T as granting nobody anything. The runs now give a record with the founder's grants, so they find it no more.

Not checked: whether the engine ever ends a batch with a thing's record and none of its grants, as sync gives the role commits as one unit.

Direction: a thing counts as read once the node has a role of read or above there in its own reading (`Perm::end_batch`).

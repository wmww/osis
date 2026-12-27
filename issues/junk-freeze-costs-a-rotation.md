# A reader with may-grant can force rotations
> Summary: A reader that may grant can cost a thing a rotation per sync pass, by granting a fresh actor with a sealed key sealed to a key that is no longer current, or by freezing a derived thing at a key that is not the derived one.
> Priority: low
> Tags: keys, security

A sealed key born stale and one that went stale look alike, and the second must rotate (spec/keys.md §4 Due), so no small rule tells them apart. A false record of a derived key counts for nothing where the key can be derived (spec/keys.md §2 Freezing), so there too the next writer rotates. It costs one rotation a pass however many it writes, and an admin ends it by taking the flag away.

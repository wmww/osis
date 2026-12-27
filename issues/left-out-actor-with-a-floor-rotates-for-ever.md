# An actor left out whose floor is above the others' makes a rotation due for ever
> Summary: A rotation takes the greatest floor of the actors it boxes, so not that of one it leaves out. The new key's floor is then below that actor's, which makes the next rotation due, and so on until the actor's own key changes.
> Priority: normal
> Tags: keys

T is read by M, granted without history (floor 2), and by a person of floor 0; T reads M, so M's key leads back to T's. Any rotation of T leaves M out and gets floor 0 (spec/keys.md §8, `plan` in core/keys/src/judge.rs). §4 Due then asks for another, "k's floor is below that of a reading actor" (`Why::Floor`), with the same outcome. Five rotations in a row were each due again in a probe of `plan` and `due` in osis-keys. In the engine the loop guard of `keys::act::finish` should stop each run, and the next input begins another; not played there.

It lasts while M is left out: with no writer of M here, without end.

Direction: a key's floor is the greatest of all reading actors, left out or not. Then M can be boxed at it later, and others reach what is below by the tip a floor leaves (§9). Test: the table `what_makes_a_rotation_due` with an actor left out at a floor.

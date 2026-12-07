# A valid rotation can leave a role derived
> Summary: A rotation of a derived role supersedes every derived epoch, but the role stays derived when nothing in the role history boxes it, so its random epoch stays current and no departure from it is ever due. Found by reading; no test yet.
> Priority: normal
> Tags: security, keys, engine

A derived role is due no rotation (spec/crypto.md §4 Derived epochs): its holders all hold it through M, so their departures are M's own, and M's rotation moves D's epochs. That only holds while D's current epochs are derived. A rotation of D's r supersedes every derived epoch of r, those at later epochs of M included (spec/crypto.md §4 Supersedes). Honest rotations of a derived role come with something that boxes it (a grant outside M, the record grant lowered, `actor.0` written). But the role state is read off grant writes, and a rotation's validity is only its author's role (spec/permissions.md §3 Who rotates). So a valid rotation can stand while the role stays derived:
- Admin P grants X without history (the cut, a random read rotation). Concurrently P is lowered to writer. The grant is void (it needs admin) but the cut is valid (read needs write). Read stays derived, its current epoch the cut, which X holds. Nothing rotates read again: X reads D's new content for good. On a boxed role the same shape forces a rotation (issues/keys-strict-model-leaks.md); here nothing does.
- A writer through M writes a random rotation of a derived role by hand (the engine never does, but nothing makes it invalid). Then a party that later leaves M keeps D's epoch, with nothing due.

Direction: make the state match the epochs, for example a valid rotation of r makes r boxed (rotations need write, so a reader cannot force it), or a derived role whose current epoch is not derived is due a rotation that returns it to M.

# Things that hold roles on each other read only one way
> Summary: Where X and Y hold roles on each other, the later grant carries no keys, so someone on Y alone cannot read X, though the model says a role reaches through things. A writer whose role comes only through such a grant is also refused while the thing owes a rotation.
> Priority: normal
> Tags: keys, engine, spec, tess-call, keys-rethink

Part of the rethink (issues/keys-permissions-rethink.md).

Such grants carry no keys because things that box each other leak: someone removed from X opens Y's new epoch by X's old keyset, and through it X's new one (spec/keys.md §2, notes/keys-holders.md). Reading one way is checked by a test on local branch `joint-properties`. It breaks the promise that a chain of holders gives the least role on it.

**Refused writes.** A node that reads T another way, and may write it only through a keyless grant, may not rotate T. While T owes a rotation its writes fail with `Permission`, and `role_on` says read, until someone rotates. If all ways to write T are keyless, for good. Test: `role_paths::a_keyless_writer_blocked_by_a_known_departure_is_refused_until_a_rotation`. Rejected: write implying keys (validity would read keys, which read validity).

**Direction**, checked in a small model with read only: things that read each other never box each other. Each boxes every holder outside the group that reads any of them, and leaving one is leaving all. It costs more boxes, and a rotation of the whole group, and it removes keyless grants and the rules for rings. Not modelled: mixed roles, forks, grants without history, derived epochs.

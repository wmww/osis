# Things that read each other read only one way
> Summary: Where X and Y hold roles on each other, the later grant carries no keys (spec/keys.md §2 Key access), so a party on one of them alone cannot read the other, though the model says a role reaches through things.
> Priority: normal
> Tags: keys, engine, spec, tess-call

Checked by an engine test (local branch `joint-properties`, core/engine/tests/it/role_paths.rs): X's grant on Y made first, a party on X reads both, a party on Y alone cannot read X. Paths are fine: the path names no thing twice and gives the role. Breaks [least-role] (notes/promises.md).

Keyless grants exist because things that box each other leak: a party removed from X opens Y's new epoch by X's old keyset, and through it X's new one (notes/keys-holders.md, Key access).

Direction, checked only in a small model with the read role: things that read each other never box each other; each boxes every holder outside the group that reads any of them, and a departure from one is a departure from all. Costs more boxes per rotation and a rotation of every thing in the group; removes the order of tenures, keyless grants and taint. Not modelled: mixed roles, forks, grants without history, derived epochs.

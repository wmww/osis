# Work grows with a record chain's depth
> Summary: A new actor under a chain of d actors, each minted with the last as admin, costs work linear in d: the role walk, the walk of derived epochs, and the records copied up the chain. Nothing is worse than linear.
> Priority: normal
> Tags: engine, keys, spec, performance, keys-rethink

Counted by `scale::a_change_under_a_record_chain_is_flat` at d 4 and 40: applying, epoch views and evidence are flat.

- **Role walk** (`View::roles_to`): the new actor's one holder is its mint admin, whose holders are read up the whole chain. A thing's roles derived from its admin's would read one hop. Not small: the answer names every holder up the chain, and callers vary the time and leave out grants.
- **Derived epochs** (`rotation::walk_from`, `apply::taken_roots`).
- **Records**: a unit's certificates carry every record up the chain.

## Derive only from random epochs
An actor's epochs are random, so a derivation should be one hop. But an actor also has derived epochs from before it was made an actor, and things derive from those. Deriving only from random ones would remove `MAX_CHAIN_DEPTH`, the list of derivations on the wire and the walks.

Tried, and it failed. A node that lacks the admin's own mint admin cannot tell a derived epoch from a random one. It derived a thing's epoch from one, and granted under an epoch that other nodes say does not exist, so the grantee never read it (osis-sync `holding::a_reader_takes_a_concurrent_first_grant_alone` and others).

Needed first: a rule every node reads alike for "a random epoch of M", such as a held keyset that is not frozen; and making a thing an actor rotates it before anything is minted with it.

Not checked since 4dd59d569f.

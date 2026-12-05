# A reader can name a false epoch of the mint admin
> Summary: Any reader of D may write `keys.0` `derived` entries (spec/permissions.md §3), and a node holding no secret of M's role takes a named epoch of M as M's, current until one of greater n is named (spec/crypto.md §4 Re-box). A hostile reader naming an epoch of M of huge n pins D's derived epochs at every store and outside holder of D to one nobody holds: no stamp verifies, no secret opens, honest re-boxes (lower n) never supersede it. The proposal's limits omit it (notes/dependence-proposal.md, Limits, stated as properties).
> Priority: normal
> Tags: security, spec, engine

Found in review (step 3), not tested. Code: `ActorEpochs::named_base` (osis-keys) takes every named entry as `Established::Rotated` where the node holds none of M's role; `validity::rotation_required` lets `derived` entries ride at read.

What it costs: availability only (no secret leaks, no removed party is served), but lasting: nothing tells an honest writer to rotate D random, which is the only recovery (a random rotation supersedes D's derived epochs). Compare the `steps` limit (notes/dependence-proposal.md, Limits, stated as properties), which an honest put repairs.

Directions: a store holds M's role entries (its record chain's), so a named epoch could count only where M's keyset at that epoch is held (its n and nonce checked); or bound a named epoch's n by what M's held keysets show. Either needs the depcarry `E_split` case rechecked.

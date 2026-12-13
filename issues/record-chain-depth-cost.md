# Work grows with a record chain's depth
> Summary: One more actor at the foot of a record chain of d actors costs O(d) to make and sync (a chain's whole sync O(d²)): the role walk climbs the chain's record grants, the rotation walk and taken roots climb its derived epochs, and the new unit's certificates name the d records up the chain. Applying, epoch views and evidence are flat in d. The derived-epoch part goes with "derive only from random epochs" (Pre-actor epochs keep deriving, below).
> Priority: normal
> Tags: engine, keys, spec, performance

`scale::a_change_under_a_record_chain_is_flat` makes one actor at the foot of d actors and syncs it, at d 4 and 40: `apply`, `epochs: view`, `evidence: copies` and `closure: grants examined` are flat (no memo reruns the views up the chain, and the peer applies none of the chain again); every counted kind is at most linear.

## What is left, by factor
Counted per actor at d 4, 8, 16 (each about +1 per level unless said):
- **Role walk** (`perm: roles walked`, about 3 per level): `Graph::roles_to` from the new actor climbs its holders, and each actor's one holder is its mint admin, so the walk reads the whole chain (callers: `State::role_now`, `role_for_keys`, `held_by` under `add_derived`). Lever, not designed: a thing's role kept from its mint admin's, so a new actor reads one hop.
- **Derived epochs** (`rotation: keysets walked` about 3.5 per level, `epochs: taken walked`): `rotation::walk_from` and `apply::taken_roots` follow the derived epochs up the chain (spec/keys.md §3 Derived epochs compose without bound).
- **Records up the chain** (`certificates: records closed`, `certified: commits compared`, `certificate records: judged`, `sync: certificate record carriers`): a unit's certificates carry the records up its thing's record chain (spec/sync-judgement.md §2 Logging certificates), d records each with its witness as a header-only copy (notes/certificates.md, Cost findings).

## Depth bound
`Core::epochs` derives at any depth (spec/keys.md §3: derived epochs compose without bound); only a found chain's unheld run is cut at `MAX_CHAIN_DEPTH`. Only an actor mints, and an actor's current epochs are random, so a current derived epoch is one hop from a random one and its derivation list fits; only superseded zero-salt epochs of actors compose deeper (Pre-actor epochs keep deriving, below).

## Pre-actor epochs keep deriving
One cause behind the derived-epoch walks and the depth cap: an actor's epochs from before its random rotation (spec/keys.md §1 Actors), and a mint admin's derived epochs from before it was made an actor, are still derived from in ordinary worlds, and a node lacking the admin's own mint admin cannot tell them from random ones.
- Direction: derive only from random epochs of the mint admin. Every derivation is then one hop, and `MAX_CHAIN_DEPTH`, spec/wire.md §4 Section's derivation list, the composing clause of spec/keys.md §3 Derived epochs and the chain walks in `Core::epochs`, `write::write_under`, `section_chain` go.
- Tried: spec/keys.md §3 "s M's secret of r at a random epoch of M"; the derivation list `Opt(tid)`; `derive_role` skipping base epochs (`EpochInfo::is_derived`); `Core::epochs(t)` reading `view(M, own(G))` in place of the chain walk.
- It failed (the skip checked as the cause, the mechanism guessed from a dump of T1's epochs per node; osis-sync `holding::a_reader_takes_a_concurrent_first_grant_alone`, `growth::several_writers_grow_nothing`, `deletes::a_source_coming_back_judges_only_what_is_owed_there`, all passing with the skip disabled): Bob's account M has an epoch n1 derived from Bob's first node thing G, superseded by a random n2 at every node at the end. Bob's second node holds M's n1 secret by a box but none of G's, so it sees n1 as plain, derives T1's n1 from it and grants T0 under it. Bob's node, holding G, knows n1 is derived and skips it, so T1's n1 does not exist there: it re-seals nobody at it and Alice never reads the sibling's grant (holding.rs, "Alice's roster of T1 is Bob's").
- Needed first: a rule every node reads alike for "random epoch of M" (a held keyset of M that is not frozen, or a first epoch of a thing minted with a key; a boxed epoch with no keyset counts as derived), and the engine making an actor with that random rotation before any thing is minted with it, so no live world derives from a pre-actor epoch.

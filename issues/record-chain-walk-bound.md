# Record-chain walk stops at MAX_CHAIN_DEPTH
> Summary: `osis_base::record_chain` still ends a walk with `TooDeep` past `MAX_CHAIN_DEPTH` links, though the spec no longer bounds a record chain; every walk through it misreads a thing deeper than that.
> Priority: normal
> Tags: base, engine

spec/permissions.md §1 bounds neither a record chain nor a descent; `MAX_CHAIN_DEPTH` bounds only a section's derivation list (spec/wire.md §4 Section, spec/crypto.md §4 Derived epochs). osis-perm's descent (`paths::path::joins`) is unbounded. `record_chain` still stops at `MAX_CHAIN_DEPTH` (also ending hand-made record cycles in tests: real tids hash their records, so none occur), and its callers read `TooDeep` as "nothing above": `apply::thing_wait` waits for no record past it, `write::role_with` gives no role, secrets derivation, units and certificates walk no further.

Checked: minting a dependent thing `MAX_CHAIN_DEPTH` + 1 links below a thing minted with a key, nothing between independent, fails `NotHeld` at the writer (its unit opens nothing). With an independent thing within `MAX_CHAIN_DEPTH` links above it, the deep descent works (`validity::descent_longer_than_max_chain_depth_gives_spec_perm_1`).

Fix with the derivation rebuild (notes/dependence-proposal.md step 2): walks that need the whole chain go unbounded (a cycle guard only for test records), derivation reads its own bound.

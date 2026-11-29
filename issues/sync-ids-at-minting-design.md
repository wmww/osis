# Sync IDs fixed at minting need a real design
> Summary: a thing's genesis seed is chained from its mint admin's (g(T) = kdf(g(mint admin), ...), admin-only), so its sync ID depends on how it was minted, a writer minting with X as mint admin cannot compute it, and minting differs from granting admin; reachability's tid binding (notes/reachability-design.md) and the dependent/independent pass both wait on this (Tess).
> Priority: normal
> Tags: sync, crypto, data-model, tess-call

Built by sheave-r12-genesis (069994520) to make concurrent promotions converge. Found while building reachability: the binding needs every minting node to compute the new thing's sync ID, which a writer of the mint admin cannot. Options seen (none chosen): a genesis key derived publicly by an Ed25519 tweak (Tor-style blinding) from the mint admin's; the minting writer picks the seed and seals it to the mint admin's admins (a lasting power for that writer); a seed from the thing alone (its record's nonce and what every node able to promote it holds). Related: issues/tid-and-sync-id-one.md, issues/behaviour-depends-on-own-keys.md.

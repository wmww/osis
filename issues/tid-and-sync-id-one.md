# A thing's tid and its sync ID may be one identifier
> Summary: since sync IDs are fixed at minting and reachability ties a sync ID to its thing, a thing's id could be hash(hash(creation record), genesis delete key): one identifier for references and stores, removing the tid-to-sync-ID binding as a separate concept; a large format change, so not now (Tess).
> Priority: low
> Tags: data-model, sync, wire

Why they were separate: the tid binds the creation record (its mint admin) from minting; the sync ID, a hash of the genesis delete key, lets a store check the step path from it alone without the record; sync IDs once came only at promotion, from a random first step. Since then sync IDs are fixed at minting (the genesis seed known at minting), whoever sees a sync ID already knows the tid, and reachability needs the two tied (notes/reachability-design.md). One id would keep both properties: references name it as today, stores hold the 32-byte record hash once and check the path against the id. It does not settle how a writer minting under X computes the genesis key (notes/handoff.md, Waiting on Tess).

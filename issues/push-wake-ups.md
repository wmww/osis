# Waking a phone for a new message
> Summary: A phone with no live connection needs a peer to wake it through its platform's push service, without that peer learning that all its units belong to one phone. A proposal, and what Tess would decide.
> Priority: low
> Tags: transport, sync, tess-call

A push token names a device, so registering one token for several units links them at the peer.

**Proposal**: per unit the node registers a handle, its token sealed with fresh randomness to a push proxy. On a new entry the peer gives the handle to the proxy, which sends an empty push, and the node syncs. The peer sees unrelated handles and the proxy sees tokens, never units; together they can link units by timing. With UnifiedPush no proxy is needed, but iOS needs one. At most one wake per handle and interval. The store's root key must be readable while the phone is locked.

**For Tess**, not before alpha: who runs the proxy iOS needs; which writes wake a device (a mark per entry shows the peer which matter, waking on all costs battery); who pays.

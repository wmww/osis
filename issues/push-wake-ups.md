# Waking a phone for a new message
> Summary: A phone with no live connection needs a peer to wake it through its platform's push service, without that peer learning that all its units belong to one phone. A proposal, and what Tess would decide.
> Priority: low
> Tags: transport, sync, tess-call

Per unit the node registers a handle: its push token sealed with fresh randomness to a push proxy. On a new entry the peer gives the handle to the proxy, which sends an empty push, and the node syncs. The peer sees unrelated handles, the proxy tokens and never units; together they can link units by timing. UnifiedPush needs no proxy, iOS does. The store's root key must be readable while the phone is locked.

**For Tess**, not before alpha: who runs and pays for the proxy iOS needs; and does every write wake a device (battery), or only marked ones (the peer sees which matter)?

# What a node dials: addresses that lead nowhere, and no limit
> Summary: A node keeps dialing a peer known only by an empty `peer://` address, does not restore its own entry in a dial list until it next listens, and takes every address others list, so a hostile writer can aim many nodes at a victim.
> Priority: low
> Tags: sync, transport, security

- **An empty `peer://`** names no route with the LAN off, yet is dialed at every redial, and first where the peer is also known by a real one. It should be no candidate, or the last.
- **Own entry**: `Engine::publish_dial` runs only after a listen. If another writer of the list drops the entry, it stays gone. Follow it and write it back.
- **No limit on others' entries**: `Engine::dial_peers` takes all of `dial.0` on what the node reads. Listing many keys at one address makes every reader dial it. What is missing is a rule for which candidates are worth dialing (memory: issues/resource-limits.md).
- A dial hint to a peer that never answers makes the sync harness storm instead of backing off. Seen once, not traced.

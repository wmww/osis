# What a node dials: addresses that lead nowhere or at a victim
> Summary: A hostile writer of a dial list can aim every node that reads it at one address, as a node takes every entry others list. And a node keeps dialing a peer known only by an empty `peer://` address.
> Priority: normal
> Tags: sync, transport, security

- **An empty `peer://`** names no route with the LAN off, yet is dialed at every redial, and first where the peer is also known by a real one. It should be no candidate, or the last.
- **No limit on others' entries**: `Engine::dial_peers` takes all of `dial.0` on what the node reads. Listing many keys at one address makes every reader dial it. Listing another node's key at many addresses makes readers try each in turn before they come to its real one. What is missing is a rule for which candidates are worth dialing (memory: issues/resource-limits.md).
- A dial hint to a peer that never answers makes the sync harness storm instead of backing off. Seen once, not traced.

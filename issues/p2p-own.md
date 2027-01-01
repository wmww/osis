# No node relays
> Summary: Our peer-to-peer transport works, but no node relays for others or registers at a relay, so two nodes that cannot dial each other never connect, and a link names its sharer by a key with no address.
> Priority: normal
> Tags: transport, sync, osis, cli, spec, security

The design: notes/networking.md. A reachable node relays for its co-readers by default, and for strangers only if its user turns that on. No build has a default relay.

## To build
1. **Relaying for co-readers**: osis builds `P2p` with `.relaying(..)`, allows co-readers' keys, and calls `recheck_relayed` as they change. Only tests relay today.
2. **Co-readers as relays**: a node lists the relays it registers at in its dial entry. `P2pListener` takes its relays once, at listen.
3. **Relaying for strangers**: a `Config` switch. Port mapping: optional.
4. **A link lists the sharer's whole `peer://` address**, as its dial entry does. With no relay the address in a link, or a pairing offer's locator, is empty, so someone with no LAN route and no other node holding the link's target cannot redeem it while the sharer is up (`--dial ADDR` helps). Making a link is already consent to show one's address (spec/sync-transport.md §3). The sync harness builds links with addresses, so its tests redeem links the product never makes.

## Faults
- **A registration's replies share one window** (security). All that the target sends through a relay comes over one connection of 1 MiB (`quic::CONN_WINDOW`): dialers that stop reading stall it all. Fixes, none plain: a larger window after registering, a socket of its own for relaying, a connection per session.
- **A replaced registration still looks registered** (by reading): the first one's stream does not end, so it goes on publishing a relay that does not reach it, as after a quick restart. Ending the old stream alone is no fix: where both are live (one node listening at two addresses under its one key), each would register again and put the other out, for ever.
- **A configured relay cannot be an osis node**: relays are named by a key that `rotate_peer_address` changes. Taking relays from co-readers' dial entries settles it.
- **Addresses are judged once, by class**, at listen. A cloud machine behind 1:1 NAT lists none, a firewalled one lists one that fails, and a network change leaves a stale one. Fixes: the address a relay observes, reading again at a network change, port mapping.
- Two nodes that both moved and share no relay find each other only through a third that passes on the new entry.

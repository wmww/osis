# No node relays
> Summary: Our peer-to-peer transport works, but no node relays for others or registers at a relay, so two nodes that cannot dial each other never connect, and a link names its sharer by a key with no address. Also a relay's shared window, a replaced registration, and addresses judged once.
> Priority: normal
> Tags: transport, sync, osis, cli, spec, security

The design: notes/networking.md. A reachable node relays for its co-readers by default, and for strangers only if its user turns that on. Relaying is a setting of an ordinary node. No build has a default relay.

## To build
1. **Relaying for co-readers**: osis builds `P2p` with `.relaying(..)`, allows co-readers' keys, and calls `recheck_relayed` as they change. Only tests relay today.
2. **Co-readers as relays**: a node lists the relays it registers at in its dial entry, following the set of co-readers that relay. `P2pListener` takes its relays once, at listen.
3. **Relaying for strangers**: a `Config` switch.
4. Port mapping: optional.

## A link names its sharer with no address
With no relay, the sharer's address in a link is an empty `peer://` (a pairing offer's locator too). So someone with no LAN route, and no other node holding the link's thing, cannot redeem it while the sharer is up. `chat join` and `link redeem` run with the LAN off, so even on one network they fail ("could not confirm this link yet"); `--dial ADDR` helps. The sync harness builds links with addresses, so its tests redeem links the product never makes.

Direction: a link lists the sharer's whole `peer://` address, as its dial entry does. Making a link is already consent to show one's address (spec/sync-transport.md §3).

## Faults
- **A registration's replies share one window** (security). At the relay all that the target sends comes over one connection of 4 MiB. Four dialers that stop reading stall everything the target sends through it. Fixes, none plain: a larger window after registering, a socket of its own for relaying, a connection per session.
- **A replaced registration still looks registered** (by reading). A second one for the same key takes the relay's entry but does not end the first one's stream, so the first goes on publishing a relay that does not reach it. Two listeners share a key after a quick restart or with a copied store. Fix: the relay ends the old stream.
- **A configured relay cannot be an osis node**: relays are named by a key that `rotate_peer_address` changes, and no API gives a node's relay address. Taking relays from co-readers' dial entries settles it.
- **Addresses are judged once, by class**, at listen. A cloud machine behind 1:1 NAT lists none, a firewalled one lists one that fails, and a network change leaves a stale one. Fixes: the address a relay observes, reading again at a network change, port mapping.
- A LAN listener on `[::]` relies on the system taking IPv4 too, as Linux does.
- Two nodes that both moved and share no relay find each other only through a third that passes on the new entry. A shared lookup table (DHT) would be an option.

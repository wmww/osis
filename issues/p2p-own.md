# Own P2P: no node relays
> Summary: Our P2P (`osis_transport::p2p`, notes/networking.md Implementation) dials and listens in every build, but no node relays or registers at a relay: the osis handle builds `P2p` without `.relaying` and has no relay setting, so two nodes that cannot dial each other directly never connect. Also open: a registration's target→relay window, configured relays whose key rotates, `peer://` items judged once by address class, port mapping, DHT.
> Priority: low
> Tags: transport, spec, security

The design (notes/networking.md): every reachable node relays for its co-readers by default, for strangers only when its user turns it on; relaying is a setting of an ordinary node, never a kind of node; no default relay in builds. IP consent: spec/sync-transport.md §3; IP settings: issues/privacy.md.

## To build
1. **Relaying for co-readers**: the osis handle builds its `P2p` `.relaying(RelayConfig)` with `allow` answering a co-reader's dialable key, calling `recheck_relayed` as co-readers change. Only osis-transport's tests relay today.
2. **Co-readers as relays**: a node lists the relays it registers at in its dial entry (co-readers that relay, from their direct addresses). Needs registrations that follow that set without re-listening (`P2pListener` takes its relays from the URL once).
3. **Relaying for strangers**: a `Config` switch making `RelayConfig::allow` answer true (passes notes/api-design.md).
4. Port mapping (UPnP, NAT-PMP, PCP): optional.

## Open
- **A registration's target→relay direction shares one window** (security): relay→target is per stream (`RELAY_STREAM_WINDOW` each, `REG_STREAMS` times it per connection), but at the relay the registration connection has the relay's `quic://` receive windows (1 MiB per stream, 4 MiB per connection): one server config serves both ALPNs and quinn fixes it before the ALPN is known. A dialer that stops reading leaves up to 1 MiB of the target's replies unread at the relay; four such sessions stall everything the target sends through that relay until they end. Only dialers the target sends a MiB to can do it. Fixes, none plain: raise a registration's window after Register (`quinn::Connection::set_receive_window` plus a `Sock` hook), a separate relay socket with small stream windows, or a connection per relayed session.
- **A configured relay cannot be an osis node**: a relay is named by its dialable key, which `rotate_peer_address` changes, and no API returns a node's `peer://` relay item. Either a key that does not rotate, or the relay set comes from co-readers' `dial.0` entries (To build 2), which follows rotation.
- **`peer://` items are judged once, by address class**: a node lists its global route addresses as of its listener's start, so behind 1:1 NAT (cloud VMs) it lists nothing, a firewalled one lists an address that fails, and a network change or rotating IPv6 temporary address leaves a stale one until the next listen. Fixes: observed addresses from relays (`P2pListener::observed`), re-reading at network changes (`LanSocket::changed`), port mapping.
- Two nodes that both changed networks and share no live relay find each other only through a third node passing the new dial entry. A DHT is an option.
- Every punched P2P connection starts relayed and reconnects once when it switches (the design rules out in-connection migration).
- Network changes are seen by route polling only (`osis_transport::lan`, `route_networks`); registrations renew once their relay connections time out (up to the 60 s idle timeout).
- A LAN listener on `[::]` relies on the OS making it dual-stack (Linux does by default); elsewhere IPv4 LAN dials to it fail.

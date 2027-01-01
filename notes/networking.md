# Networking
> Summary: How nodes reach each other: why our own peer-to-peer over QUIC, how addresses are found and who learns them, transport keys, links as first contact, and the reasons behind osis-transport's limits.

The rules are in spec/sync-transport.md. What is left to build, and the known faults: issues/p2p-own.md.

## What osis needs
- Long-lived connections where either side can push.
- No node that has to be always on, no public address and no internet connection is assumed. Nodes that share data sync directly.
- No helper that cannot be replaced or run by oneself. osis works without any: on a LAN, through any peer, or by a known address.
- A node keeping data it cannot read must not learn who wrote it. It does learn its clients' IP addresses.
- The transport gives only privacy and a stable key to dial. Who may do what is decided above it.

## Design
- **Sync needs only framed messages over ordered streams.** Nothing above the transport knows QUIC. The one boundary is `Transport`, `Listener` and `Connection`, so QUIC, `peer://`, LAN and the unix socket are interchangeable, and Bluetooth or a WebSocket would fit the same.
- **There are only nodes.** Any willing node can relay or help two others meet. There is no relay program and no default relay.
- **Reachability is osis data.** A node's key, addresses and relays are its own entry in the `dial.0` of things others read. No other data names addresses.
- **Consent to show an IP**: any positive act toward a node (sharing, a link, adding a contact, choosing a relay) is consent to show it this node's address. What is open: issues/privacy.md.
- **A transport key is not a signing key.** Else every blind store and relay would learn which node wrote what. A dialer uses a new key each time, and proves what it acts for inside the session.
- **One listening key**, which can be changed at will (`Osis::rotate_peer_address`). A dropped contact keeps knowing it until then: nothing rotates it by itself. Since it is the same key everywhere, a reader may learn that another reader's node also keeps some thing in a blind store.
- **An address pins a key by its hash**, so no certificate authority is needed and nobody in the middle can pose as the node. An ML-DSA-65 key is 1952 bytes: too much for a URL or an announcement.
- **LAN discovery is our own**: a key made fresh for each network joined and a port, and in the answers to it a tag that only who knows the node's dialable key can tell. Ordinary discovery would announce one stable key on every network, which lets anyone track the device. The tag is what spares a node dialing every stranger and telling it, by what it looks for, whom it knows. It is of the one join it answers: one good for any could be kept, and sent on other networks to see who dials. Whoever knows the dialable key finds the node on a shared LAN, as that is what it is given for.

## Handshake
- **One key exchange, X25519MLKEM768, and one signature, ML-DSA-65**: no peer can be talked down to a classical one. Signatures too, though a forged one works only while somebody dials: a second kind of key would save 8 KB a connection and be a second thing to get wrong.
- **`rustls` with `aws-lc-rs`**, though it is a large C library: it has both algorithms, the code is widely used and partly proved, and a provider of our own over RustCrypto's crates would be some hundreds of lines of cryptographic glue. It builds with a C compiler alone, for Android too.
- **AES-128-GCM stays listed**, as rustls takes QUIC's Initial packets' cipher from the list. A listener picks ChaCha20-Poly1305 before it.
- A handshake is 11 KB from the dialer and 8.6 KB to it (`quic_handshake_cost`). The dialer's first flight is two datagrams, so a listener's answer fits what QUIC lets it send an address not yet proved, and a dial takes one round trip (`quic_dial_takes_one_round_trip`).

## First contact
A link names where to look: its sharer's key with its relays, and up to three nodes the sharer dials by a configured address. So a sharer nobody can reach still makes links that work, if it syncs through a configured node that keeps the link's target. Otherwise the sharer has to be online. A link never holds the sharer's own addresses. Today no node relays, so a link names its sharer by a key alone (issues/p2p-own.md).

## Why not something ready made
- **iroh** would give relaying, hole punching and moving a live connection, for about 190 crates, its own fork of quinn, and a design around dedicated relay servers.
- **rust-libp2p** is the most decentralized, and the model for our relaying and hole punching. Most of it is not needed, since peers come from osis data.
- **Syncthing** shows that plain volunteer relays and devices that cannot read work. Its discovery servers are the central part we avoid.
- **Noise over TCP** in place of QUIC: no C code, but no standard post-quantum handshake, and we would need our own multiplexing, flow control and keep-alive.

## Implementation
- **Closing**: the dialer finishes, reads to the end, then closes. The other side waits for that, since closing first can cut off the last bytes.
- **Handshakes** have no deadline, so any link speed connects, and they run beside each other, so a silent client blocks nobody.
- **Each dial binds its own UDP socket**, else a listener could link a dialer's connections by port.
- **Punching starts inside the relayed TLS session**, so a relay never passes on an address. Every connection that gets through therefore starts relayed and switches once, by reconnecting.
- **Only a global address is punched or dialed** on another's word (`punchable`, `Within`), so nobody can aim a node at its own LAN or loopback by what they write. Two nodes of one LAN that know each other by a dial list alone lose nothing: each hears the other's announcement and finds its names there. **A link or locator may also name a private address**, as people on one VPN share a server there. Following it is its user's act, and a hostile one makes the node send QUIC handshakes of nobody's choosing to a UDP port of that network, and tells its sharer nothing: less than any web link can do. It never reaches loopback, where a link has no honest use.
- **A relay never waits on a target**: it opens a forwarded stream at once or answers busy. Each forwarded stream has its own window, so one nobody reads holds up no other in that direction. The other direction shares one window (issues/p2p-own.md).
- **A node lists an address only if it is global**, on a route out, as of when the listener started. Nothing checks it from outside, as that would need a relay. So a node behind NAT lists none.
- **Two nodes behind one NAT** meet by LAN discovery: local addresses are never offered for punching. A target behind a symmetric NAT stays relayed.
- **A LAN join** announces a few times and stops: everyone answers a newcomer, else it could dial nobody: a link pasted into an app opened last named a node it had no way to reach.

## Not checked
- Android's LAN permissions and multicast lock.
- Two nodes on one BSD or macOS machine: the announcement port is shared by `SO_REUSEADDR`, which is enough only on Linux.
- IPv6 LAN announcements on BSD systems.
- Networks that keep their Wi-Fi clients apart block LAN discovery. Browsers cannot punch, so they would always be relayed, over a WebSocket transport that is not built.

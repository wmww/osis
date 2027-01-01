# Sync transport
> Summary: The transports sync runs over: byte streams, node keys and addresses, QUIC, the `peer://` URL, relays and hole punching, LAN discovery, the one listening key, the unix socket and client sessions.

**Principle:** sync needs only an ordered, confidential byte stream with an authenticated peer key. Nothing above this layer assumes a peer is directly reachable, on IP, or found by broadcast.

## 1. Streams and addresses
- A node **address** is a transport URL plus the node's transport key, which whoever dials it MUST check.
- **Transport key**: an ML-DSA-65 key pair (FIPS 204) from a 32-byte seed. Only the handshake carries the public key. Everywhere else, and wherever this specification gives a transport key's bytes, it is named by its 32-byte hash: BLAKE3 of its DER SubjectPublicKeyInfo (RFC 9881).
- **Node keys**: a node listens under its **dialable key**, and a fresh one per network join on the LAN (§4). A dialer uses a fresh key per connection. None of them is a key of an actor: who a side is, it shows inside the session (spec/sync-opens.md §2).
- **Keys and reach**: a dialable key and the node's `peer://` URL (§3) are published in its `dial.0` entries alone (spec/sync-set.md §1), each under a node name (spec/sync-opens.md §2), for dialing only, never as proof. A node has one dialable key for all its actors: with its addresses it is a clue that they are one node's, to whoever reads entries of two. Others learn them there, from a link, a configured address or a connection. No other address is published: nodes exchange them on a connection (§3 Hole punching) or find them on the LAN.
- **Whose addresses**: a node dials any address its user configured or it heard on the LAN (§4). One that another node gave it dials only where that leads, whatever a name in it stands for, to a **global** socket address (§3); or also to a private one (10/8, 172.16/12, 192.168/16, 100.64/10, fc00::/7) where a link or locator its user redeems gave it, the peers kept of one included (spec/links.md §2, §5). The address of a relay is judged the same.
- **Rank**: each connection has a rank, the same at both ends, lower better: 0 direct with session protocol `osis-lan` (§3), 1 any other direct one, 2 relayed. It is all sync learns of how a peer is reached (spec/sync-opens.md §1 One connection per pair).
- A node MAY close a connection whose peer sends no Hello (spec/wire.md §11.1) within a time it sets.

## 2. QUIC
**`quic://host[:port]`** (port 4040 when absent, an IPv6 address in brackets):
- QUIC v1 (RFC 9000, RFC 9001) with TLS 1.3 only, ALPN `osis`. 0-RTT MUST NOT be used.
- **Key exchange**: `X25519MLKEM768` (0x11EC, RFC 10024) only.
- **Authentication**: both sides MUST authenticate, with RFC 7250 raw public keys: an ML-DSA-65 SubjectPublicKeyInfo (RFC 9881) in its one DER encoding, signature scheme `mldsa65` (0x0905, draft-ietf-tls-mldsa) only, no certificates. A dialer refuses a key whose hash is not the one it dials. SNI is ignored.
- **Cipher suites**: `TLS_CHACHA20_POLY1305_SHA256`, which a listener MUST choose where it is offered. `TLS_AES_128_GCM_SHA256` may be offered beside it.
- Each sync session (spec/wire.md §11.1) runs on a bidirectional stream the dialer opens; the dialer closes the connection.
- A listener answers a short-header packet of a connection ID it does not hold with a stateless reset (RFC 9000 §10.3), its key derived from its listening secret and socket address, so that it holds across a restart.

## 3. `peer://` and relays
- **`peer://` URL**: `peer://`, then items separated by single spaces. Each is a socket address of the node (`ip:port`, an IPv6 address in brackets) or a relay, `<key>@<socket address>`, the relay node's dialable key as 64 lowercase hex digits. Other items are skipped, and items past the 16th. With none, the node is found on the LAN only. No lookup service or default relay is used.
  - A node's own lists its listener at each **global** socket address, then its relays. An unspecified bound address stands for the local address of each route out, of the families it serves. Global is any address but unspecified, multicast, IPv4 broadcast, loopback, private (10/8, 172.16/12, 192.168/16), link-local, IPv4 shared (100.64/10) and IPv6 unique-local (fc00::/7).
  - It goes in the node's `dial.0` entries each time the node starts listening, where it differs. A link lists the sharer node's relays only (spec/wire.md §10).
- **Listening**: one UDP socket with QUIC as in §2, no session tickets, under the dialable or the LAN key. A LAN listener serves ALPN `osis-lan` only; any other serves `osis`, and `osis-relay` where it relays. A direct dial offers `osis` and `osis-lan`.
- **Dialing**: every address of the URL, and through each relay, at once, from one fresh UDP socket per address family. The first connection to complete serves the dial.

### Relay wire
A client connects to the relay with ALPN `osis-relay`, pinning its key, and makes each request on a bidirectional stream it opens. `addr` is 18 bytes: a 16-byte IPv6 address (IPv4 as IPv4-mapped), then a be16 port: a UDP source as the relay sees it.

- **Register**: the client sends `0x01`. The relay answers `0x00 ‖ addr` (the client's), or `0x01` (refused) and finishes the stream. The client's TLS key is registered while the stream and connection stay open; a later registration of the key replaces it.
- **Dial**: the client sends `0x02 ‖ key (32)`. The relay opens a stream on the key's registration connection, starting with the byte `0x02`, and answers `0x00 ‖ addr` (the dialer's). From then on it forwards each side's bytes, and its finish, unchanged. With no registration it allows it answers `0x02`; when it cannot open that stream at once, `0x03` (busy); then it finishes the stream. It never sends a side the other's address.
- A stream starting with any other byte is dropped.
- **Registration streams**: a registering client lets the relay open 2048 streams at once, with a connection receive window at least 2048 times its stream receive window. It holds at most 1024 forwarded streams not yet serving an accepted connection, ending the oldest past that.
- **Relayed connection**: TLS 1.3 as in §2 runs over the forwarded bytes, in records framed as RFC 8446 does: the dialer is the client and pins the target's key, ALPN `osis`, no session tickets, no early data. The plaintext starts with an `addr` from each side, sent before reading the other's: its own as the relay told it. Then it is one session. It ends with TLS close_notify; ending without one is abnormal.
- **Hole punching**: on a relayed connection the target sends one UDP datagram, the byte `0x00`, from its listening socket to the dialer's address, and the dialer dials the target's address from the socket it reached the relay from. Each side does so only for a unicast address with a nonzero port that is global, or where the relay's own address it reached is not; and for a loopback address only where the relay's is one.
- **Switching**: once a direct connection completes the dialer closes the relayed one.
- **Relaying** is a node's choice. A relay registers only the keys it allows, and bounds per source (an IPv4 address, an IPv6 /64) the bytes per second it forwards and the connections it holds. It sees addresses, volume and the keys dialed, never the data.
- **IP consent**: both sides of a relayed connection learn each other's IP address. Any positive action toward a node (granting it a role, making or following a link, holding a thing it granted, choosing a relay) is consent to that.

## 4. LAN discovery
A node announces nothing that is stable across networks, or that means anything to whoever does not know its dialable key.
- **Joining**: whenever its network may have changed, a node takes a fresh transport key and listener, and announces them, a few times in its first seconds.
- **Announcement**: a UDP datagram to port 47380, as an IPv4 broadcast (255.255.255.255), an IPv6 multicast to ff02::1 on each up interface with a link-local address, and to any further addresses configured. It goes from a port of the node's own, where the node also hears announcements. An **answer** is the same datagram to one address, with a tag. Exactly 76 bytes:

  | offset | size | field |
  |---|---|---|
  | 0 | 10 | `"osis lan 4"` (ASCII) |
  | 10 | 32 | transport key (this join's) |
  | 42 | 32 | tag: in an answer `BLAKE3(key = the node's dialable key, "lan" ‖ transport key ‖ transport key answered)`, else zeros |
  | 74 | 2 | listening port, big-endian: the listener's port on the datagram's family |

- **A receiver ignores** any other datagram, its own key, and a source address that cannot be on its LAN. Those that can: IPv4 loopback 127/8, private (10/8, 172.16/12, 192.168/16) and link-local 169.254/16; IPv6 loopback, unique-local fc00::/7 and link-local fe80::/10.
- **Answering**: a node answers each announcement it hears, at the datagram's source address and port, and an answer from a key it does not remember answering, so that each can dial the other, whichever joined first.
- **Dialing**: an answer to its own transport key whose tag is of a dialable key the node knows a name with gives an address of that key (spec/sync-opens.md §1 Where to dial), whichever came first, the name or the answer: the datagram's source address (an IPv6 link-local one on the interface it came on) and the announced port, under the announced transport key. Nobody else is dialed, so a stranger learns nothing of who hears it. What a node remembers of announcements is bounded (local policy). One proves nothing: a name found at the address shows who is there.

## 5. One key and served connections
- **One key**: a node listens under its dialable key everywhere but on the LAN (§4) and its unix socket (§6). Every connection, dialed or taken, serves everything the node serves: sync and the client port (spec/wire.md §11.2 kinds 24-29).
- **Key change**: the key changes only by hand (`rotate_peer_address`). Every listener moves to the new one or the call fails. The node writes its `dial.0` entries for it, listens under the old one no more, and closes the sessions taken under it. Peers find it by those entries.
- **Served connections**: a node closes none it serves for their count or for sharing nothing. What it holds is bounded per connection (spec/sync-streams.md §1), not in total.

## 6. Local and client sessions
- **`unix:///path`**: a path socket, no TLS. Each side reads the other's uid from the kernel (`SO_PEERCRED`) and accepts only its own. A side's key is BLAKE3(`"osis v1 unix peer"` ‖ be32(uid)). Only a local client dials one, never a node by an address from synced data.
- A **main session**, on the unix socket only, acts as the node itself. A **client session**, on a keyed transport whose dialer pinned the node's key, acts as an actor of the client's (spec/actors.md §7) by a bearer secret, which is never sent on another transport.
- **Auth** (spec/wire.md §11.2) opens either: a main session's without a secret, a client session's with its own. The secret binds the session to the actor of the `clients^.0` entry whose `secret_hash` is its BLAKE3 (compared in constant time) and whose `until` has not passed. An entry counts only while the node acts as its actor and that is one of the entry's thing, which is not destroyed.
  - Error 1: any other Auth (no matching entry, a secret missing or out of place, a second one in a client session), and a Call or Sub before an Auth was answered.
  - Error 4: past `MAX_CONNS_PER_CLIENT` live sessions of one client, or `max_clients` of all.
- **End of a client session**: when its entry goes or counts no more, its `secret_hash` changes or its `until` passes. Each request is checked against these as it runs.
- **A client's roles**: every method of a client session runs as its client's actor, by that actor's roles at that time. This is the client's node's own rule: the node signs the commits as that actor, by its keys, and receivers judge that actor alone.
  - A thing the client's actor may not read, retained copies it reads aside (spec/keys.md §13 Retain), answers as one the node does not know.
  - A write it may not make is code 3; a `link` value in a write is code 8.
  - A revert needs its roles on every write it makes and everything the reverted commit touched, and names nothing it may not read (code 3).
  - Methods reaching beyond the things it may read are for main sessions only: code 3, on the node root.
- **Notifies**: a watch's Notify (spec/wire.md §11.2: filter 0) goes only where something it reads reads otherwise than last told. All of it is read at one moment, as the session's actor. What a watch is told, by Notifies and by the replies to its reads, is sent in the order it was read.
- **Write nonces**: a write carries a nonce below 2^62, from 1 per (identity, session id). A client whose connection ended dials again with its session id, sends Auth, and resends each unanswered write with bit 62 set. The node answers a nonce it remembers with its first result.
  - A node holding no outcomes for the session, as after a restart, answers a marked write it does not remember with code 12 and does not run it, until the session's next unmarked one.
- **Client connection**: a client that dials to use the client port sends no Seek, so it is shown no actor, keeps no record and is served no units.

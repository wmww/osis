# Sync transport
> Summary: The transports sync runs over: byte streams and addresses, node keys and the `peer://` URL, QUIC, `peer://` with relays and hole punching, LAN discovery, the one listening key, bounds on served connections, the unix socket and client sessions.

**Principle:** sync needs only an ordered, confidential byte stream with an authenticated peer key; nothing above this layer assumes a peer is directly reachable, on IP, or found by broadcast.

## 1. Streams and addresses
- Sync runs over any ordered, bidirectional byte stream with confidentiality and an authenticated peer key.
- A transport handshake has no deadline of its own beyond the transport's idle timeout; a node MAY close a connection whose peer sends no Hello (spec/wire.md §11.1) within a local policy bound.
- A node **address** is a transport URL plus the node's static public key; a client MUST check the node's key against it.
- **Route rank**: each connection the transport hands up carries a rank, the same at both ends, lower better: 0 a direct connection whose session protocol is `osis-lan` (a LAN listener's, §3, §4), 1 any other direct connection, 2 a relayed one (§3); a transport added later names its own. It is all sync learns of how a peer is reached (spec/sync-opens.md §1 One connection per pair). **Discovery** (§4) hands up the keys and routes it finds as dial candidates.
- **Keys and reach**: a node's dialable P2P key is separate from its signing key and published only in its `dial.0` entries (spec/sync-set.md §1), with its `peer://` URL (§3), on the things it chooses (its accounts and their profiles), for dialing only, never proof. Other nodes learn a dialable key and addresses from a link, a configured address, a connection, or the `dial.0` of a thing they read. Other addresses are never published; nodes exchange them on a connection (hole punching), or LAN discovery finds them.
- **Node keys**: a node's dialable key and its LAN transport keys are Ed25519 public keys (RFC 8032), each with a 32-byte seed as its transport secret. A client or a node dials with an ephemeral transport key per connection; a node proves the things it acts for inside the session (spec/sync-opens.md §2).

## 2. QUIC
- **`quic://host[:port]`** addresses (port 4040 when absent, an IPv6 address in brackets):
  - QUIC v1 (RFC 9000, RFC 9001) with TLS 1.3 only, ALPN `osis`, 0-RTT MUST NOT be used.
  - Both sides MUST authenticate (client authentication is mandatory) with RFC 7250 raw public keys: an RFC 8410 Ed25519 SubjectPublicKeyInfo, signature scheme `ed25519` only, no certificates.
  - The listener's key is the address key; a client's is fresh per connection.
  - SNI is ignored.
  - Each sync session (spec/wire.md §11.1) runs on a bidirectional stream the client opens; the dialer closes the connection.
  - A listener's stateless reset key (RFC 9000 §10.3) is derived from the listening secret it bound its socket under and the socket's address, and it answers a short-header packet of any connection ID it does not hold with a stateless reset.

## 3. `peer://` and relays
- **P2P transports**: a node dials another node by dialable key over a P2P transport, each named by its own address scheme; only `peer://` is defined.
- **`peer://`** nodes are dialed by dialable or LAN transport key:
  - The URL is `peer://` then items separated by single spaces, each a socket address of the node (`ip:port`, an IPv6 address in brackets) or a relay, written `<key>@<socket address>` with the relay node's dialable key as 64 lowercase hex digits. Other items are skipped, and items past the 16th; none means LAN only. No address lookup service or default relay is used.
  - A node's **`peer://` URL** lists its dialable listener at each global socket address it is bound to, then its relays. An unspecified bound address stands for the local address of each route out (IPv4, IPv6) of a family the listener serves (an unspecified IPv6 address serves both) as of when it starts listening; global means none of unspecified, multicast, IPv4 broadcast, loopback, private (10/8, 172.16/12, 192.168/16), link-local, IPv4 shared (100.64/10) and IPv6 unique-local (fc00::/7).
  - A node writes its `dial.0` entries (spec/sync-set.md §1) each time it starts listening, where they differ from what it lists. Its URL in those entries is its `peer://` URL. A dialer dials a key at the first URL it is known by, and at its others after failed dials (spec/sync-opens.md §1 Redial).
  - A link lists its sharer node's relays only, never the node's socket addresses (spec/wire.md §10).
  - A node listens on one UDP socket with QUIC as `quic://` (TLS 1.3, raw Ed25519 keys both ways, no 0-RTT, no session tickets), its key the dialable or LAN transport key. A LAN listener serves ALPN `osis-lan` only; any other serves `osis` for sessions and, when it relays, `osis-relay`. A direct dial for a session offers `osis` and `osis-lan`, so the protocol chosen is the listener's kind at both ends.
  - A dialer binds a fresh UDP socket per dial and address family its items use, and does each item's work from the socket of its family. It dials each socket address of the URL, and through each relay, at once; the first connection to complete serves the dial.
- **Relay wire**: a client connects to the relay's socket address with ALPN `osis-relay`, pinning the relay's key, and makes each request on a bidirectional stream it opens. `addr` is 18 bytes: the 16-byte IPv6 address (IPv4 as IPv4-mapped) then the be16 port of the UDP source as the relay sees it.
  - **Register**: the client sends `0x01`; the key registered is its TLS key. The relay answers `0x00 ‖ addr` (the client's) and the key stays registered while the stream and connection stay open, a later registration of the key replacing it; or it answers `0x01` (refused) and finishes the stream.
  - **Dial**: the client sends `0x02 ‖ key (32)`. The relay opens a stream on the key's registration connection that starts with the byte `0x02`, and answers `0x00 ‖ addr` (the dialer's); or, with no registration of the key it allows, answers `0x02`; or, when it cannot open that stream at once, answers `0x03` (busy). It never waits for room on a registration connection. After `0x02` or `0x03` it finishes the stream. The relay never sends a side the other's address.
  - From then on the relay forwards each side's bytes, and its finish, to the other unchanged. A stream starting with any other byte is dropped.
- **Relayed connection**: TLS 1.3 runs over the forwarded bytes as on a direct connection (the dialer is the client and pins the target's key, ALPN `osis`, raw keys, no session tickets, no early data), records exactly as RFC 8446 frames them. The plaintext starts with an `addr` from each side, which each sends before reading the other's: its own address as the relay saw it (the dialer's from its Dial answer, the target's from its Register answer). Then the plaintext is one session; a relayed connection carries no other. Its end is the TLS close_notify; forwarded bytes ending without one end it abnormally.
- **Registration streams**: a registering client lets the relay open 2048 streams at once on the registration connection, with a connection receive window at least 2048 times its stream receive window. It holds at most 1024 forwarded streams not yet serving an accepted connection (handshaking or queued), ending the oldest past that.
- **Hole punching**: on a relayed connection the target sends one UDP datagram, the single byte `0x00`, from its listening socket to the dialer's address, and the dialer dials the target's address from the socket it reached the relay from, as a direct connection. Each side uses the address the other sent only if it is unicast (not unspecified, multicast or IPv4 broadcast) with a nonzero port, and global (as a node's `peer://` URL takes it, §3) unless the relay's address it reached is not global; otherwise it neither punches nor dials, and the connection stays relayed.
- **IP consent**: any positive action toward a node (granting it a role, making, sending or following a link, holding a thing it was granted, choosing a relay) is consent to show it this node's IP address: a node exchanges addresses with every peer of a relayed connection.
- **Switching**: when a direct connection completes after a dialer began using a relayed one, it closes the relayed one and its next dial of that key uses the direct one.
- **Relaying** is a node's choice. A relay accepts registrations only of the keys it allows, and bounds per source (an IPv4 address, an IPv6 /64) the bytes per second it forwards and its share of relay connections. It sees addresses, volume and the keys dialed, never the data.

## 4. LAN discovery
LAN discovery announces nothing stable across networks or meaningful to strangers: a transport key fresh per network join, never the dialable key.
- **Joining**: a node joins anew (a fresh transport key and listener, announced at once and a few more times in its first seconds) whenever its network may have changed.
- **Announcement**: a UDP datagram to port 47380 on each address family the node has, as an IPv4 broadcast (255.255.255.255) and an IPv6 multicast to the link-local all-nodes group ff02::1 on each up interface with a link-local address, and to any further addresses configured, of exactly 44 bytes:

  | offset | size | field |
  |---|---|---|
  | 0 | 10 | `"osis lan 2"` (ASCII) |
  | 10 | 32 | transport key (this join's) |
  | 42 | 2 | listening port, big-endian: the listener's port on the datagram's family |

- **A receiver ignores**:
  - any other datagram;
  - one from a source address that cannot be on its LAN (only IPv4 loopback 127/8, private 10/8, 172.16/12, 192.168/16 and link-local 169.254/16, and IPv6 loopback, unique-local fc00::/7 and link-local fe80::/10 count; shared address space 100.64/10 does not);
  - one announcing its own transport key.
- **Dialing**: it dials every announcer, paced (local policy), at the datagram's source address (an IPv6 link-local one on the interface it arrived on) and the announced port. It need not dial a key again that it dialed earlier in its own join and still remembers; what it remembers is bounded (local policy). The address is a route to the node only once a connection through it is up (the transport authenticated the announced key). What the connection then shares is decided above this layer (spec/sync-opens.md).

## 5. One key and served connections
- **One key**: a node listens under one transport key, its dialable key, at every listener but its LAN ones (a fresh key per join) and its unix socket (a key by uid): the URLs its operator chose, its `peer://` listener. Every listener serves everything the node serves: node-to-node sync, whatever the node holds of each unit read or kept unread, and the client port (spec/wire.md §11.2 kinds 24-29), as does every connection the node dialed. A connection's `Hello` static key is the key of the listener that took it.
- **Key change**: the key changes only by hand (`rotate_peer_address`), and every listener moves to the new one. The node then writes its `dial.0` entries (spec/sync-set.md §1) for the new key, keeps no listener on the old key, closes the sessions its listeners took under it (connections dialed and those under other keys go on) and sends no notice: peers find it by those records. `rotate_peer_address` returns once every listener listens under the new key; a listener that cannot is an error it returns, never an `Ok`.
- **Served connections**: a node serves any number of connections at once and closes none it serves for their count or for sharing nothing (a dialer closes its own, spec/sync-opens.md §1 Keep or close). What it holds per connection (the transport's buffers, a peer's filter, messages held while their bodies arrive) is bounded per connection, not in total, so many connections can take a node's memory. Over all its connections it bounds, in each direction (local policy), bytes of frames received and not yet run or answered, partial ones included (past it the connection holding the most is closed), and bytes written and not taken by the transport. The latter, with the reply allowances of requests it is answering, is never passed: a connection's reply, push or own request goes only within its share of the bound and the bound's room, else the request waits, in order, and the node reads no more of that connection meanwhile; one holding nothing may take one reply past its share, in turn with others waiting for the bound's room. Once one has waited so half the requester's stall time (spec/sync-streams.md §1), the node closes connections until it fits: first those whose bytes the transport took none of while it waited, then the rest, the one holding the most first in each. A connection's share is the bound over the connections up.

## 6. Local and client sessions
- **`unix:///path`**: a path socket (never an abstract one), no TLS.
  - Each side reads the other's uid from the kernel (`SO_PEERCRED`) and accepts only its own uid.
  - A side's key for the address is BLAKE3(`"osis v1 unix peer"` ‖ be32(uid)).
  - Only a local client dials one; a node never dials a `unix://` address taken from synced data.
  - A session on it is a **main session**, acting as the thing the node's main session acts as (Auth without secret); a session on any other transport never is, whatever key it presents.
- **Client session**: a session on a keyed transport, whose dialer pinned the node's key, that sent a current bearer secret in Auth (spec/wire.md §11.2).
  - The node acts as its client thing: it signs the session's commits as its node thing, stating a path through the client thing (spec/wire.md §4 field 2), and holds them to that thing's roles itself (receivers judge the stated path, spec/validity.md §1).
  - A client's secret is never sent on another transport.
  - A client whose connection ended dials again with its session id unchanged, sends Auth, and resends each write that had no answer, marking it (Write nonces, below).
- **Auth** (spec/wire.md §11.2): answered Reply `[0, []]`.
  - A main session sends Auth without a secret.
  - A client session sends it with its bearer secret, which binds the session to the client's thing of the `clients^.0` entry whose `secret_hash` is its BLAKE3, compared in constant time, `until` not passed.
  - Any other Auth is answered Error 1: no matching entry, no secret on a keyed transport, a secret on the unix transport, a second Auth of a client session.
  - Past `MAX_CONNS_PER_CLIENT` authenticated sessions of one client, or `max_clients` of all clients: Error 4. An ended session counts toward neither.
  - A Call or Sub before an Auth answered by Reply is answered Error 1.
- **End of a client session**: it ends when its entry goes, its `secret_hash` changes or its `until` passes. Each request is checked at the time it runs and does not run if any of those holds.
- **A client's roles**: every method of a client session runs as its client's thing, by that thing's roles at that time; a main session runs every method as its node.
  - A thing the client's thing may not read (spec/sync-judgement.md §1, and not a kept copy it reads, spec/keys.md §16 Retain) answers every method as a thing the node does not know.
  - A write it may not make is code 3, a `link` value anywhere in its write code 8.
  - A revert needs its roles on every write it makes and on everything the reverted commit touched, and lists nothing it may not read (code 3).
  - Methods carrying state beyond a thing it may read are for main sessions only, code 11 otherwise.
  - This is the client's node's own rule, not a validity rule: receivers judge its commits along the paths they state (spec/permissions.md §1 Path, spec/validity.md §1), whatever the client was allowed.
- **Notifies**: a Notify of a value filter (spec/wire.md §11.2: filters 0-3 and 7) goes only when its value reads otherwise than the last one sent (an error read always goes); every Notify is read as the session's thing when it is sent.
- **Write nonces**: a write's nonce is below 2^62, from 1 per (identity, session id).
  - A client resending a write it had no answer to sets bit 62.
  - A node that holds no write outcomes for that session answers such a write code 12 and does not run it, as it does every later marked write it does not remember until the session's next unmarked one.
  - One that holds them answers a nonce it remembers with its first result.
  - A session's write outcomes do not outlive the node process.
- **Client connection**: a connection a node or a local client dials to use another node's client port sends no Prove: it proves nothing, keeps no record and opens nothing (spec/sync-opens.md §2-§3), and its Notifies (kind 29) are the dialer's alone.
- **Source**: a thing read and written through a node one is a client of: spec/sync-set.md §4.

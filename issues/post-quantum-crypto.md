# Post-quantum transport
> Summary: Move QUIC and TLS 1.3 from Ed25519 and `ring` to X25519MLKEM768 and ML-DSA-65 raw public keys, pinned by their hash (vision/crypto.md). Signing, sealing and tids are done.
> Priority: normal
> Tags: security, crypto, transport, spec

Transport keys and key exchange are classical (spec/sync-transport.md §1, §2). `rustls`'s `aws-lc-rs` provider has both algorithms and builds for every target of ours, Android included, without cmake. Pin the 32-byte hash of the transport public key in `peer://` URLs, relay messages, `dial.0`, links and LAN announcements, and check it in the handshake.

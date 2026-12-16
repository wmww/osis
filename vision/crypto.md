# Crypto
The osis permissions system is built on post-quantum cryptography.

## Standards
- Hash: BLAKE3 (256-bit)
- Symmetric encryption: XChaCha20-Poly1305
- Asymmetric encryption: X25519 + ML-KEM-768
- Signing: ML-DSA-65
- Transport: TLS 1.3 (over QUIC) using post-quantum standards

We're likely to migrate to new crypto standards in the future.

## Key actor
Key actors are asymmetric signing+sealing keys that can be granted roles on things and receive sealed secrets. A node generates a single key actor for use as the admin of its node root.

## Read key
Each thing has a symmetric read key which is used to encrypt/decrypt the deltas that apply to its aspects.

### Derived read key
When a thing is created with a thing actor as its only admin its read key is derived from that of its mint admin and its tid. In this state its read key auto-rotates when its mint admin's key rotates.

### Sealed read key
Various events (additional roles being granted on a thing, it becoming an actor, etc) may cause a thing's read key to be promoted to a sealed key. A sealed key is attached to the thing and sealed to actors that have been granted ≥read on it. A thing may never go back from sealed key to derived key. Things with sealed and derived keys should generally be indistinguishable at the API level.

## Rotation
Read keys must rotate when any role grant ≥read is revoked, an actor is lowered below read, a grant without history is made or any actor with a role ≥read (direct or indirect) rotates its read keys. An admin or writer can rotate, a reader or below can't. Rotating doesn't re-encrypt old data, but old data is no longer synced to nodes that only know old secrets.

## Sealing keys
Thing actors have asymmetric keys derived from their read keys. This allows them to receive sealed read keys of things with roles granted to them. Anyone with ≥read on the actor may derive the private key, thus decrypt the sealed keys sent to it.

## Commit
A commit is signed by a key actor. For each thing touched by the commit, an actor path from the commit-signing key actor to the thing the delta applies to authorizes the write.

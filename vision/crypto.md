# Crypto
The osis permissions system is built on post-quantum cryptography.

## Standards
- Hash: BLAKE3 (256-bit)
- Symmetric encryption: XChaCha20-Poly1305
- Asymmetric encryption: X25519 + ML-KEM-768
- Signing: ML-DSA-65
- Transport: TLS 1.3 (over QUIC) using post-quantum standards

We're likely to migrate to new crypto standards in the future.

## Data key
Each thing has a symmetric data key which is used to encrypt/decrypt the deltas that apply to its aspects.

### Derived data key
When a thing is created its data key is derived from that of its mint admin's read key and its tid. In this state its data key auto-rotates along with its mint admin's key.

### Sealed data key
Various events (eg additional roles being granted on a thing) may cause a thing's data key to be promoted to a sealed key. A sealed data key (encrypted to the read acting key of actors granted ≥read on it) syncs with the thing. A thing may never go back from sealed key to derived key. Things with sealed and derived keys should generally be indistinguishable at the API level.

### Data key rotation
Data keys must rotate when any role grant ≥read is revoked, an actor is lowered below read, a grant without history is made or any actor with a role ≥read rotates its acting keys. An admin or writer can rotate, a reader or below can't. If a node rotating an actor's keys only has read, the next writing node to the thing notices and rotates the data keys before the next write. Rotating data keys doesn't re-encrypt old data, but old data is no longer synced to nodes that only know old secrets.

## Acting keys
Actors have asymmetric acting keys. Owned actors have one key for admin, write and read each, and they can rotate. Freestanding actors have a single key serve all roles, and it's permanent.

### Succession
Each rotation of an owned actor's acting keys is called a succession. Each succession after the first explicitly follows one or more previous successions ("or more" to enable joining concurrent successions). The private keys of the current succession (along with all historical read keys for old data) sync with the actor's owning thing, encrypted to the respective acting keys of the actors it grants roles to. When a role change or key rotation means an actor's keys should no longer be accessible to an actor they were previously accessible to, the node that made the change creates a new succession for the actor, and recursively rotates data keys/acting keys for all affected things/actors it syncs and has permission to.

There are three types of successions:
- __Admin:__ signed by an admin key, rotates all keys, only needed when an admin is revoked/lowered or rotates its admin keys.
- __Write:__ signed by a write key, rotates read + write keys, used when a writer is revoked/lowered or rotates its write keys.
- __Read:__ also signed by a write key (read keys cannot create successions), rotates only read key, used to cheaply revoke a reader/respond to rotated read keys.

## Actor path
Each delta is authorized by an actor path, a chain of signatures connecting an initial freestanding actor to the affected thing via actors with roles. The path is onion-wrapped, such that nodes can only follow it up for as long as they have read access to the relevant actor owning things.

## Path keys
A path key allows cheaply using the same actor path across many commits. There is a different path key per-path (including the end thing), but generally that means they are per-node-per-thing. Path keys sync with the end thing. Once created and attached to a thing, a path key may sign an arbitrary number of commits for as long as the keys along the path are valid. Path keys are encrypted with the thing's data key, and not used for role commits/successions.

## Commit
A commit must be signed by an appropriate actor path, or a path key representing one. Commits may be signed by multiple paths (allowing them to touch multiple things which grant to different actors) but a specific path authors each delta.

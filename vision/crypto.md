# Crypto
The osis permissions system is built on post-quantum cryptography.

## Standards
- Hash: BLAKE3 (TODO: how many bits?)
- Symmetric encryption: TODO
- Asymmetric encryption: TODO
- Signing: TODO

## Key actor
Key actors are asymmetric signing+encryption keys that can be granted roles on things and receive boxed secrets. A node generates a single key actor for use as the admin of its node thing.

## Read key
Each thing has a symmetric read key which is used to encrypt/decrypt the deltas that apply to its aspects.


### Derived read key
When a thing is created with a thing actor as its only admin its read key is derived from that of its mint admin and its tid. In this state its read key auto-rotates when its mint admin's key rotates.

### Boxed read key
Various events (additional roles being granted on a thing, it becoming an actor, etc) may cause a thing's read key to be promoted to a boxed key. A boxed key is attached to the thing and boxed to actors that have been granted >=read on it. A thing may never go back from boxed key to derived key. Things with boxed and derived keys should generally be indistinguishable at the API level.

## Rotation
Read keys must rotate when any role grant >=read is removed, an actor is lowered below read, a grant without history is made or any actor with an indirect role rotates its read keys. Each key rotation is called an epoch. An admin or writer can rotate, a reader or below can't. Rotating doesn't re-encrypt old data, but old data is no longer synced to nodes that only know old secrets.

### Actor keys
Thing actors have asymmetric keys derived from their read keys. This allows them to receive boxed read keys of things with roles granted to them. Anyone with >=read on the actor may derive the private key, thus decrypt the boxed keys sent to it.

## Commit
A commit is signed by a key actor. For each thing touched by the commit there is an actor chain that authorizes it, from the commit-signing key actor to the thing the delta applies to.

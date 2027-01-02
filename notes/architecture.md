# Architecture
> Summary: How the code is divided: the crates and their layers, the boundaries nothing reaches around, error classes, rules every crate keeps, the list of allowed dependencies and why each is there, conventions.

What shape core should be brought to: issues/core-structure.md.

## 1. Crate map
One workspace. `core/base` is the crate `osis-base`, and so on. A crate depends only on crates of lower layers. A new crate needs a line here.

| layer | crate | contents | its note |
|---|---|---|---|
| 0 | `osis-base` | values, canonical CBOR, ids, time, limits, chunking, hashing, `memo` (stamps and memos), `costs` | notes/data-model.md |
| 1 | `osis-crypto` | primitives, key derivation, signing as an actor, sealing, wraps | notes/crypto.md |
| 1 | `osis-crdt` | merge encodings, deltas, join, read, diff, paging | notes/crdt.md |
| 1 | `osis-perm` | the role rules over an abstract held set: grant-write records, never commit headers | notes/perm.md |
| 1 | `osis-transport` | `Transport`: QUIC, P2P, LAN discovery, the unix socket, the in-process test net | notes/networking.md |
| 2 | `osis-schema` | the schema language, types, core's own aspects | notes/data-model.md, notes/versioning.md |
| 3 | `osis-commit` | commit header and blob, signatures, builder, verification, chunk trees | notes/crdt.md |
| 3 | `osis-keys` | who can open a thing's data key: what counts, current, due, sealing, history, floors | notes/keys.md |
| 4 | `osis-blob` | blob wraps, stamps, links, large values | notes/sync-reasons.md |
| 5 | `osis-store` | storage backends, the encrypted store, its tables; some tables only sync uses | notes/local-store.md |
| 5 | `osis-proto` | the bytes of the protocol between nodes; no session | notes/sync-reasons.md |
| 7 | `osis-engine` | the node's local state; `peer`, through which tests hand it packages | notes/engine.md |
| 8 | `osis-sync` | sync as one step from inputs to outputs, and its tokio driver | notes/sync.md |
| 9 | `osis` | the public API | notes/api-implementation.md |
| 10 | `osis-cli` | the binary `osis`, and what another tool over osis shares with it | notes/cli.md |
| 11 | `osis-chat-cli` | the binary `osis-chat` | notes/chat.md |
| 10 | `osis-vectors`, `osis-bench` | conformance vectors; benches and size budgets | |
| - | `crdt-model`, `roles-model`, `whose-model`, `actor-model` | reference models, only ever dev-dependencies | |

Over the API sit `osis-account`, `osis-chat` and `osis-undo` (`libs/`), and the GUI: `osis-kit`, `osis-app`, `osis-android` (notes/app.md). They reach core only through `osis`. `core/test/fuzz` is a workspace of its own, and `core/test/tla` holds TLA+ models.

## 2. Fixed abstractions
Each is a trait with an in-memory version in the same crate for tests. Nothing above reaches around them.
- **Sync vs async**: every crate but transport, sync's driver and osis is synchronous, does no I/O of its own, starts no threads, and takes randomness and time (`Clock`) as parameters. That is what makes tests deterministic and a browser build possible.
- **`Backend`** (store): a transactional map of opaque bytes and a blob area. It never sees plaintext. All else talks to `Store`, the encrypted layer above it. Sync keeps the ciphertext it serves in a `Store` of its own with a key of its own, so a node serving a unit it also reads keeps no deleted wrap it could open.
- **`Transport`**: dials and listens, giving confidential streams with the peer's authenticated key. Nothing in proto or sync names QUIC.
- **Sync is sans-I/O**: run by exactly two drivers, tokio's and the test harness's (notes/sync-driver.md).
- **`View`**: what a writer's schema can type of a value, for the diff (spec/crdt.md §9). **`PageSink`, `PageSource`, `BlobFetch`**: pages and chunks of large values, written and read by link.
- **`Store`** (osis-perm): the delta facts perm asks of the engine. osis-keys takes plain facts.
- **The engine tells of fires alone**, after a transaction is durable, outside its locks. All else is read from a view, and followed by what it was read from (notes/committed-views.md, What listens).

## 3. Errors and pervasive rules
Three error classes, in every crate's `Error` (`osis_base::ErrorClass`):
- **BadInput**: bytes from a peer or the store break the format or a rule. Reject them, never store them.
- **Parked**: this build cannot read it (an unknown version, field or suite). Keep and pass on the bytes, and look again after an upgrade (spec/versioning.md §2). An unknown CBOR tag is no error: parking happens where a typed read fails.
- **Local**: storage, I/O or a bug. Tell the app, never blame a peer.

Rules:
- **No panics on data.** The lints deny `unwrap`, `expect`, `panic` and indexing outside tests. Every decoder takes limits and is fuzzed. Arithmetic on a peer's numbers is checked.
- **Errors are written by hand** through `osis_base::impl_error!`. Only the CLI uses `anyhow`.
- **Nothing correct depends on a notification.**
- **Secrets** wipe themselves, print redacted and never go into logs or errors.
- **No unsafe code**, but one call on Android.
- **Build cost**: compile and test time hold agents up most, so crates are narrow, and a heavy dependency sits only in the crate that needs it. There are almost no features (notes/build.md, Feature unification).

## 5. Dependency allowlist
Each external crate has a line here; `tools/policy.py` checks it. No serde, no CBOR crate, no parser generator and no proc macros of our choosing in core. Features are in Cargo.toml.

Crypto:
- `blake3`: the only hash.
- `ml-dsa` (RustCrypto): ML-DSA-65 signatures. No unsafe code, no audit; held to NIST's vectors (notes/crypto.md, Crates).
- `x25519-dalek`: key agreement.
- `libcrux-ml-kem`: ML-KEM-768 (why this one: notes/crypto.md, Crates).
- `chacha20poly1305`: encryption.
- `zeroize`, `subtle`: wiping and constant-time comparison.
- `rand_core` 0.10: the injected random generator's trait, at the version all of these use. `getrandom`: the system's randomness.

Storage and state:
- `redb`: the file backend. Pure Rust, where SQLite would bring C. It holds only ciphertext, so it never has to erase.
- `rustix`: drops a file's cached pages before an open (notes/local-store.md).
- `imbl`: persistent maps, so a mark is a clone (notes/committed-views.md). `equivalent`: lookups in them without building a key.

Network:
- `quinn`: QUIC. `rustls`: TLS with raw public keys. `aws-lc-rs`: its provider, C and assembly, with the post-quantum key exchange and signatures (notes/networking.md, Handshake).
- `tokio`: the drivers' runtime, never in store or engine paths.
- `socket2`: LAN sockets, for options std cannot set before binding.

Command line:
- `clap`: parsing and help. `anyhow`: errors. `signal-hook`: a clean stop without unsafe code.

GUI only:
- `masonry`, `masonry_winit`: widgets and windows, pinned and patched (notes/app.md, Toolkit).
- `jiff`: civil time and time zones.
- `jni`, `ndk`, `pollster`, `log`, `android_logger`, `tracing-subscriber`: Android (notes/android.md).

Tests:
- `proptest`: property tests.
- `mimalloc`: the allocator of the costliest test binaries, 4 to 9% fewer instructions. Never in a product build.
- `libfuzzer-sys`, `arbitrary`: fuzzing, outside the workspace.

Feature pins, so that core builds and GUI builds share compiled code (notes/build.md). Already in the tree, and unused unless said:
- `rand`, `chacha20`, `crypto-common`, `hybrid-array`, `cc`, `libc`, `bitflags`, `num-traits`, `tracing-core`, `bytemuck`, `syn`, `regex-syntax`.
- `tracing` is also used for logs about connections.

## 6. Conventions
- A crate's root has a doc comment naming its layer and notes, `#![forbid(unsafe_code)]`, and `[lints] workspace = true` in its Cargo.toml.
- `format` constants are marked `fixed`, with their spec section. A wire choice the spec leaves open sits behind one constant or function marked `provisional`.
- One integration test binary per crate (notes/testing.md, Conventions): a second one costs a whole link. Each module starts with the `allow` line its neighbours have, since clippy's exemption for tests covers only test functions.

# Architecture
> Summary: How the code is divided: the crates and their layers, the boundaries nothing reaches around, error classes, rules every crate keeps, the list of allowed dependencies and why each is there, conventions.

What shape core should be brought to: issues/core-structure.md.

## 1. Crate map
One workspace. `core/base` is the crate `osis-base`, and so on. A crate depends only on crates of lower layers. A new crate needs a line here.

| layer | crate | contents |
|---|---|---|
| 0 | `osis-base` | values, canonical CBOR, ids, time, limits, chunking, hashing, `memo` (stamps and memos), `costs` |
| 1 | `osis-crypto` | primitives, key derivation, key actors, sealing, wraps, the challenge by which a peer shows it reads an actor |
| 1 | `osis-crdt` | merge encodings, deltas, join, read, diff, paging |
| 1 | `osis-perm` | the role rules over an abstract held set |
| 1 | `osis-transport` | `Transport`: QUIC, P2P, LAN discovery, the unix socket, the in-process test net |
| 2 | `osis-schema` | the schema language, types, core's own aspects |
| 3 | `osis-commit` | commit header and blob, signatures, builder, verification, chunk trees |
| 3 | `osis-keys` | who can open a thing's read key: what counts, current, due, sealing, history, floors |
| 4 | `osis-blob` | blob wraps, stamps, links, large values |
| 5 | `osis-store` | storage backends, the encrypted store, its tables; some tables only sync uses |
| 5 | `osis-proto` | the bytes of the protocol between nodes; no session |
| 7 | `osis-engine` | the node's local state (notes/engine.md); `peer`, through which tests hand it packages |
| 8 | `osis-sync` | sync as one step from inputs to outputs (notes/sync.md), and its tokio driver |
| 9 | `osis` | the public API |
| 10 | `osis-cli` | the binary `osis`, and what another tool over osis shares with it |
| 11 | `osis-chat-cli` | the binary `osis-chat` |
| 10 | `osis-vectors`, `osis-bench` | conformance vectors; benches and size budgets |
| - | `crdt-model`, `roles-model` | reference models, only ever dev-dependencies |

Over the API sit `osis-account` and `osis-chat` (`libs/`), and the GUI: `osis-kit`, `osis-app`, `osis-android`. They reach core only through `osis`. `core/test/fuzz` is a workspace of its own, and `core/test/tla` holds TLA+ models.

`osis-perm` takes abstract grant-write records, never commit headers. The engine calls nothing of sync's.

**The note for each crate**: schema notes/data-model.md and notes/versioning.md; crypto notes/crypto.md; keys notes/keys.md and its module docs; crdt and commit notes/crdt.md; perm notes/perm-paths.md; store notes/local-store.md; blob and proto notes/sync-reasons.md; transport notes/networking.md; engine notes/engine.md; sync notes/sync.md; osis notes/api-implementation.md; cli notes/cli.md; kit and app notes/app.md.

## 2. Fixed abstractions
Each is a trait with an in-memory version in the same crate for tests. Nothing above reaches around them.
- **Sync vs async**: every crate but transport, sync's driver and osis is synchronous, does no I/O of its own, starts no threads, and takes randomness and time as parameters. That is what makes tests deterministic and a browser build possible.
- **`Backend`** (store): a transactional map of opaque bytes and a blob area. It never sees plaintext. All else talks to `Store`, the encrypted layer above it.
  - Sync keeps the ciphertext it serves in a `Store` of its own with a key of its own. So a node serving a unit it also reads keeps no deleted wrap it could open.
- **`Transport`**: dials and listens, giving confidential streams with the peer's authenticated key. Nothing in proto or sync names QUIC.
- **Sync is sans-I/O**: one step from inputs to outputs, run by exactly two drivers, tokio's and the test harness's (notes/sync-driver.md).
- **`Clock`** and the random generator are passed in, never global.
- **`View`**: what a writer's schema can type of a value, for the diff (spec/crdt.md §9).
- **`PageSink`, `PageSource`, `BlobFetch`**: pages and chunks of large values, written and read by link.
- **`HeldSet`**: the questions perm asks of the engine. **`World`**: the facts osis-keys reads. Neither crate holds state.
- **Engine events** go out after a transaction is durable, outside its locks. The API builds its watches on them.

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

## 4. Build cost
Compile and test time hold agents up most. So crates are narrow, and a heavy dependency sits only in the crate that needs it: quinn and tokio in transport, redb in store, ML-KEM in crypto. There are almost no features, since one turned on anywhere is on everywhere (notes/build.md, Feature unification). When tests run: notes/testing.md.

## 5. Dependency allowlist
Each external crate has a line here; `tools/policy.py` checks it. No serde, no CBOR crate, no parser generator and no proc macros of our choosing in core. Features are in Cargo.toml.

Crypto:
- `blake3`: the only hash.
- `ed25519-dalek`: signatures (`verify_strict` and our own check that keys are canonical). `curve25519-dalek`: low-order points, in tests. `x25519-dalek`: key agreement.
- `libcrux-ml-kem`: ML-KEM-768. Formally verified, and its key generation and encapsulation take plain bytes, unlike RustCrypto's.
- `chacha20poly1305`: encryption. `chacha20`: the bare stream, used only by the shredding tests.
- `zeroize`, `subtle`: wiping and constant-time comparison.
- `rand_core` 0.6: the injected random generator, at the version the dalek crates use.

Storage and state:
- `redb`: the file backend. Pure Rust, where SQLite would bring C. It holds only ciphertext, so it never has to erase.
- `rustix`: drops a file's cached pages before an open (notes/local-store.md).
- `imbl`: persistent maps, so a mark is a clone (notes/committed-views.md). `equivalent`: lookups in them without building a key.

Network:
- `quinn`: QUIC (why: notes/networking.md). `rustls`: TLS with raw public keys. `ring`: its provider; it compiles some C, but `aws-lc-rs` needs cmake.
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
- `rand`, `libc`, `bitflags`, `num-traits`, `tracing-core`, `bytemuck`, `syn`, `regex-syntax`.
- `tracing` is also used for logs about connections.

## 6. Conventions
- A crate's root has a doc comment naming its layer and notes, `#![forbid(unsafe_code)]`, and `[lints] workspace = true` in its Cargo.toml.
- `format` constants are marked `fixed`, with their spec section. A wire choice the spec leaves open sits behind one constant or function marked `provisional`.
- One integration test binary per crate: `tests/it/main.rs` with a module per area. A second one costs a whole link. Each module starts with the `allow` line its neighbours have, since clippy's exemption for tests covers only test functions.

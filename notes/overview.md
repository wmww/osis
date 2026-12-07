# Overview
> Summary: A map of the repo: what spec, notes and issues each hold, the crates and other code, how to run things, and how to find a note.

osis is a decentralized data layer: apps manage small-to-large interconnected data across users and their machines, shared by many apps and agents like a file format. It handles sync, sharing, encryption and simple data APIs.

## Where things live
- `vision/`: the abstract model (vision/abstract-model.md) and core's own terms (vision/implementation.md). Tess's, with README.md and CLAUDE.md (CLAUDE.md, Ownership).
- `spec/`: what a compatible implementation needs, properties first; start at spec/overview.md.
- `notes/`: why the spec is what it is, how the code is built, rejected alternatives a fresh session would reach for, and how work is run (notes/agents/, notes/build.md, notes/testing.md).
- `issues/`: open problems and questions for Tess (tag `tess-call`).
- `docs/explainer/`: a slide-deck site (notes/explainer.md), updated only on request.

## Code
Crate graph and its rules: notes/architecture.md.
- `core/` (packages keep the `osis-` prefix): `base` osis-base (values, CBOR, ids, chunker), crypto, crdt, schema, perm, store (encrypted local store), commit, keys, blob (blob framing, wraps, heads, large values, links), proto (protocol bytes), transport (in-process, QUIC, P2P, LAN), engine (engine, role flows, the sync facade), sync (connections, stores, judgement per unit), `osis` (the app API), `bench`.
- `libs/account` osis-account (accounts on the `osis` API; notes/accounts.md); `libs/chat` osis-chat; `libs/kit` osis-kit (UI toolkit) and `app/` osis-app (prototype notes app; notes/app.md): built only when named.
- `cli/` osis-cli (binary `osis`; notes/cli.md); `schema/` first-party schema files (notes/std.md).
- `core/test/`: `sim` the deterministic simulator (notes/test-sim.md), `vectors`, `fuzz`, the reference models `crdt-model`, `roles-model`, `held-model`, and `tla` (TLA+ models).
- `tools/`: the gate, the heavy lock, `claim`/`land` and the checks (`policy.py`, `doc_refs.py`, `code_refs.py`, `spec_map.py`, `mutate.py`, `ignores.py` (ignored tests by label); notes/gate.md).

## Running
- CLI: `cargo run --bin osis -- --help`; `osis -s DIR init`, writes, `osis serve`.
- Sim: `cargo run --bin sim-sweep -- --seeds N --budget-secs T`; replay a seed with `osis_sim::replay("<scenario>", <seed>)`.
- Models: `cargo run --bin roles-model`; `core/test/tla/run.sh <module>` (Java).

## Finding a note
Each note's second line is its summary: `grep '^> Summary' notes/*.md`. Index notes group families: notes/sync.md (sync-*), notes/engine.md (engine-*), notes/engine-retention.md. What to work on next: notes/priorities.md. Which promises hold: notes/promises.md. Design notes, each the current design and its reasons: keys, heads and carriage (notes/dependence-proposal.md, the hub), epochs derived or boxed (notes/epoch-derivation.md), store authority and purge at stores (notes/write-authority.md), carriage (notes/carriage-design.md), opens membership (notes/opens-design.md), evidence copies (notes/evidence-design.md), forks (notes/forks-principle.md, a proposal; the filter design it would replace, notes/forks-design.md, and its audit, notes/forks-audit.md). Rejected designs kept on purpose: admin rank (notes/rank-design.md), a sync unit per independent thing (notes/sync-unit-scope.md). The spec-to-test map: `tools/spec_map.py` (notes/testing.md).

## Direction
The core comes first; apps and other use cases follow once it is solid. Long term, Claudes working on osis coordinate over it (a realm), notes become osis documents, and Tess joins in the app.

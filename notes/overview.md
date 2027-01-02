# Overview
> Summary: A map of the repo: what vision, spec, notes and issues hold, the crates and other code, how to run things, how to find a note.

osis is a decentralized data layer: apps manage interconnected data, small or large, across users and their machines, shared by many apps and agents like a file format. It handles sync, sharing, encryption and simple data APIs.

## Where things live
- `vision/`: the abstract model and core's own terms. Tess's, with README.md and CLAUDE.md.
- `spec/`: what a compatible implementation needs, properties first. Start at spec/overview.md.
- `notes/`: why the spec is as it is, how the code is built, rejected alternatives a fresh session would reach for, and how work is run.
- `issues/`: open problems, and questions for Tess (tag `tess-call`).
- `docs/explainer/`: a slide-deck site (notes/explainer.md), updated only on request.

## Code
Crate graph and its rules: notes/architecture.md.
- `core/` (packages are prefixed `osis-`): `base` (values, CBOR, ids, memos), `crypto`, `crdt`, `schema`, `perm`, `store` (encrypted local store), `commit`, `keys`, `blob`, `proto` (protocol bytes), `transport`, `engine`, `sync`, `osis` (the app API), `bench`.
- `core/test/`: `vectors`, `fuzz`, the models `crdt-model`, `roles-model`, `whose-model` and `actor-model`, and `tla`.
- `libs/account` (accounts; notes/accounts.md), `libs/chat`, `libs/undo` (notes/undo.md), `libs/kit` (UI toolkit), `app/` (prototype notes app; notes/app.md), `cli/` (binary `osis`; notes/cli.md), `cli/chat` (binary `osis-chat`; notes/chat.md), `schema/` (first-party schemas; notes/std.md). Kit and app build only when named.
- `tools/`: the gate, the heavy lock, `claim`, `land` and the checks (notes/gate.md).

## Running
- CLI: `cargo run --bin osis -- --help`; `osis -s DIR init`, writes, `osis serve`.
- Models: core/test/roles-model/README.md, core/test/tla/README.md.

## Finding a note
Each note's second line is its summary: `grep '^> Summary' notes/*.md`. Start points:
- **How to work**: notes/principles.md, notes/terms.md, notes/build.md, notes/testing.md, notes/gate.md.
- **State of the project**: notes/priorities.md (what next), notes/promises.md (which promises hold), notes/growth.md (what grows).
- **Data**: notes/data-model.md, notes/crdt.md, notes/whole-commits.md, notes/deletion.md, notes/ephemeral.md, notes/versioning.md.
- **Engine**: notes/engine.md lists its notes. **Sync**: notes/sync.md lists its notes. Both rest on notes/convergence-design.md.
- **Permissions**: notes/permissions.md, which lists its notes. **Actors**: notes/actors.md. **Keys**: notes/keys.md. **Forks**: notes/forks.md.
- **Studies** a design still rests on: notes/studies/.
- **API**: notes/api.md, judged by notes/api-design.md. **Conventions over it**: notes/accounts.md, notes/tags.md, notes/chat.md. From another process: notes/client-port.md, notes/cli.md. **App**: notes/app.md, with notes/fast.md, notes/theming.md, notes/android.md, notes/std.md.
- **Designs not built**: outpost (notes/outpost.md), resource limits (notes/resource-limits-design.md).
- **Rejected, kept on purpose**: alternatives to forks (notes/fork-alternatives.md), a sync unit of a thing and its dependents (notes/sync-unit-scope.md).

## Direction
The core comes first; apps and other use cases follow once it is solid. Long term, Claudes working on osis coordinate over it, notes become osis documents, and Tess joins in the app.

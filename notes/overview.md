# Overview
> Summary: A map of the repo: where things live, the code, which notes to read for which job, where a new fact belongs, and the direction.

osis is a decentralized data layer: apps manage interconnected data, small or large, across users and their machines, shared by many apps and agents like a file format. It handles sync, sharing, encryption and simple data APIs.

## Where things live
- `vision/`: the abstract model and its terms. Tess's, with README.md and CLAUDE.md.
- `spec/`: what a compatible implementation needs, properties first. Start at spec/overview.md.
- `notes/`: why the spec is as it is, how the code is built, what was tried and fell, and how work is run.
- `issues/`: open problems, and questions for Tess (tag `tess-call`).
- `docs/explainer/`: a slide-deck site, plain HTML and modules (`python3 -m http.server -d docs/explainer`). It describes the design, lags the spec, and is updated only on request.

**Spec and code are of today's rules on actors, roles, forks and snapshots. The rules to come are in issues/design-pass.md and core/test/actor-model/README.md**, and what is built on today's goes with them.

## Code
Crate graph and its rules: notes/architecture.md.
- `core/` (packages are prefixed `osis-`): `base` (values, CBOR, ids, memos), `crypto`, `crdt`, `schema`, `perm`, `store` (encrypted local store), `commit`, `keys`, `blob`, `proto` (protocol bytes), `transport`, `engine`, `sync`, `osis` (the app API), `bench`.
- `core/test/`: `vectors`, `fuzz`, the models `crdt-model`, `roles-model` and `actor-model`, and `tla`.
- `libs/account`, `libs/chat`, `libs/undo`, `libs/kit` (UI toolkit), `app/` (prototype notes app), `cli/` (binary `osis`), `cli/chat` (binary `osis-chat`), `schema/` (first-party schemas). Kit and app build only when named.
- `tools/`: the gate, the heavy lock, `claim`, `land` and the checks (notes/gate.md).
- To try it: `cargo run --bin osis -- --help`; `osis -s DIR init`, writes, `osis serve`.

## What to read for a job
Everybody: notes/agents/common.md, vision/, notes/terms.md. What is next: notes/priorities.md. Each note's second line is its summary: `grep '^> Summary' notes/*.md`.

| job | read |
|---|---|
| to design anything | notes/principles.md, notes/arbitrary-values.md, notes/promises.md (which promises hold), notes/growth.md (what grows) |
| actors, roles, revokes, forks | notes/permissions.md first: it says what comes after. Then notes/impossible.md, notes/forks.md, notes/keys.md, notes/links.md |
| the same, in today's code | notes/perm.md |
| the engine | notes/engine.md, which lists its notes |
| sync, or peers | notes/sync.md, which lists its notes; notes/networking.md |
| why nodes come to hold alike | notes/convergence-design.md |
| values, merging, schemas | notes/data-model.md, notes/crdt.md, notes/versioning.md, notes/decode-bounds.md |
| deleting, history, ephemeral data | notes/deletion.md, notes/engine-retention.md, notes/ephemeral.md |
| how commits travel, what things cost | notes/whole-commits.md, notes/thing-cost.md |
| the store on disk | notes/local-store.md, notes/engine-store.md |
| cryptography | notes/crypto.md |
| the public API | notes/api-design.md, notes/api.md, notes/listeners.md, notes/api-implementation.md, notes/notifications.md; from another process notes/client-port.md |
| command lines | notes/cli.md, notes/chat.md |
| accounts, realms and tags, undo, first-party schemas | notes/accounts.md, notes/tags.md, notes/undo.md, notes/std.md |
| the app | notes/app.md, notes/fast.md, notes/theming.md, notes/android.md |
| tests | notes/testing.md, which lists its notes |
| building and landing | notes/build.md, notes/gate.md |

Studies (notes/studies/) are of questions that are open, or whose answer is not built yet. One goes once its answer is in the design and the code.

## Where a new fact belongs
- What an implementation has to do: spec/. Why, and what was tried in its place: the note of the area.
- **Why something cannot be had, in roles, keys, revokes or deletion: notes/impossible.md**, with the smallest story.
- How a module works: its own doc comment. What a command does: its help.
- What is wrong or open: an issue. What one run measured: the commit message.

## Direction
The core comes first; apps and other uses follow once it is solid. Long term, Claudes working on osis coordinate over it, notes become osis documents, and Tess joins in the app.

**Outpost**, an idea discussed with Tess, nothing built: a program that shows machines as osis data and runs commands on them, for orchestrating agents. Whoever may command a machine sees all of it. Requests are signals fired at the machine's thing; each one taken is a thing that the program alone writes, with its state and output, so nothing runs twice. A design that was begun: outpost.md in notes/ at `c0b144735b`.

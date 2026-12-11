# Sync: the engine's facade
> Summary: `osis_engine::sync`, the one surface sync reads the engine through: what sealing passes on, per-key rows, the engine's parking place and blob waits, certificate bodies and blobs, engine tables kept for sync.

Spec: spec/sync.md and its area files. The memo layer: notes/engine.md, Derived values. Each call's contract is its rustdoc in `core/engine/src/sync/`.

**Principle**: the engine owns plaintext and judgement, sync ciphertext and peers; sync reads the engine only here, and the engine calls nothing of sync's (no hook, callback or queue sync must drain). Sync never reads `Core`, `ix`, `Tx` or commit `Meta`; the engine does not depend on osis-proto. Every value call is a memo or reads stamped rows, so a module reading it inside its `Effects` settle depends on exactly what the engine read. `Engine::follow` refreshes them once per settle round, never inside a transaction (a `Tx` holds the `Core` alone).

## Sealing (spec/keys.md §17 Passing on; the rule's invariant: `per_unit/opened.rs`)
- `seal_body(s, c, held, rng)` is the only fresh encryption of a body: a copy by `seal_to`, else `Engine::seal` with the sections of every held genuine shared blob of `c`, wrapped by `wrap_secret`. `rewrap` (a held blob logged verbatim under another unit) wraps the same way. `may_log` (spec/sync-judgement.md §3 Loggable) is true exactly where one of them would pass the body on; a section carries no header, so the header's gate is the wrap's alone and a commit on n things is judged in O(n).
- `held` is the blobs whose bytes the sync store holds under an entry of a unit carrying `c`: an engine row of a blob whose bytes left counts for nothing. Approximation: unopened parts of a held section are not asked of `wrap_secret` (only a rotation's unopened `secrets.0` could change the wrap epoch).
- `wrap_secret` gives nothing under a read epoch blocked here (spec/keys.md §11 Blocked; `wrap_blocked`, kept per (thing, walk) so a role change re-judges only what it blocks): sync logs once a rotation covers the departure. Rejected: sealing each section under the epoch it opened under (safe too, Reseal.tla, but a second rule beside `passes_on`).

## Per-key rows
Values derived from walks whose reads move far more often than the value are kept per key (notes/engine.md, Per-key rows): `sync::certified` (each opened unit's certificates as pieces, checked equal to the whole derivation), `sync_body(s, b)` per (commit, S, thing) so a body moving at one unit moves no reader of another's, `read_facts`, `wrap_blocked`, and the sync set rows (`sync/rows.rs`, whose module doc holds the design; every per-change reader goes by them, `sync_set` folds the whole for listing). What the node syncs per unit is the store's `synced`, written by leave (notes/sync-leave.md).

## Pending: the pend table
The rule: notes/sync.md, Arriving early; spec/commits.md §4 Examined again. Every stored copy (a pending commit, or late parts waiting under a held commit's ID) is a key of the pend table (`apply::pend`, notes/verdicts-design.md): its verdict says what holds it back, read through `engine::judge::Judge` (records, the node closure, epochs, timelines, held parts, purges, the stored copy, the time through the memo clock), so whatever moves an input judges it again and nothing is listed by hand. A copy whose verdict differs from what its last examination found (`Indexes::pend_found`) is examined again: at the end of the transaction that moved it (`apply::take_due`), else at the writer step's end (`Engine::settle_outside`: an end's drops, the clock). A verdict turning at a time wakes the node then (`memo::Verdicts::next`, in `Engine::next_timer`).

Outside the table:
- Blob waits (`apply::walks`): a slot's walk lacking a blob, taken on by `walks::round`.
- A path waiting (`apply::paths::Wait`, its doc): `paths::refresh` at each `rejudge_all` and at load.
- A box the reading-only budget refused: room, read at every step end (`waits::arrivals`).
- What arrives outside the node closure is judged for what a held thing needs once the passes in flight as it came end (`retention::needed`, `Since`); every arrival comes inside a pass (a complete pass; a delivery, each read of a connection, open until no message it brought is in hand and nothing its step asked is unanswered, an ask for `ASKED_MS` at most, `Driver::delivering`, `Streams::deliveries`, so no peer keeps one open by sending more or answering slowly; a hand-taking call such as `Osis::grant_keys`, `Engine::open_pass`), so one with none in flight is judged at once.

**Failures reload.** After a failed store write the next transaction reads the store again as an open does (`Engine::reload_owed`), carrying over only what no open derives (`waits`, the compaction trigger, `fallen`); the pend table gives a copy again until a look finds it agreeing, so an examination lost to a failed transaction is made again.

**Blob waits** (`apply/walks.rs`, whose doc states the principle and the O(P) invariant): each waiting slot keeps only its walk's frontier, indexed blob → slot, so W commits over one held tree cost W frontiers, and P pages cost O(P) walk steps and one decode and signature check per commit whatever the server's order. A part whose walk lacks a blob is set aside undecoded. Walks are re-derived, never journaled (an undo copy costs O(walk) per arrival). A blob a waiting commit comes to want that sync's store already holds is handed over (`Engine::take_wanted`), e.g. a header list's chunk fetched before the node above it.

**Loose records**: a record from a record blob nothing awaits is held in memory, carried by its blob's store entry (bounded by nothing per peer: issues/resource-limits.md), learned once something here awaits it (`apply::awaits_record`, a verdict table judged by `Engine::promote_loose` at each writer step's end; a record whose learning faults is loose no more), forgotten with its last carrier; nothing durable is kept for a record nobody named.

## Certificate bodies
`sync_bodies` adds, per read S, the held parts its certificates name less what the unit body carries, as copies per thing outside the unit, one per excerpt (`sync::BodyId`, spec/sync-judgement.md §1; notes/whole-commits.md Per-unit copies). Only a commit with a grant, keys or `created.0` part asks, so content never reads the certificates.

**Principle: what S carries beside bodies is the same at every node judging S** (spec/sync-judgement.md §3): a node-specific required set lets two honest nodes delete each other's copies, each logging again at every change of ground. It is a function of what the node holds and S's unit (spec/sync-judgement.md §2 Evidence of a unit): one evidence derivation (`evidence::held::Ev`) over every held copy with each opened unit as a unit (notes/evidence-derivation.md); per unit `Engine::sync_certificates` names the excerpts (notes/certificates.md The excerpt), the records of both ends of each grant, and, of a thing unit, its holders' public key records. Lowerings travel as evidence (`carried_lowerings`).

## Certificate blobs (`sync::certblobs`, its module doc)
Record and list blobs (spec/sync-judgement.md §1). `certificate_records(s)` names the records S's certificates need that no body delivers, and every record the evidence of S's role entries names (a stub holder is shown role entries alone). Read logs one fresh blob of what S needs when no own blob carries exactly that, and deletes at stores, once S is heard out, each shown there that loses to another shown there (notes/sync-read.md, Certificate blobs). Rows `cb/` last while held or shown; all go with S at `forget_read`.
- Nothing relogs one a store shows deleted: a store also drops entries for room, which the stream does not tell from a Delete, and relogging on each deletion storms (issues/cert-blob-hostile-delete.md). Views of S's certificates must agree once heard out, else two writers delete and relog each other's blob each exchange.

## Engine tables kept for sync
- **Passes** (`cp/`): the last complete pass per unit read here. `pass_wanted(s)`: a want at 0, after the newest role commit from elsewhere on S's thing, after a loss of that thing was first judged; causes are rows `jc/` kept while the cause holds, so a role writer faster than a pass never holds a wait off. Met by a pass begun after it (`Core::place`, durable `ra/` per thing).
- Falls (`fm/`), self-removal waits (`hw/`), checked blob rows (`bp/`, notes/sync-read.md); a copy's `bp/` row goes once no entry or tombstone names its blob.
- **Dial peers**: per S read or held as a stub, the `dial.0` entries of S's thing (spec/sync-set.md §1); kept in a blind store, none. `publish_dial` writes this node's entry in its account's and profile's `dial.0` after each listen and at `rotate_peer_address`, only where changed.

## Not built
issues/sync-unbuilt.md (facade).

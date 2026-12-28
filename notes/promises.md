# Promises
> Summary: Every promise of the model and spec, one line each: holds, holds except (with the issues), or unknown.

A bare name is an issue (issues/<name>.md); the case is described there. "Rule" marks a spec rule that itself limits the promise: an exception until Tess accepts it, and then the promise should say the weaker thing (notes/principles.md, No "limits"). The `[id]` is what a test names (`// promise: <id>`, notes/test-design.md). `python3 tools/promises.py` lists which promises a test shows. Read a promise where the line points.

## Broken by design, not by a bug
- [convergence] **Convergence** (spec/overview.md): holds except diverged-while-held (judgements kept after their inputs moved), sync-unbuilt (a reader reads nothing of an entry it took under a false wrap, among others), differential-classes. Design: notes/convergence-design.md. Nodes on different sides of a fork differ (spec-contradictions, 1).
- [grants] **Who sees the grants** (spec/permissions.md): holds.
- [blind-store-learns] **What a node keeping data in a blind store learns** (spec/sync.md §2, spec/sync-store.md §2): holds except blind-store-learns-past-promise.
- [work-proportional] **Work in proportion to change; an idle node does no work per unit** (spec/sync.md §2; notes/principles.md): holds except work-grows-past-change, which lists about thirty places.

## The model (vision/abstract-model.md)
- [tids] **Tids are permanent, unique and minted offline**: holds (a colliding record is ignored, spec/data-model.md §1; untested).
- [one-aspect-per-key] **At most one aspect per key on a thing**: holds.
- [strong-ref] **A strong reference syncs its target and keeps it from collection**: holds except sync-only-reference, ephemeral-history-holds-nothing, refs-large-value-depth-room.
- [weak-ref] **A weak reference pulls nothing and holds nothing**: holds.
- [closure-synced] **The node root's closure is what a node stores and syncs** (spec/sync-set.md): holds.
- [closure-collected] **A thing out of the closure is collected**: holds except zero-growth (a tombstone each). Syncing a thing again after its release is untested (sync-tests-owed).
- [unknown-schemas] **Unknown schemas and wrong types are not refused at sync**: holds.
- [any-actors] **A thing may be granted to any number of actors, the public among them**: holds; a rotation for many thousands is unchecked (actor-key-churn).
- [roles-nest] **Roles nest; sync receives without decrypting**: holds.
- [may-grant] **May-grant gives up to the actor's own role** (spec/permissions.md §2.3): holds.
- [least-role] **Who acts as a thing's actor has the lesser of its grant and their own role on that thing**: holds.
- [common-synced] **Connected nodes sync what they have in common; a thing comes with what it reads of its closure**: holds except two-lacking-each-others-grants-do-not-meet, role-commit-past-a-message.
- [edits-merge] **Edits merge with no user intervention, recursively**: holds except put-over-an-expiring-entry.
- [commit-any-parts] **A commit has any number of parts on any number of things**: holds except revoke-list-cost (rule: a revoke listing over two million commits cannot be written).

## Forks (vision/forks.md)
- [fork-side-or-pending] **A node reading a forked thing is on a side or holds it pending; a pending thing, and what is reached by its actor alone, cannot be read or written**: holds.
- [fork-blind-store] **A node keeping a forked thing in a blind store syncs every side and takes none**: holds, but serves some who have a role on no side (store-serves-by-no-side).
- [fork-switchable] **A fork with a default side stays listed, and its side can be switched**: holds except resource-limits (a flood pushes forks off the list).
- [fork-resolves] **A fork ends everywhere once a party is revoked on every side**: holds except fork-ends-when-a-party-is-revoked-everywhere, vouches-open-forks-unasked. One of two parties that gives way ends it for good, except a-party-that-gives-way-tells-nobody.

## Across everything (spec/overview.md, Properties)
- [role-acts-stand] **What a role allows is not defended against**: holds. Not testable: it promises no behaviour.
- [hostile-writers] **Hostile writers are bounded**: holds except false-copies-loop-covers (one writer's snapshot keeps replaced content purged on replace), overlap-among-valid-commits, forged-copy-undetected, keys-after-the-build (a reader with may-grant forces rotations), dial-candidates, resource-limits, side-judgement-work, freed-row-held-by-foreign-entry, a-succession-dated-back-takes-what-its-author-granted. A real node that cheats is not tried (sync-on-actors-unfinished).
- [hostile-readers] **Hostile readers can only waste storage**: holds except leaving-node-trusts-one-reader, keys-after-the-build (with may-grant they force rotations).
- [availability-only] **A node holding data it cannot read is trusted for availability only**: holds.
- [deletion-binds] **Deletion and revoke bind the honest nodes that receive them**: holds except strip-behind-a-gap (a value to be purged on replace stays in blind stores), snapshot-keeps-late-revoked-write, revoked-key-writes-show-far.
- [no-coordinator] **No coordinator, consensus, sequencer or registry**: holds.
- [offline-operations] **Every operation completes with no other node online**: holds, but a node that may not rotate a thing writes nothing there while a rotation is due (rule: spec/keys.md §5).
- [offline-returns] **A node offline for any time returns, and its edits merge**: holds except a node that lost its role, which drops unsent writes (rule: spec/keys.md §12). Past `ROLE_KEEP` with role changes meanwhile nothing tests it.
- [own-verification] **Each node verifies for itself**: holds except forged-copy-undetected.
- [determinism] **Determinism**: holds except purge-history-expiry (two nodes can list different history), rotations-first-or-last-pends, order-gaps, ephemeral-history-setting-late, changed-turns-on-compaction (when a thing last changed).
- [ephemeral-converges] **Ephemeral data converges like durable data** (spec/sync-compaction.md §2): holds.
- [too-large-refused] **A write too large for one commit is refused whole**: holds.
- [commit-whole] **A node applies at once every part of a commit that is valid and applicable there; one applicable later joins alone then**: holds (notes/whole-commits.md).
- [part-authorized] **Each part is authorized on its own thing**: holds except covered-drop-final (a snapshot that turns invalid takes others' writes with it; rule: spec/validity.md §2.4).
- [wrong-clock] **A wrong clock harms only that node's own writes**: holds except pass-wait-clock-reset-at-boot.

## Confidentiality (spec/crypto.md, Properties)
- [reader-learns-only-what-it-may] **A reader learns only what it may read**: holds.
- [nothing-guessable] **Nothing guessable**: unknown; unit addresses are guessable (blind-store-learns-past-promise). Not testable: a claim over every identifier's inputs, to be checked by an audit of each (none made).
- [sealed-secrets] **Secrets travel sealed and resist a quantum attacker**: holds. Untested over the wire: the test is of one seal.
- [deleted-stays-deleted] **Deleted stays deleted**: holds except root-key-erasure-tier (recovery below the file system).

## Permissions (spec/permissions.md, Properties)
- [who-holds-roles] **A thing never depends on who its actors are**: holds.
- [same-thing-other-cost] **Same thing, other cost**: holds except history-less-grant.
- [no-combining] **No combining**: holds except a-vouch-dated-back-settles-a-fork (notes/vouches.md).
- [revoked-never-held] **Revoked is never held** (notes/principles.md): broken, revoked-holds-what-never-held-lacks, store-serves-by-no-side.
- [no-taking-back] **A revoked reader stops reading new content once someone who knows rotated and a writer wrote**: holds except revoked-party-reads-until-actors-rotate.

## Actors (spec/actors.md, Properties)
- [opaque] **Who is behind an actor is seen by those with a role on the thing behind it alone**: holds.
- [had-in-time] **Replacing an actor's keys hides nothing that came in time where somebody still in has spoken for it**: holds except a-succession-dated-back-takes-what-its-author-granted (a node that holds the commits, dated after it), kept-where-had-in-time-alone.
- [replaced-keys] **Replaced keys give nothing**: holds, but at a node that has not heard of the succession (revoked-key-writes-show-far).
- [successions-settle] **Successions made apart settle with no user**: holds except kept-where-had-in-time-alone (nodes that never rest, 3 in 20,000 random runs).

## CRDT (spec/crdt.md)
- [read-alike] **Two implementations read any delta or snapshot alike, however its writer encoded it**: holds.
- [join-laws] **Order, duplication and partial receipt do not matter** (§1): holds except reach-page-linked-twice.
- [removal-final] **Removal is final** (§1): holds.
- [crdt-ops] **Operations do what §5 says**: holds.

## Sync (spec/sync*.md)
- [one-kind-of-node] **One kind of node** (spec/sync.md §2): holds.
- [units-for-life] **Each thing has its units for its life, named by its address** (spec/sync.md §1): holds.
- [closure-decides-sync] **The node closure alone decides what syncs; roles never do** (spec/sync-set.md): holds.
- [no-server] **Every feature works with no server, relay or internet, through any willing node**: holds except p2p-own (no node relays).
- [blind-store-only-copy] **A node keeping a thing in a blind store may hold its only copy and never waits on its readers**: holds.
- [holding-deletes-nothing] **Holding a thing never lets a party delete its entries at a node**: holds, but a current writer can, until its lowering reaches the store (rule: spec/sync-store.md).
- [transport-blind] **Nothing above the transport depends on how a peer is reached**: holds.
- [body-leaves-for-a-reason] **A body leaves a reader's store only for a reason every node holding it sees after one exchange** (spec/sync-judgement.md): holds except covered-drop-final.
- [only-writers-add] **Only a writer adds content at a store; who holds less brings role commits alone, taken on their own signature** (spec/sync-store.md §3, §4): holds except store-serves-by-no-side (in an open fork, one who was revoked).
- [peer-word-bounded] **A peer's word changes only what it holds; every message costs bounded work**: holds except dial-candidates, side-judgement-work, local-engine-calls-without-set-aside, stall-rule-reads-one-connection, sync-unbuilt (a false wrap). No total bound is promised (resource-limits).
- [store-verifies] **A store takes only what verifies, by the grants it holds now** (spec/sync-store.md §4): holds.
- [lost-message-rereads] **A lost or replayed message costs a re-read, never a wrong view** (spec/sync-streams.md): holds.
- [own-proof-opens] **A peer is served a thing only by what it proved on this connection** (spec/sync-opens.md): holds.
- [status-true-now] **Status says only what is true now** (spec/sync-status.md): holds except sync-unbuilt (Status and API), closing-node-not-told.

## Versioning (spec/versioning.md)
- [old-data-readable] **Old data stays readable; no migrations**: unknown until a release. Not testable: nothing is old yet (schema-compat-check, conformance vectors).
- [nothing-discarded] **Nothing a node cannot read is discarded, refused or crashed on**, but in a key unit (§2): holds except parked-kept-for-good (a blind store lets go of a role entry it cannot read). Untested: that a node hands on what it cannot read, and reads it after an upgrade.

## Design principles (notes/principles.md)
- [same-stuff] **How a thing came to exist matters to nothing afterwards**: holds except history-less-grant (what a newcomer reads depends on whether a key is derived).
- [no-incidental-dependence] **No incidental dependence**: holds except what depends on whether a node compacted first (covered-drop-final, snapshot-keeps-late-revoked-write, changed-turns-on-compaction), reach-page-linked-twice, list-naming-a-snapshot-not-held.
- [no-designated-node] **No designated node**: holds; a seal one reader lacks waits for a writer (keys-after-the-build).
- [history-verified] **History is verified or absent**: holds except history-less-grant. Untested: that a forged version is listed nowhere as valid.
- [close-leaks] **Repeated writes and making and releasing things grow nothing without bound**: holds except zero-growth, revoke-list-cost, keep-alive-never-sheds, superseded-entries-at-blind-stores, actor-aspects-grow. For repeated writes and things made and released: unknown, as their tests are off (sync-on-actors-unfinished).
- [forks-permanent] **No rule waits for nodes to agree on a fork**: holds.
- [options-keep-property] **Options keep their property**: holds except covered-drop-final (a late purge beside purge on replace; rule: spec/history.md §5), strip-behind-a-gap, history-of-a-half-replaced-delta.
- [app-engages-any-state] **An app never crashes on or refuses a state osis allows**: holds except app-revoked-node, field-rows-too-large. Untested but for aspects of a wrong shape.
- [spec-defines] **The spec defines the implementation**: holds except spec-contradictions. Not testable: checked by the conformance vectors and by the models built from the spec alone.

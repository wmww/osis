# Promises
> Summary: Every promise of the model and spec, one line each: holds, holds except (with issues), or unknown. Broken-at-the-root first.

A bare name is an issue (issues/<name>.md). "Rule:" marks a spec rule that states a limit of the promise; it is an exception until Tess accepts it, and then the promise should say the weaker thing (notes/principles.md, No "limits"). A promise points at where it is stated; read it there. The `[id]` before each is what a promise test names (`// promise: <id>`; notes/test-design.md, The board): `python3 tools/promises.py` lists which promises a test shows, which are disabled on an issue and which are untested. A promise under two headings keeps one id.

## Broken at the root
Each has one umbrella issue: the root cause as far as known, its faces (the detail issues), what is not a problem, and what deciding needs.
- [convergence] **Convergence** (Convergence): holds except (broken at the root) diverged-while-held, which lists each case.
- [roster] **Who sees the roster** (Who sees the roster): holds except (broken at the root) roster-shown-past-promise, which lists each case (rule: spec/sync-judgement.md Evidence is not judged "its readers see a roster that gives no role on its things").
- [blind-store-learns] **What a node keeping data in a blind store learns** (spec/sync.md §2 Unread data; spec/sync-store.md §2 What a sync holder learns): holds except (broken at the root) blind-store-learns-past-promise, which lists each case.
- [work-proportional] **Work in proportion to change**: about thirty places where work grows with history, holders, units or a whole state rather than with the change (work-grows-past-change). Constant-factor costs are not part of it.

## The model (vision/abstract-model.md)
- [tids] **Tids permanent, globally unique, minted offline** (Concepts; spec/overview.md No coordinator): holds (a colliding record is kept and ignored, spec/data-model.md §1; its diagnostic is missing on one path: spec-code-gaps).
- [one-aspect-per-key] **At most one aspect per key on a thing** (Aspects): holds.
- [strong-ref] **A strong ref syncs its target with the referrer (where possible) and keeps it from collection** (Concepts; Reference graph): holds except a strong from a sync-only holder brings nothing to a node keeping the referrer in a blind store (sync-only-reference, Tess wants it to); references in held ephemeral bodies and in links nested past their room count inconsistently (ephemeral-history-holds-nothing, refs-large-value-depth-room); a strong to a thing the node is granted on but no shared open covers (no locator, no covering holder) stays wanted for good (rule: spec/sync-opens.md §4 Wanted, a peer answers only within an open covering it).
- [weak-ref] **A weak ref pulls nothing and holds nothing** (Concepts): holds (spec/sync-set.md §2 Stubs: a weak brings no stub).
- [closure-synced] **The node root's closure is what a node stores and syncs** (Reference graph; spec/sync-set.md principle): holds except a stub whose role entry waits on a record blob it dropped as unneeded (differential-classes).
- [closure-collected] **A thing out of the closure is collected** (Reference graph; spec/sync-set.md §3): holds except release leaves rows a fresh node lacks once the grantee was told by a locator (told-grantee-storage); making and releasing things leaves a set tombstone per removal for good (zero-growth); leave and timed loss disagree on own unsynced writes (timed-loss-wait); syncing a thing again after release is untested (sync-tests-owed).
- [unknown-schemas] **Unknown schemas and wrong types are not refused at sync** (Schema & types; spec/versioning.md §2): holds.
- [any-holders] **A thing may have any number of holders: things, keys, the public** (Permissions; spec/permissions.md Who holds roles): holds except a rotation of about 6,000 holders passes `MAX_BLOB` (`Contents` paging unbuilt: account-evidence-per-unit); the API shows no fork whose holder is a key (key-grant-forks-unlisted).
- [roles-nest] **Roles nest; sync receives without decrypting** (Permissions; Sync): holds except a sync holder opens the header of every role commit it opens, naming the other things and aspects it writes (broken at the root: blind-store-learns-past-promise, Headers of role commits).
- [may-grant] **may_grant grants up to the holder's own role** (Permissions): holds where every hop of the path gives admin or carries the flag (spec/permissions.md §2.3); a grant below write waits on nobody (osis-engine `tests_derived::sharing_outside_the_mint_admin_costs_a_write_rotation_for_a_writer_alone`).
- [least-role] **A role through a chain is the least role of the chain** (Permissions): holds (roles-model `paths`, osis-perm differentials).
- [common-synced] **Connected nodes sync what they have in common; a thing comes with the part of its closure it reads** (Sync): holds (every thing synced under its own thing unit by all its readers, spec/sync-set.md §2).
- [edits-merge] **Edits merge with no user intervention, recursively** (Data merging; spec/crdt.md §1): holds (crdt-model differential).
- [commit-any-parts] **A commit has any number of parts on any number of things** (Concepts; spec/overview.md Commits): holds except a rotation past about 6,000 holders (account-evidence-per-unit) and a removal over about 1.9 million commits (rule: spec/validity.md §1.7 Frontier, Bound: such a removal "cannot be written"; removal-list-cost).

## Forks (vision/forks.md)
- [fork-side-or-pending] **A node reading a forked thing is on a side or holds it pending; reads and writes of a pending thing, and of what it holds roles on, fail** (The fork concept; User interaction; Indirect effects): broken: no-order-takes-the-backdaters-side (a node with no order reads by the walk, the backdater's side; the pending state is not built).
- [fork-blind-store] **A node keeping a forked thing in a blind store syncs every side and takes none** (Forks on blind stores; spec/sync-store.md §3 Readings): holds except store-sides-found (sides past `SIDES_MAX` unserved).
- [fork-switchable] **A fork with a default side stays listed and its side can be switched** (Automatic side selection; User interaction; notes/forks.md, Listing, Choices): holds.
- [fork-resolves] **A fork ends at every node once an offending party is removed on every side** (Network-wide resolution): broken: fork-ends-when-a-party-is-removed-everywhere (not built; two gaps).

## Cross-cutting (spec/overview.md, Properties)
- [hostile-admins] **Hostile admins are not defended against** (Threat model): holds (no defence promised; forks stay inside it).
- [hostile-writers] **Authenticated hostile writers are bounded** (Threat model): holds except a removed key voids its honest writes' sessions (overlap-among-valid-commits); a removed admin's backdated role commits are held and logged by every reader (resource-limits).
- [hostile-readers] **Hostile readers can only waste storage** (Threat model): holds except a party holding the deposit key fills the deposit budget, or deposits junk in place of a section, and others wait for an admin or a writer that opens it (rules: spec/sync-deposits.md Deposit budget, Junk sections; spec/sync.md §2 "best effort").
- [availability-only] **A node holding data it cannot read is trusted for availability only; honest nodes converge through any other route** (Threat model): holds (TLA sync model's misbehaving holder); a blind store that misbehaves is untested end to end (sync-tests-owed).
- [deletion-binds] **Deletion and removal bind the honest nodes that receive them; nothing recalls** (Threat model): holds except a delete by a node later removed is undone at a witness (addenda-gaps; rule: spec/validity.md §2.3 Addenda: plain content "carries no purge request"); a removal reaches a unit's readers only where an honest node syncing that unit holds it, so it may never reach readers that keep receiving the removed key's writes (removed-key-writes-show-far).
- [no-coordinator] **No coordinator, consensus, sequencer or registry** (No coordinator): holds.
- [offline-operations] **Every operation completes with no other node online** (No coordinator): holds (a grant to a non-actor is refused alike for every thing; a may-grant grant boxes at the thing's current epochs).
- [offline-returns] **A node offline indefinitely returns and its edits merge** (No coordinator): holds except a node that lost its role by an `until` drops, after `ROLE_KEEP`, its own writes held nowhere else (timed-loss-wait; rule: spec/keys.md §15 An `until` passing). Unknown past `ROLE_KEEP` with role changes meanwhile: no model or test covers it (notes/test-properties.md, TLA not covered); a world test of a node returning past it would check.
- [own-verification] **Own verification** (Own verification): holds except a forger's snapshot copy shows its payload as another author's write, the API naming that author (forged-copy-undetected); a node may forget a record a held commit's path names (stated-path-certificates).
- [determinism] **Determinism** (Determinism): holds (engine `order::` examples) except reads by arrival order after a late purge of a replacer or a cover written before its commit (covered-drop-final; rule: spec/history.md §5 Covered); `end_link` answers by arrival order (end-link-before-its-seed); a node keeps the public's role from a certificate whose removal it never receives (public-role-stale-certificate).
- [convergence] **Convergence** (Convergence): holds except (broken at the root) diverged-while-held, which lists each case.
- [ephemeral-converges] **Ephemeral data converges like durable data** (Convergence; spec/sync-compaction.md §2): holds.
- [too-large-refused] **A write too large for one commit is refused whole, never split** (Commits): holds.
- [commit-whole] **A node applies all parts of a commit it may read at once, or none** (Commits): holds (notes/whole-commits.md; engine `order::` examples with late parts).
- [part-authorized] **Each part is authorized on its own thing** (Commits): holds except a cover that turns invalid takes with it the live writes of others it alone carried (covered-drop-final, Writes gone alike; rule: spec/validity.md §2.6 "A cover is its writer's edit").
- [wrong-clock] **A wrong local clock harms only that node's own writes** (Clocks; spec/sync-streams.md §1 Handshake and clock): holds except a node whose clock reads the same at every boot may never end a pass (pass-wait-clock-reset-at-boot).

## Confidentiality (spec/crypto.md, Properties)
- [reader-learns-only-what-it-may] **A reader learns only what it may read; sharing one thing reveals no value of another** (Readers): holds except a removed party opens role parts of later grants (who was granted, box keys) through a store behind the head (roster-shown-past-promise, Removed party reads later role parts; Tess: not to act on before shipping).
- [nothing-guessable] **Nothing guessable** (Nothing guessable): unknown as a whole: argued per identifier (notes/crypto.md, notes/data-model.md, notes/local-store.md), but no audit or test walks every wire identifier's inputs; such an audit would check it.
- [sealed-secrets] **Secrets travel sealed and resist a quantum attacker** (Secrets travel sealed): holds (hybrid X25519 + ML-KEM-768 for boxes and claims).
- [deleted-stays-deleted] **Deleted stays deleted** (Deleted stays deleted): holds except no erasable root storage is built, so deletion does not survive block-level recovery (root-key-erasure-tier).

## Permissions (spec/permissions.md, Properties)
- [who-holds-roles] **Who holds roles; A never depends on who they are** (Who holds roles): holds. The record names the mint admin for good, which readers may learn (notes/representation.md, The requirement).
- [same-thing-other-cost] **Same thing, other cost** (Same thing, other cost): holds except a grant without history through a holder reads a thing's whole history where its epochs are random, its state alone where they derive (history-less-grant).
- [no-combining] **No combining** (No combining): holds (rotation JointRule.tla; addenda by writers only, notes/addenda.md).
- [no-taking-back] **No taking back: a removed holder stops reading new content once a knowing rotator rotated and a writer wrote** (No taking back): holds (rotation and deep-departure properties) except two shapes where it reads on until something else rotates (keys-strict-model-leaks: bugs that block nothing).
- [roster] **Who sees the roster** (Who sees the roster): holds except (broken at the root) roster-shown-past-promise, which lists each case.

## CRDT (spec/crdt.md)
- [byte-identical] **Two implementations encode and read any state byte-identically** (top): holds (crdt-model differential, conformance vectors).
- [join-laws] **Join is commutative, associative and idempotent: order, duplication and partial receipt do not matter** (§1): holds except whether a delta linking a page twice is refused depends on arrival order (reach-page-linked-twice).
- [removal-final] **Removal is final** (§1): holds (crdt-model).
- [crdt-ops] **Ops do what §5 says** (§5): holds except a paste fails where hidden clipboard chars share a row (seq-paste-index-row-start).

## Sync (spec/sync*.md)
- [one-kind-of-node] **One kind of node; reading is a property of (node, S)** (spec/sync.md §2): holds.
- [blind-store-learns] **A node keeping T in a blind store learns of T's readable closure only entry counts, sizes and timing** (spec/sync.md §2 Unread data): holds except (broken at the root) blind-store-learns-past-promise.
- [units-for-life] **Each thing has its units for its life, named by its address** (spec/sync.md §1): holds.
- [closure-decides-sync] **What syncs is decided by the node closure alone; roles never decide it** (spec/sync.md §2; spec/sync-set.md principle): holds.
- [no-server] **Every feature works with no server, relay or internet, through any willing node** (spec/sync.md §2): holds except no node relays, so two nodes that cannot dial each other never connect, and a link names its sharer by relays only (p2p-own).
- [blind-store-only-copy] **A node keeping S in a blind store may hold its only copy and never waits on its holders** (spec/sync.md §2 Unread data): holds except a store at a head whose secrets no running node holds waits forever (sync-unbuilt).
- [holding-deletes-nothing] **Holding S never lets a party delete S's entries at a node or store unstamped content there beyond the deposit budget** (spec/sync.md §2 Unread data): holds but a current writer of S's thing deletes any entry there until its lowering's rotation reaches the store (spec/sync-store.md Writers at stores); a writer deletes a store's one record blob (cert-blob-hostile-delete; rule: spec/sync-store.md §6); role commits given as deposits sit in the budget for good (sync-unbuilt).
- [transport-blind] **Nothing above the transport depends on how a peer is reached** (spec/sync.md §2; spec/sync-transport.md principle): holds.
- [work-proportional] **Work in proportion to change; an idle node does no per-unit work** (spec/sync.md §2; notes/principles.md Fast by construction): holds except (broken at the root) work-grows-past-change, which lists each case.
- [body-leaves-for-a-reason] **A body leaves a reader's store only for a reason every holder sees after one exchange** (spec/sync-judgement.md principle): holds except covered-drop-final (also: drops a flip undoes untested end to end, a lingering missing mark).
- [deposits-only] **A deposit is the one way a non-writer adds an entry** (spec/sync-deposits.md principle): holds (two of its rules untested: untested-rules).
- [peer-word-bounded] **A peer's word changes only what it holds; every message costs bounded work** (spec/sync.md §2 A peer's word, Bounded input): holds except work per message linear in a peer's filter with no rate limit (rule: spec/sync-opens.md Filter work); dial-candidates (a hostile writer points dials at a victim); perm-eval-cost (a hostile path joins components for good). No node-wide or per-peer memory or storage bound is promised: resource-limits.
- [store-verifies] **A store takes only what verifies under its own head, the thing's current epochs as its role parts give them** (spec/sync-store.md principle): holds except a restamped refused entry untested (diverged-while-held).
- [lost-message-rereads] **A lost or replayed message costs a re-read, never a wrong view** (spec/sync-streams.md principle): holds (sims of lost messages and crashes) except a store failure after a take loses a reopen, and a failed transaction loses drained wakes (sync-unbuilt, Redelivery, Wakes drained).
- [own-proof-opens] **Each side opens S only on its own proof; connecting never depends on what the other holds** (spec/sync-opens.md principle): holds.
- [status-true-now] **Status says only what is true now, per unit** (spec/sync-status.md principle): holds except the API calls every commit page's history complete (`history_complete` unused) and a source's covering snapshot never counts (sync-unbuilt, Status and API).

## Versioning (spec/versioning.md)
- [old-data-readable] **Old data readable forever; the wire only grows; no migrations** (top, §1): unknown: binds released formats only and none is released (spec/overview.md Pre-release); a compatibility check against earlier revisions would check it (schema-compat-check).
- [nothing-discarded] **Nothing a node cannot interpret is discarded, rejected or crashed on** (§2 Parking): holds.

## Design principles (notes/principles.md)
- [same-stuff] **Things are all made of the same stuff; how a thing came to exist matters to nothing afterwards** (Shape of the design): holds except a thing's epochs deriving from its mint admin's while the record grant stands, which changes cost and, for a grant without history through a holder, what is read (history-less-grant).
- [no-incidental-dependence] **No incidental dependence** (Shape of the design): holds except covered-drop-final, reach-page-linked-twice, end-link-before-its-seed, walk-open-readings (an idle write of a party that held its role in no reading decides a removal).
- [no-designated-node] **No designated node** (Shape of the design): holds except waits-on-a-designated-node: deposits waiting on a writer to clear or promote them (rules: spec/sync-deposits.md Junk sections, Deposit budget), a Stranded report not relayed by nodes that do not re-seal, an ended link every source refuses.
- [history-verified] **History is verified or absent; exposed only where retention keeps it** (Users and options): holds except the API calls every commit page complete (sync-unbuilt); a grant without history through a holder reads all of a thing's history where its epochs are random (history-less-grant).
- [close-leaks] **Close leaks; no markers kept "to know"; repeated writes and making and releasing things grow nothing without bound** (Shape of the design; notes/test-scale.md Scale): holds except zero-growth (set tombstones, sequence dead records, a removal's list), rotation-names-grow, told-grantee-storage.
- [forks-permanent] **Forks are permanent; no rule waits for nodes to agree on a fork** (Users and options): holds except a node switched to the side it did not take by default writes what no peer takes (switched-side-writes-reach-no-one), a node keeping a forked thing in a blind store fails a debug check (blind-store-fork-read-by-one-reading), a fork party fails to redeem the other's locator (fork-party-locator-unanswered) (open question: walk-open-readings; one side per party: notes/forks.md, Ground rules).
- [options-keep-property] **Options keep their property** (Users and options): holds except a late purge of a replacer, where purge on replace's erasure meets "purging brings back what it replaced" (covered-drop-final, tess-call).
- [app-engages-any-state] **An app engages with any state osis allows; it never crashes on or refuses it** (Core permits): holds except the app refuses to start on a removed node's store (app-removed-node).
- [spec-defines] **The spec defines the implementation** (Rewriting an area): holds except spec-code-gaps (schema limits among them), and stated-path-certificates.

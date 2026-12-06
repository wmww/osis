# Promises
> Summary: Every promise of the model, the spec and notes/principles.md, one line each: holds, holds except (each exception's issue, or a spec rule writing a limit as a rule), or unknown (with what would check it). The promises broken at the root come first. Kept current by the coordinator's Promises job.

A bare name is an issue (issues/<name>.md). "Rule:" marks a spec rule that states a limit of the promise; it is an exception until Tess accepts it, and then the promise should say the weaker thing (notes/principles.md, No "limits"). A promise points at where it is stated; read it there.

## Broken at the root
Each has one umbrella issue: the root cause as far as known, its faces (the detail issues), what is not a problem, and what deciding needs.
- **Convergence** (Convergence): holds except (broken at the root) diverged-while-held, which lists each case.
- **Who sees the roster** (Who sees the roster): holds except (broken at the root) roster-shown-past-promise, which lists each case (rule: spec/sync-hostile.md §2 "its readers see a roster that gives no role on its things").
- **What a node keeping data unread learns** (spec/sync.md §2 Unread data; spec/sync-store.md §2 What a sync holder learns): holds except (broken at the root) keeper-learns-past-promise, which lists each case.
- **No designated node**: holders wait with no bound for a node with one particular power to act (waits-on-a-designated-node).
- **Bounded input.** spec/sync-hostile.md §1 says no peer input causes unbounded allocation; its §2 says memory is bounded per connection, not node-wide, and a peer can force work with no rate limit. resource-limits lists over a dozen places with no total; a removed admin makes every reader keep any number of its lowerings (dispute-writes-kept-uncharged).
- **Work in proportion to change**: about thirty places where work grows with history, holders, units or a whole state rather than with the change (work-grows-past-change). Constant-factor costs are not part of it.

## The model (vision/abstract-model.md)
- **Tids permanent, globally unique, minted offline** (Concepts; spec/overview.md No coordinator): holds (a colliding record is kept and ignored, spec/data-model.md §1; its diagnostic is missing on one path: spec-code-gaps).
- **At most one aspect per key on a thing** (Aspects): holds.
- **A strong ref syncs its target with the referrer (where possible) and keeps it from collection** (Concepts; Reference graph): holds except a strong from a sync-only holder brings nothing to a node keeping the referrer unread (sync-only-reference, Tess wants it to); references in held ephemeral bodies and in links nested past their room count inconsistently (ephemeral-history-holds-nothing, refs-large-value-depth-room).
- **A weak ref pulls nothing and holds nothing** (Concepts): holds (spec/sync-set.md §2 Stubs: a weak brings no stub).
- **The node root's closure is what a node stores and syncs** (Reference graph; spec/sync-set.md principle): holds except the product writes the node root in shared commits (node-root-in-shared-commits); the sync differential's store entries under a thing not held, and a sync set holding none where the model has a stub (differential-classes).
- **A thing out of the closure is collected** (Reference graph; spec/sync-set.md §3): holds except release leaves rows a fresh node lacks once the grantee was told by a locator (told-grantee-storage); making and releasing things leaves a set tombstone per removal for good (zero-growth); leave and timed loss disagree on own unsynced writes (own-elsewhere-placement); syncing a thing again after release is untested (resync-after-release-untested).
- **Unknown schemas and wrong types are not refused at sync** (Schema & types; spec/versioning.md §2): holds.
- **A thing may have any number of holders: things, keys, the public** (Permissions; spec/permissions.md Who holds roles): holds except a rotation of about 6,000 holders passes `MAX_BLOB` (`Contents` paging unbuilt: account-evidence-per-unit); the API shows no dispute whose holder is a key (key-grant-disputes-unlisted).
- **Roles nest; sync receives without decrypting** (Permissions; Sync): holds except a sync holder opens the header of every role commit it opens, naming the other things and aspects it writes (sync-holder-sees; broken at the root: keeper-learns-past-promise).
- **may_grant grants up to the holder's own role** (Permissions): holds where every hop of the path gives admin or carries the flag (spec/permissions.md §2); a grant below write waits on nobody (osis-engine `tests_derived::sharing_outside_the_mint_admin_costs_a_write_rotation_for_a_writer_alone_spec_crypto_4`).
- **A role through a chain is the least role of the chain** (Permissions): holds (roles-model `paths`, osis-perm differentials) except a grant naming the author's own account on a nested thing is dropped when the author's hop into the account is a grant write (paired-node-grant-to-its-account).
- **Connected nodes sync what they have in common; a thing comes with the part of its closure it reads** (Sync): holds (every thing synced under its own thing unit by all its readers, spec/sync-set.md §2).
- **Edits merge with no user intervention, recursively** (Data merging; spec/crdt.md §1): holds (crdt-model differential).
- **A commit has any number of parts on any number of things** (Concepts; spec/overview.md Commits): holds except a rotation past about 6,000 holders (account-evidence-per-unit) and a removal over about 1.9 million commits (rule: spec/permissions.md §5.1 The list, such a removal "cannot be written"; long-aspect-cost).

## Cross-cutting (spec/overview.md, Properties)
- **Hostile admins are not defended against** (Threat model): holds (no defence promised; forks stay inside it).
- **Authenticated malicious writers are bounded** (Threat model): holds except a removed or stolen key voids its honest writes' sessions (overlap-among-valid-commits); a removed admin's backdated lowerings are kept by every reader, uncharged (dispute-writes-kept-uncharged).
- **Malicious readers can only waste storage** (Threat model): holds except a party holding the deposit key fills the deposit budget, or deposits junk in place of a section, and others wait for an admin or a writer that opens it (rules: spec/sync-hostile.md §2; spec/sync.md §2 "best effort").
- **A node holding data it cannot read is trusted for availability only; honest nodes converge through any other route** (Threat model): holds (TLA sync model's misbehaving holder; sims `a_peer_refusing_role_entries`).
- **Deletion and removal bind the honest nodes that receive them; nothing recalls** (Threat model): holds except a delete by a node later removed is undone at a witness (addenda-gaps; rule: spec/permissions.md §6 "An addendum vouches for no purge request"); a removal may never reach readers that keep receiving the removed key's writes (removed-key-writes-show-far).
- **No coordinator, consensus, sequencer or registry** (No coordinator): holds.
- **Every operation completes with no other node online** (No coordinator): holds (a grant to a non-actor is refused alike for every thing; a may-grant grant boxes at the thing's current epochs) except once a derived role had a salt rotation: the freeze leaves no current epoch, and grants fail until the mint admin rotates (freeze-after-salt-rotation).
- **A node offline indefinitely returns and its edits merge** (No coordinator): holds except a node that lost its role by an `until` drops, after `ROLE_KEEP`, its own writes held nowhere else (timed-loss-wait; rule: spec/permissions.md §2). Unknown past `ROLE_KEEP` with role changes meanwhile: no model or test covers it (notes/test-properties.md, TLA not covered); a world test of a node returning past it would check.
- **Own verification** (Own verification): holds except a forger's snapshot copy shows its payload as another author's write, the API naming that author (forged-copy-undetected); a node may forget a record a held commit's path names (stated-path-certificates).
- **Determinism** (Determinism): holds (engine `held_set_decides` against held-model) except reads by arrival order after a late purge of a replacer or a cover written before its commit (covered-drop-final; rule: spec/commits.md §5 Covered); purging by ID reads differently forgotten or not (purge-by-id-forgetting, known failure); a purge floor tie purges by what is held (purge-floor-exact-ts-ties); `end_link` answers by arrival order (end-link-before-its-seed); a node keeps the public's role from a certificate whose removal it never receives (public-role-stale-certificate).
- **Convergence** (Convergence): holds except (broken at the root) covered-drop-final; role-commit-let-go-needed; differential-classes (a caught-up reader lacking a must-hold body; a storm past the delivery cap); told-sync-grantee-never-reaches; restamp-in-hand-not-taken; left-out-holder-waits-for-a-writer; sync-unbuilt (Convergence).
- **Ephemeral data converges like durable data** (Convergence; spec/sync-compaction.md §2): holds except an entry refused for the memory cap comes again only with its next listing (sync-unbuilt).
- **A write too large for one commit is refused whole, never split** (Commits): holds.
- **A node applies all parts of a commit it may read at once, or none** (Commits): holds (notes/whole-commits.md; `held_set_decides` late parts).
- **Each part is authorized on its own thing** (Commits): holds except a cover that turns invalid takes with it the live writes of others it alone carried (covered-drop-final, Writes gone alike; rule: spec/permissions.md §5.2 "A cover is its writer's edit").
- **A wrong local clock harms only that node's own writes** (Clocks; spec/sync-hostile.md §1): holds except a node whose clock reads the same at every boot may never end a pass (pass-wait-clock-reset-at-boot).

## Confidentiality (spec/crypto.md, Properties)
- **A reader learns only what it may read; sharing one thing reveals no value of another** (Readers): holds except a removed party opens role parts of later grants (who was granted, box keys) through a store behind the head (removed-node-reads-later-grants, recorded as a violation not to act on yet).
- **Nothing guessable** (Nothing guessable): unknown as a whole: argued per identifier (notes/crypto.md, notes/data-model.md, notes/local-store.md), but no audit or test walks every wire identifier's inputs; such an audit would check it.
- **Secrets travel sealed and resist a quantum attacker** (Secrets travel sealed): holds (hybrid X25519 + ML-KEM-768 for boxes and claims).
- **Deleted stays deleted** (Deleted stays deleted): holds except no erasable root storage is built, so deletion does not survive block-level recovery (root-key-erasure-tier); a purge reaches another bag's stores only through that bag's writers, so an old read secret recovers purged content from them (purge-not-prompt-at-carrying-bags).

## Permissions (spec/permissions.md, Properties)
- **Who holds roles; A never depends on who they are** (Who holds roles): holds except paired-node-grant-to-its-account. The record names the mint admin for good, which readers may learn (notes/dependence-proposal.md, The requirement).
- **Same thing, other cost** (Same thing, other cost): holds except a grant without history through a holder reads a thing's whole history where its epochs are random, its state alone where they derive (history-less-grant); a thing whose derived role had a salt rotation cannot be shared again until its mint admin rotates (freeze-after-salt-rotation).
- **No combining** (No combining): holds (rotation JointRule.tla; addenda by writers only, notes/addenda.md).
- **No taking back: a removed holder stops reading new content once a knowing rotator rotated and a writer wrote** (No taking back): holds (rotation and deep-departure properties) except two shapes where it reads on until something else rotates (keys-strict-model-leaks, "accepted" while the property is unchanged) and a keyset carrying a dropped lowering never arriving (role-commit-let-go-needed).
- **Who sees the roster** (Who sees the roster): holds except (broken at the root) evidence shows readers rosters giving no role and removed holders later grant writes (cert-epoch-walks-per-change; rule: spec/sync-hostile.md §2 "its readers see a roster that gives no role on its things"); a unit's readers learn its chain holders (unit-readers-learn-chain-holders); copies holding more than the cut stay (account-evidence-per-unit).

## CRDT (spec/crdt.md)
- **Two implementations encode and read any state byte-identically** (top): holds (crdt-model differential, conformance vectors).
- **Join is commutative, associative and idempotent: order, duplication and partial receipt do not matter** (§1): holds except whether a delta linking a page twice is refused depends on arrival order (reach-page-linked-twice).
- **Removal is final** (§1): holds (crdt-model).
- **Ops do what §5 says** (§5): holds except a paste fails where hidden clipboard chars share a row (seq-paste-index-row-start).

## Sync (spec/sync*.md)
- **One kind of node; reading is a property of (node, S)** (spec/sync.md §2): holds.
- **A node keeping T unread learns of T's readable closure only entry counts, sizes and timing** (spec/sync.md §2 Unread data): holds except (broken at the root) keeper-learns-past-promise.
- **Each thing has its units for its life, named by its address** (spec/sync.md §1): holds.
- **What syncs is decided by the node closure alone; roles never decide it** (spec/sync.md §2; spec/sync-set.md principle): holds.
- **Every feature works with no server, relay or internet, through any willing node** (spec/sync.md §2): holds except no node relays, so two nodes that cannot dial each other never connect (p2p-own), and a link names its sharer by relays only (link-sharer-unreachable).
- **A node keeping S unread may hold its only copy and never waits on its holders** (spec/sync.md §2 Unread data): holds except a store at a head whose secrets no running node holds waits forever (sync-unbuilt).
- **Holding S never lets a party delete S's entries at a node or store unstamped content there beyond the deposit budget** (spec/sync.md §2 Unread data): holds but a current writer of S's thing deletes any entry there until its lowering's rotation reaches the store (spec/sync-hostile.md §2); a writer deletes a store's one record blob (cert-blob-hostile-delete; rule: spec/sync-store.md §6); role commits given as deposits sit in the budget for good (sync-unbuilt).
- **Nothing above the transport depends on how a peer is reached** (spec/sync.md §2; spec/sync-transport.md principle): holds.
- **Work in proportion to change; an idle node does no per-unit work** (spec/sync.md §2; notes/principles.md Fast by construction): holds except (broken at the root) work-grows-past-change, which lists each case.
- **A body leaves a reader's store only for a reason every holder sees after one exchange** (spec/sync-judgement.md principle): holds except covered-drop-final; drop-rejoin-robust (untested end to end, a lingering missing mark).
- **A deposit is the one way a non-writer adds an entry** (spec/sync-deposits.md principle): holds (two of its rules untested: untested-rules).
- **A peer's word changes only what it holds; every message costs bounded work; no unbounded allocation** (spec/sync-hostile.md principle, §1): holds except (broken at the root) resource-limits (rule: spec/sync-hostile.md §2 "Memory is bounded per connection and per input, not node-wide"); work per message linear in a peer's filter with no rate limit (rule: spec/sync-hostile.md §2); dispute-writes-kept-uncharged; dial-candidates (a hostile writer points dials at a victim); eph-node-cost-bounds; perm-hostile-path-joins-components.
- **A store takes only what verifies under its own head, the thing's current epochs as its role entries give them** (spec/sync-store.md principle): holds except store-stamp-revert-uncharged and restamp-in-hand-not-taken.
- **A lost or replayed message costs a re-read, never a wrong view** (spec/sync-streams.md principle): holds (sims of lost messages and crashes) except a store failure after a take loses a reopen, and a failed transaction loses drained wakes (sync-unbuilt, Redelivery, Wakes drained).
- **Each side opens S only on its own proof; connecting never depends on what the other holds** (spec/sync-opens.md principle): holds.
- **Status says only what is true now, per unit** (spec/sync-status.md principle): holds except the API calls every commit page's history complete (`history_complete` unused) and a source's covering snapshot never counts (sync-unbuilt, Status and API).

## Versioning (spec/versioning.md)
- **Old data readable forever; the wire only grows; no migrations** (top, §1): unknown: binds released formats only and none is released (spec/overview.md Pre-release); a compatibility check against earlier revisions would check it (schema-compat-check).
- **Nothing a node cannot interpret is discarded, rejected or crashed on** (§2 Parking): holds.

## Design principles (notes/principles.md)
- **Things are all made of the same stuff; how a thing came to exist matters to nothing afterwards** (Shape of the design): holds except a thing's epochs deriving from its mint admin's while the record grant stands, which changes cost and, for a grant without history through a holder, what is read (history-less-grant).
- **No incidental dependence** (Shape of the design): holds except covered-drop-final, reach-page-linked-twice, end-link-before-its-seed, purge-floor-exact-ts-ties, idle-write-decides-removal (a write of a party that held its role in no reading decides a removal), paired-node-grant-to-its-account (how the author holds the account).
- **No designated node; no stall without bound** (Shape of the design): holds except (broken at the root) waits-on-a-designated-node, which lists each case (rules: spec/sync-hostile.md §2, a junk deposit and a filled deposit budget).
- **History is verified or absent; exposed only where retention keeps it** (Users and options): holds except the API calls every commit page complete (sync-unbuilt); a grant without history through a holder reads all of a thing's history where its epochs are random (history-less-grant).
- **Close leaks; no markers kept "to know"; repeated writes and making and releasing things grow nothing without bound** (Shape of the design; notes/test-scale.md Scale): holds except zero-growth (set tombstones, a removal's list), role-class-live-bodies-kept (rule: spec/commits.md §5 Kept while live, "for good"), rotation-names-grow, seq-dead-records-grow, told-grantee-storage.
- **Forks are permanent; no rule waits for a dispute to settle** (Users and options): holds (open questions: walk-open-readings; one side per party: forks).
- **Options keep their property** (Users and options): holds except a late purge of a replacer, where purge on replace's erasure meets "purging brings back what it replaced" (covered-drop-final, tess-call).
- **An app engages with any state osis allows; it never crashes on or refuses it** (Core permits): holds except the app refuses to start on a removed node's store (app-removed-node).
- **The spec defines the implementation** (Rewriting an area): holds except spec-code-gaps (schema limits among them), stated-path-certificates, and models still cutting lists into leaves (models-read-list-leaves).

# Deprecated terms and concepts
> Summary: The one registry of old words and concepts (each is gone or listed here): a table of those still in the repo (where, why, what removing takes), and one line per retired sense with what stands in its place.
> Priority: low
> Tags: naming

Everything below is **deprecated**: never build on it, never add a use. Where a row points to another issue, that issue owns the work; this one only keeps the list whole. Not counted: `docs/` (refreshed on request), notes/complaints/ (history logs), libs/kit/patches/ (vendored), and words with another, current sense (the last paragraph). The current words: notes/terms.md.

## Still in the repo
| Term or concept | New word | Where it remains | Why | Removing takes |
|---|---|---|---|---|
| **host** for the shared dogfood node: `tools/dogfood-member.sh host`, its unit names (`osis-dogfood-host-*`) and store dirs (`host-<short>`); notes/dogfood.md's commands of the pinned build (`group add`, `accept` taking up tickets) | the shared **node**; grants (notes/dogfood.md) | tools/dogfood-member.sh, notes/dogfood.md | the running deployment is that build | the next dogfood rebuild (notes/dogfood.md) |
| **sid**, `Sid`: short for the retired sync ID | `Tid`, `unit_tid` (Gone, sync ID) | osis-sync's test harness (`harness/sid.rs` `Sid`, `sid` in its tests) | left while sync's retention rebuild edits those tests (`streams.rs`) | rename them, then refuse `\bsid\b` in `tools/policy.py` |
| **grant signal**, grant fires and signal stubs | a grantee learns of a grant by being told (a locator) or by what it already syncs | notes/dogfood.md (the pinned build) | the running deployment | the dogfood rebuild (it owns the host's entry), then drop `DEAD_WORDS_OK` for it in `tools/policy.py` |
| **`holds.0`** (a thing's strong and weak references) beside role **holders**: one word for two unrelated concepts | none yet (Tess: a possible refactor; no alternative proposed) | schema/core.osis, spec/data-model.md, code and notes throughout | the clash with "holder" | Tess's call on a name |
| **`sync.0`** and its steps, **delete keys** | heads by current covering epochs (spec/sync-store.md §3); Deletes by a head write key | notes naming the old build on purpose: thing-cost (figures measured on it, labelled), write-authority (rejected options), representation (the audit of the earlier design); ignore labels naming when a test broke (sync `flows.rs`, `holding.rs`) | labelled history | re-measure thing-cost |
| **frontier** for a lowering's list (`frontier` in schema/core.osis, `Header::frontier`, the `frontier` modules and identifiers); a snapshot's `Frontiers` (spec/crdt.md §8) is another thing | a lowering's **list** (spec/validity.md §1.7) | schema/core.osis, code, notes | one word for two things | rename type, fields and identifiers of the lowering's sense only |
| **purge right**, **right holder**, "holds the right" | a request or node that **may purge** a delta (spec/history.md §2 Who may purge) | code comments and identifiers (`holds_right`, `judge_right`), roles-model, notes | a noun for a verb, with three kinds where two roles say it | rewrite each comment; rename the identifiers |
| **kept history**, **keep at least**, **compaction snapshot**, **role-class**, **examined again**, **whole replace** | **accessible history**, **keep bound**, **snapshot**, **role aspect** and **role part**, **judged again**, **own replace** | tests, notes, error strings | two names for one thing | reword where met; then refuse them in `tools/policy.py` |
| **parked** for a commit stamped ahead of the clock | **pending**; parked is what this build cannot interpret (spec/versioning.md §2) | engine tests | one word for two things | reword |

## Gone
Each line: the retired sense, what stands in its place, where it lives. A word may come back with a new, legitimate sense, so the list names senses, not words. A word with no other sense is refused by `tools/policy.py` (`DEAD_WORDS`, `ROLE_WORDS`, `STUB_DEAD_WORDS`; "refused" below); tools/code_refs.py skips this list.
- **Per-thing leaves** of a lowering's list (an entry naming its commit's parts on one thing): an entry names its commit whole (spec/validity.md §1.1 Terms; notes/whole-commits.md).
- **cut** for a grant without history or the read rotation it makes (refused as identifiers: `Cut.tla`, `CutTo`, `X_cut`, `tests_cut`, `OSIS_CUT_`): a **grant without history** (spec/keys.md §8 Without history, §17 Granted without history; engine `rotation::tests_without_history`). **Cut** keeps one sense: a lowering of a hop below what a delta needs (spec/validity.md §2.1).
- **cut** for the parts of a commit a certificate copy holds (S's cut, the walk's cut, cut to keys; refused: `copy_cut`, "walk's cut", "cut to keys", "cut copy"): an **excerpt** (spec/sync-judgement.md §2 Copies).
- **cut** for the things the sync set's walk passes no path through: they are **sourced away** (spec/sync-set.md §4; `Closure::away`).
- **actor chain** (refused; vision/implementation.md still uses it, issues/vision-inconsistencies.md): a commit's **path**; a chain of things each minted with the one above is a **record chain**.
- **signer** (refused in prose and in Rust identifiers by `tools/policy.py` `signer_idents`): the thing a commit is signed as is its **author**, the header field `author` (spec/wire.md §4 field 1; `Header::author`). Key grants are `roles.0` entries keyed by the key. A unit's signing keys are `Engine::signing_keys`.
- **demote**, **demotion**, **demoter** for a role change (refused, but crdt's cycle break): a **lowering** (`Engine::lower`; spec/keys.md §5 Carried lowerings).
- **revoke**, **revocation** (refused, but the lines Still in the repo names): a **removal**; a link is **ended** (`Osis::end_link`).
- **rights**, the **right to** an act, where a role is meant (refused): the **role**, named (notes/terms.md, Right).
- **key actor** (refused): a thing minted with a key (spec/keys.md §1 Epochs and keysets).
- **account root** (refused): an **account**, an ordinary thing (notes/accounts.md); a node's **node thing** (spec/sync-set.md §1).
- **node root** (refused; vision/abstract-model.md still uses it, issues/vision-inconsistencies.md), a second local thing per node holding its strongs: the **node thing**, which holds the node's roles and its strongs (spec/sync-set.md §1).
- **client actor**, **main actor**, **own actor**, **link actor** (refused): a client's thing, the node itself, a node's own things, a link's thing (notes/terms.md, API words).
- `UnknownActor` (refused), **actor** for a holder, a link's thing or a lost thing: `UnknownKeys`, `HolderKind::Thing`, `Holder::thing`, `LinkId::thing`, `LostAccess::thing`.
- **actor** for a part played in a commit (refused: "through an actor", "foreign actor", "reading-only actor"): the commit's **path** (notes/terms.md, Actor).
- **actor** for the thing whose keys, secrets or units are meant, the thing its epochs derive from, or a proven thing (refused where a pattern tells it apart: "secret actor", "unit's actor", "proven actor", the old identifiers such as `ActorEpochs`): **thing**, **holder** (notes/terms.md, Actor).
- **holder actor**, **actor grant** (refused): a **holder** (for keys), its **grant** (spec/keys.md §2 Holders for keys).
- **custody**, account **thing lists**: none; an account is an ordinary thing.
- **card** for a thing's published keys (`:<A>:card.0`), **contact card**, **externally grantable** (refused): a node grants to A by reading a thing A holds a role on, or from keys shown by hand (notes/keys-holders.md).
- **inbox** (refused), for an account's inbox thing (the `inbox` field of `keys.0`) or sync's deposits: none; a non-writer adds an entry by a deposit (spec/sync-deposits.md).
- **grant signal** (`grant@~0`), a **grant from outside** (refused but as Still in the repo names): a grantee learns of a grant by being told (a locator) or by what it already syncs.
- **public profile** by default: a profile is an ordinary thing the account admins, public only where an app grants the public on it (notes/stubs.md).
- **node card** and `reach.0` (refused), `node.0`: a node's entries in `dial.0` (spec/sync-transport.md §3).
- **chain write** (refused): a write on the writer's own path (spec/validity.md §1.7 List).
- **signing chain**, account **epochs** and **sides** (refused): a node signs as its node thing (spec/sync-set.md §1).
- `Engine::me`: `Engine::tid`.
- **device** for a node: a **node** (notes/terms.md).
- **thief**, **theft**, **stolen** node or key, **accomplice**, **ex-admin** (refused): a **removed** admin, writer, holder or key; a **hostile** party by what it does (notes/terms.md, Removed admin). **malicious** (refused): **hostile**.
- **kiosk** (refused): a lowering to write with the may-grant flag.
- **offer** for a grant fire or a pairing hand-over: a **locator** (spec/wire.md §10).
- **public link** (refused): a **locator** (`Locator`, `Osis::locator`).
- **entry credential**, **entry box**, **static entry**, **public entry**, **claim set**, `claims_hash` (refused): a holder's **claim** (spec/sync-store.md §3).
- **role entries** of a thing for its role-class data (roster, key grants, keysets, boxes, actor flag; refused: "role entries give", "minted with its role entries"): its **role parts** (spec/keys.md §7 Roles secrets). A **role entry** is a store's alone: an entry of a role commit, a purge-request commit or a record blob (spec/sync-store.md §6 Role entries).
- **entry** for what a boxing commit carries per holder, **entry block**, **entry page** (refused): a **claim**, **claim block**, **claim pages** (spec/sync-store.md §3). "Entry" is a store's alone.
- **sync ID** (refused, `SyncId` and `sync_id` too): the thing's tid, which its **unit** is synced under (spec/sync-store.md §2); `Tid` in code, `unit_tid` where a name must say which.
- **claim** for the holder's Ed25519 pair, **head claims**: its **claim key**, **head claim keys**.
- **claim key** for the sync epoch's X25519 pair: its **step key**; the private half the **step secret**.
- **notice** for a role commit's per-connection copy, **tells**, **by role** (`ByRole`, refused), the **Departed rule** (refused), **read-secret** and **sync-key credentials** (refused), **Behind**, the **claim walk** and **sync copy** (refused), **holders by copies** (refused), a **step without rotation** listing readers, **step-key erasure**: one open rule (spec/sync-opens.md §4), claims and `Head` (spec/sync-store.md §3, §6).
- **several sync IDs** per thing, "greatest wins" (refused): one unit per thing, under its tid (spec/sync-store.md §2).
- **genesis seed**, **genesis step** (refused): none.
- **Owner** of a sync ID, the **Owner rule** (refused): none; every holder and store judges the head from the thing's role parts (spec/sync-store.md §3).
- **ticket** (the reference kind, `ticket@~0`): grants belong to the thing granted and sync with it. TLS session tickets are another sense.
- **removal notice** (`removal@~0`), a remover's **errand**, eager delivery of removals: none; a removal is **evidence** where a held write's path uses it (spec/sync-judgement.md §2 Evidence of a unit) and reaches a far thing with its next rotation.
- **chain certificate**, the **author's chain**, "closed under authors": a commit states its path and is judged along it (notes/evidence-derivation.md).
- **sole certificate**: a certificate copy is judged as any entry (spec/sync-judgement.md §3).
- **taken** grants, **accepting** or **taking up** a grant: none; a node's role is by the grants of what it syncs (spec/sync-set.md §2).
- **suspect** flags and repair, **state digest**: none; a dropped body counts as never received.
- **group** as the unit of sync (**subgroup**, **synced group**, **retainer**, **release request**, **grant copy**, **tied grant**, **sync record**, **unsync**): node closure, sync unit, tag, release, grant (spec/sync-set.md §2, §3).
- Kinds of node (**serving**, **blind**, **storage**, **keeper**, **host** node), **admission**, **keep lists**: no node is a kind; a peer, a source (spec/sync-set.md §2).
- **upload**: an entry is **logged** and **held** (spec/sync-store.md §5).
- **label** for a sync ID (`osis-label`, `label.0`): the thing's **tid**.
- The **person** actor: an **account**. **Saved peers**: a thing's `dial.0`.
- **plain thing**, **keyed thing**, **thing with own keys**, **dependent** and **independent thing**, **promotion** of a thing (refused but in the files `DEAD_WORDS_OK` names: two engine tests under concurrent edits, labelled rejected designs, an old measurement): a thing, whose epochs are **derived** or **random** (internal, notes/terms.md, Derived epoch); "given random epochs" for a promotion; "minted with X" for a dependent of X. **first admin**, **base actor**: mint admin. **reader actor**: the thing whose epochs it derives from. **owner key**: a thing's key.
- **under** X, **minted under** X for minting (refused: "minted under", "mints under"): **minted with admin X** (notes/terms.md, Mint admin).
- the retired tid tag 1616: nothing.
- The models' **chained** sets: evidence takes every grant write on a stated path's grants (spec/validity.md §3 Evidence of a commit).
- **edge** for a role grant (refused: "edge write", "record edge", "edge-class", "edge departure", "admin edge", "direct edge", `EdgeWrite`, `EdgeOp`, `EdgeLog`, `Reason::Edge`): **grant**, **grant write**, **record grant**, **grant-class**, **grant departure** (notes/terms.md, Grant).
- **key part**, **edge pieces**, **public pieces**, **held for keys**, **sealed copy** (refused): a unit carries what it references and its chain holders' stubs (spec/sync-set.md §2 Stubs).
- **Following by the public entry** (`follows_public`, `by_public`, refused): X's stub carries the public's grant.
- **Keys-open travel** (refused): chain-holder stubs carry a hop's removal (spec/sync-set.md §2 Stubs).
- The **keys** source class: the **stub** class (spec/sync-opens.md §4).
- **sync alone** (refused): the sync-only excerpt of a stub; "holding only sync".
- **maker**, **minter**, **making commit** (refused): **minted**, **minting**, the **minting node**; an epoch's **rotator**, a link's **sharer**, a fire's **sender**, a commit's **author**, an app's **developer** (notes/terms.md, Who did it).
- `WallMs` (refused): `osis_base::Time`.
- **standing admin** (refused): an **untimed admin** (notes/api.md, The last admin).
- **standing judgement** (refused): a judgement letting a part in is **judged again** when an input moves (spec/commits.md §4 Judged again).
- **standing** of a holder for key access, **standing for keys** (refused): its **tenure**; a grant write **taken in for keys** (spec/keys.md §2 Key access, §12).
- a minting's **standing** and **end**: the witness is the minting ordered last, by when mintings **go** (spec/history.md §11 Witness).
- a delta that **stands**, a grant write that **stands**, a cause that **stands**: a delta **upheld** (spec/validity.md §2.1), a grant write that **fits** (spec/keys.md §6), a cause **in force** (spec/keys.md §11).
- **end** or **timed admin write** for a write putting a later `until` on an admin grant: a grant write, no lowering (spec/validity.md §1.1). **End** of a sync epoch: the rotation superseding it.
- **ended** open or member, **ending entries**, **ending marks** (refused): an **outdated** open or member, its epoch's **superseding entries**, what decides them (spec/sync-opens.md §6). Ended keeps its ordinary sense: a link, grant, pass or connection ends.
- **readable end** (refused): a role commit's **readable excerpt** (spec/sync-judgement.md §2).
- **way in** (refused) for a claim or a holder's grants: its **claim**; its grants.
- **placement** keeping a thing in a unit: a **strong reference** (spec/sync-set.md §2).
- **reach** as a role or relation between things, **reachability** tied to admin structure: none; a locator **reaches** its target, otherwise "reach" is the plain verb (notes/terms.md, Locator).
- A model's named **limit** ("the ignorant-rotation limit", "the Carried limit", `NoLeakLimit`; refused): the weaker property itself, as the spec states it (e.g. spec/keys.md §12 Sealing: a keyset made without knowing a removal is sealed to).
- **accepted** leak or limit (refused): **a violation of the strict model**, a low issue (notes/terms.md, Accept).
- **external signal** (`@` keys), **external fire**, **sealed fire**, the **read key in force**, **stranded notice** (`stranded@~0`), `STRANDED_LIFETIME` (refused): none; only a thing's writers fire its signals, and a stranded node reports itself by a Stranded message (spec/sync-status.md §4 Stranded).
- **dispute**, **admin dispute**, **fight** for a fork (refused; `Dispute`, `DisputeId`, `DisputeInfo`, `DisputeDetected`, `on_dispute`, `Osis::disputes`, CLI `disputes`, engine `Fight`): a **fork**, an **open fork** (spec/validity.md §5; `Fork`, `ForkId`, `ForkInfo`, the `fork` notification, `Osis::forks`, CLI `forks`). A **disputed** thing, write or lowering: a **forked** thing, a **contested** write.
- **fork** for epochs of one role none of which supersedes another, made by concurrent rotations (**forks stand**, an epoch's **forks**, a **forked role**, an **ignorant fork**; refused where a pattern tells it apart): **concurrent epochs** (spec/keys.md §1; notes/terms.md, Concurrent epochs); an ignorant one is an **ignorant keyset**. A **fork** is of a thing (spec/validity.md §5).
- **kept unread**, **keeping** a thing **unread**, **keeper** for a node holding a thing with the sync secret only (refused but `keeper`'s other senses below): keeping it **in a blind store** (spec/sync.md §3; notes/terms.md, Blind store).
- **group** as a role holder, "a group's members", "through a group" (refused): a thing, an actor; holders are things, keys and the public (notes/terms.md, Holders).

## Writing rules for any pass
- Not word replacement: read each use and rewrite what carries the wrong implication or is plain confusing, e.g. wherever "actor" stands for a holder or a thing on a path (an actor is a thing with the actor aspect, notes/terms.md), a mint admin as special to an app, or a team as a kind of thing.
- **Never call an old concept by a new name.** Where the built thing is still the old concept, keep its word and make only the edits that are right looking forward. A section may be marked for deletion or rewriting once a named change lands; that is allowed, not required.

Not old terms (other senses, kept): **demote**, **demotion** for crdt's cycle break (spec/crdt.md §6.2, `linearize`); **group** for a commitment group in a blob prefix, a group chat, a process group; **item** for a list item; **host** for a network or platform host and in **hostile**; **label** for a UI text label (kit, app, Masonry) and a run's or job's name in test tooling (`testenv`, `costs`, the roles-model's checks); **placed**, **placement** for positions in a crdt sequence or the paged store, a step placed in a step tree (`per_unit::steps::Placed`), a key a step places; **device** for a machine (a phone, the GPU's) and a store's storage (store tests' `Device`); **box** in the encryption sense (a sealed or symmetric box, spec/crypto.md, spec/wire.md §7), for a machine ("this box", notes/build.md) and outpost's **box** (notes/outpost.md); **tombstone** for sync's delete tombstones and crdt element tombstones (never for a purged write); **chained** in osis-crdt; **vouch** for addenda and snapshots; **accept** for a connection or an answer; **admit** for the relay gate and memory commits; **keeper** for a connection-lived thing's keeper accounts (issues/connection-lived-data.md), a link's seed keeper (notes/accounts.md) and a test's node keeping a setting; **a thing **forked** in the plain sense of a theme or a crdt replica in tests; **shared here** for a unit in a connection's shared set; **unsynced** for a write whose sync to disk failed (`Fault::Unsynced`) or a channel not synced; a node's or a forger's **own keys**, a thing's **secrets of its own** (its random epochs); **dependent**, **dependents** for a dependency graph's (kit's view graph, crates in tools/test_select.py, waits in the engine) and in "order-dependent"; **promote**, **promotion** of a deposit or a held body into a store (spec/sync-deposits.md §2); made or created **under** an epoch, a lock, a grant or an element view; **team** in demo data ("Team standup"); the app's **Person** kind, an address-book contact; `on_change`/`Change<T>` (a value changing, notes/api.md); **server** for a chat community (notes/realms.md) and in third-party names; **blind** as the header's 16 random bytes (spec/crypto.md §4 Path entry); **open** for opening a unit, a blob or an epoch's boxes; **batch** for a group of store writes, records or events; **demote** for crdt linearize's cycle break (spec/crdt.md §6.2); **ended**, **ending** for what has a span: a grant's `until`, a link, a stream, a pass, a connection, a subscription, a shared-set member (a thing is never ended but **destroyed**).

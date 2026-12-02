# Deprecated terms and concepts
> Summary: The one registry of old words and concepts (Tess: each is gone or listed here): a table of those still in the repo (where, why, what removing takes), and one line per retired sense with what stands in its place.
> Priority: low
> Tags: naming

Everything below is **deprecated**: never build on it, never add a use. Where a row points to another issue, that issue owns the work; this one only keeps the list whole. Not counted: `docs/` (refreshed on request), notes/complaints/ (history logs), libs/kit/patches/ (vendored), and words with another, current sense (the last paragraph). The current words: notes/terms.md.

## Still in the repo
| Term or concept | New word | Where it remains | Why | Removing takes |
|---|---|---|---|---|
| Rule words where a role is meant in Tess's files: **revocation** (revoke), **rights** | **removal** (remove; spec/permissions.md, notes/terms.md); **role** (notes/terms.md, Right) | spec/requirements.md (revocation: "Revoking the author on one thing", "removing a reference revokes none", "One joiner is revoked only together with the link"; rights: "removed by those with the right to", "need the rights the durable write would need", "grants no rights", "Rights held by different parties never combine", "a party with the right to change the keys", "a current holder with the right to change keys") and README.md ("granted and revoked", "grants the holder rights"), and the notes, models and tests quoting them; the revocation lines exempt in `tools/policy.py` `ROLE_WORDS_PENDING` | spec/requirements.md and README.md change only with Tess | Tess's wording for those lines, then drop `ROLE_WORDS_PENDING` and update the quotes |
| **stated limit** (a fact that weakens a property, stated beside it); a model's named **limit** ("the ignorant-rotation limit", "the Carried limit") | the weaker property itself, as the spec states it | notes/principles.md (Cut tentacles and cruft: "a stated limit"); the named limits in core/test/tla/rotation (README, Depth0.tla, Withdrawn.tla, D0_above_g2_mark.cfg, D0_via_late.cfg) and net/NetStream.tla | principles.md is Tess's wording; the named limits predate the rule | principles.md's wording to Tess; each named limit rewritten as the property it weakens (spec/crypto.md §4 Holders, Carried), as the "stated limit" uses were; `tools/policy.py` refuses "stated limit" outside principles.md |
| **host** for the shared dogfood node: `tools/dogfood-member.sh host`, its unit names (`osis-dogfood-host-*`) and store dirs (`host-<short>`); notes/dogfood.md's commands of the pinned build (`group add`, `accept` taking up tickets) | the shared **node**; grants (notes/dogfood.md) | tools/dogfood-member.sh, notes/dogfood.md | the running deployment is that build | the next dogfood rebuild (notes/dogfood.md) |
| **Per-thing leaves** of a lowering's list | whole commits (notes/whole-commits.md) | roles-model `paths` (`View::leaves`, `Rules::evidence_leaves`), held-model's `Lists::Unit` control, osis-perm `List` and its tests | a lowering's list names each commit whole; making the models whole moves verdicts | issues/models-read-list-leaves.md |
| **signer** in prose for the thing a commit is signed as ("its signer", "the signer") | its **author** (notes/terms.md, Signed as) | code comments (about 190) | the header field and code fields are named `signer` | a code-comment sweep, then a policy pattern for the prose forms |
| "grant signal" in spec/requirements.md (Offline and network: "from a grant signal or from something it already syncs") | a grantee learns of a grant by being told (a locator) or by what it already syncs | spec/requirements.md (its rewording: issues/requirements-wording.md); notes/dogfood.md (the pinned build) | Tess's file; the running deployment | Tess's wording, the dogfood rebuild; then drop `DEAD_WORDS_OK` for it in `tools/policy.py` |

## Gone
Each line: the retired sense, what stands in its place, where it lives. A word may come back with a new, legitimate sense, so the list names senses, not words. A word with no other sense is refused by `tools/policy.py` (`DEAD_WORDS`, `ROLE_WORDS`, `STUB_DEAD_WORDS`; "refused" below); tools/code_refs.py skips this list.
- **demote**, **demotion**, **demoter** for a role change (refused, but crdt's cycle break): a **lowering** (`Engine::lower`; spec/crypto.md §4 Carried lowerings).
- **revoke**, **revocation** (refused, but the lines Still in the repo names): a **removal**; a link is **ended** (`Osis::end_link`).
- **rights**, the **right to** an act, where a role is meant (refused): the **role**, named (notes/terms.md, Right).
- **key actor** (refused): an independent thing minted with a key (spec/permissions.md §3).
- **account root** (refused): an **account**, an ordinary thing (spec/permissions.md §8); a node's **node root** (spec/sync-set.md §1).
- **client actor**, **main actor**, **own actor**, **link actor** (refused): a client's thing, the node itself, a node's own things, a link's thing (notes/terms.md, API words).
- `UnknownActor` (refused), **actor** for a holder, a link's thing or a lost thing: `UnknownKeys`, `HolderKind::Thing`, `Holder::thing`, `LinkId::thing`, `LostAccess::thing`.
- **holder actor**, **actor grant** (refused): a **holder** (for keys), its **grant** (spec/crypto.md §4 Holders).
- **custody**, account **thing lists**: none; an account is an ordinary thing.
- **card** for a thing's published keys (`:<A>:card.0`), **contact card**, **externally grantable** (refused): a node grants to A by reading a thing A holds a role on, or from keys shown by hand (notes/key-holding.md).
- **inbox** for an account's inbox thing (the `inbox` field of `keys.0`; "inbox thing" refused): none; sync's deposit inbox keeps its word (notes/sync-inbox.md).
- **grant signal** (`grant@~0`), a **grant from outside** (refused but as Still in the repo names): a grantee learns of a grant by being told (a locator) or by what it already syncs.
- **public profile** by default: a profile is an ordinary thing the account admins, public only where an app grants the public on it (notes/stubs.md).
- **node card** and `reach.0` (refused), `node.0`: a node's entries in `dial.0` (spec/sync-transport.md §3).
- **chain write** (refused): a write on the writer's own path (spec/permissions.md §5.1 Frontier).
- **signing chain**, account **epochs** and **sides** (refused): a node signs as its node thing (spec/sync-set.md §1).
- `Engine::me`: `Engine::tid`.
- **device** for a node: a **node** (notes/terms.md).
- **offer** for a grant fire or a pairing hand-over: a **locator** (spec/wire.md §10).
- **public link** (refused): a **locator** (`Locator`, `Osis::locator`).
- **entry credential**, **entry box**, **static entry**, **public entry**, **claim set**, `claims_hash` (refused): a holder's **claim** (spec/sync-ids.md §3).
- **entry** for what a boxing commit carries per holder, **entry block**, **entry page** (refused): a **claim**, **claim block**, **claim pages** (spec/sync-ids.md §3). "Entry" is a store's alone.
- **claim** for the holder's Ed25519 pair, **head claims**: its **claim key**, **head claim keys**.
- **claim key** for the sync epoch's X25519 pair: its **step key**; the private half the **step secret**.
- **notice** for a role commit's per-connection copy, **tells**, **by role** (`ByRole`, refused), the **Departed rule** (refused), **read-secret** and **sync-key credentials** (refused), **Behind**, the **claim walk** and **sync copy** (refused), **holders by copies** (refused), a **step without rotation** listing readers, **step-key erasure**: one open rule (spec/sync-opens.md §4), claims and `Head` (spec/sync-ids.md §3, §6).
- **several sync IDs** per thing, "greatest wins" (refused): one sync ID per thing, its tid (spec/sync-ids.md §2).
- **genesis seed**, **genesis step** (refused): none; a thing's steps hang off its tid as roots (spec/sync-ids.md §2).
- **Owner** of a sync ID, the **Owner rule** (refused): none; every holder judges steps by admin writes (spec/sync-ids.md §2).
- **ticket** (the reference kind, `ticket@~0`): grants belong to the thing granted and sync with it. TLS session tickets are another sense.
- **removal notice** (`removal@~0`), a remover's **errand**, eager delivery of removals: none; a removal is **evidence** where a held write's path uses it (spec/permissions.md §4) and reaches a far thing with its next rotation.
- **chain certificate**, the **author's chain**, "closed under authors": a commit states its path and is judged along it (notes/evidence-derivation.md).
- **sole certificate**: a certificate copy is judged as any entry (spec/sync-judgement.md §2).
- **taken** grants, **accepting** or **taking up** a grant: none; a node's role is by the grants of what it syncs (spec/sync-set.md §2).
- **suspect** flags and repair, **state digest**: none; a dropped body counts as never received.
- **group** as the unit of sync (**subgroup**, **synced group**, **retainer**, **release request**, **grant copy**, **tied grant**, **sync record**, **unsync**): node closure, sync unit, tag, release, grant (spec/sync-set.md §2, §3).
- Kinds of node (**serving**, **blind**, **storage**, **keeper**, **host** node), **admission**, **keep lists**: no node is a kind; a peer, a source (spec/sync-set.md §2).
- **upload**: an entry is **logged** and **held** (spec/sync-ids.md §5).
- **label** for a sync ID (`osis-label`, `label.0`): a **sync ID**.
- The **person** actor: an **account**. **Saved peers**: a thing's `dial.0`.
- **plain thing**, **keyed thing**, **thing with own keys**: dependent, independent thing. **first admin**, **base actor**: mint admin. **reader actor**: its independent. **owner key**: a thing's key.
- **under** X, **minted under** X for minting (refused: "minted under", "mints under"): **minted with admin X** (notes/terms.md, Mint admin).
- the retired tid tag 1616: nothing.
- The models' **chained** sets: evidence takes every grant write on a stated path's grants (spec/permissions.md §4).
- **edge** for a role grant (refused: "edge write", "record edge", "edge-class", "edge departure", "admin edge", "direct edge", `EdgeWrite`, `EdgeOp`, `EdgeLog`, `Reason::Edge`): **grant**, **grant write**, **record grant**, **grant-class**, **grant departure** (notes/terms.md, Grant).
- **key part**, **edge pieces**, **public pieces**, **held for keys**, **sealed copy** (refused): a unit carries what it references and its chain holders' stubs (spec/sync-set.md §2 Stubs).
- **Following by the public entry** (`follows_public`, `by_public`, refused): X's stub carries the public's grant.
- **Keys-open travel** (refused): chain-holder stubs carry a hop's removal (spec/permissions.md §4).
- The **keys** source class: the **stub** class (spec/sync-opens.md §4).
- **sync alone** (refused): the sync-only cut of a stub; "holding only sync".
- **maker**, **minter**, **making commit** (refused): **minted**, **minting**, the **minting node**; an epoch's **rotator**, a link's **sharer**, a fire's **sender**, a commit's **author**, an app's **developer** (notes/terms.md, Who did it).
- `WallMs` (refused): `osis_base::Time`.
- **way in** (refused) for a claim or a holder's grants: its **claim**; its grants.
- **placement** keeping a thing in a sync ID: a **strong reference** (spec/sync-set.md §2).
- **reach** as a role or relation between things, **reachability** tied to admin structure: none; a locator **reaches** its target, otherwise "reach" is the plain verb (notes/terms.md, Locator).
- **accepted** leak or limit (refused): **a violation of the strict model**, a low issue (notes/terms.md, Accept).
- **external signal** (`@` keys), **external fire**, **sealed fire**, the **read key in force**, **stranded notice** (`stranded@~0`), `STRANDED_LIFETIME` (refused): none; only a thing's writers fire its signals, and a stranded node reports itself by a Stranded message (spec/permissions.md §4 Stranded).

## Writing rules for any pass (Tess)
- Not word replacement: read each use and rewrite what carries the wrong implication or is plain confusing, e.g. wherever "actor or not" is treated as a property a thing has outside any commit, a mint admin as special to an app, or a team as a kind of thing.
- **Never call an old concept by a new name.** Where the built thing is still the old concept, keep its word and make only the edits that are right looking forward. A section may be marked for deletion or rewriting once a named change lands; that is allowed, not required.

Not old terms (other senses, kept): **demote**, **demotion** for crdt's cycle break (spec/crdt.md §6.2, `linearize`); **group** for a commitment group in a blob prefix, a group chat, a process group; **item** for a list item or a requirements item; **host** for a network or platform host and in **hostile**; **label** for a UI text label (kit, app, Masonry) and a run's or job's name in test tooling (`testenv`, `costs`, the roles-model's checks); **placed**, **placement** for positions in a crdt sequence or the paged store, a step placed in a step tree (`sync_ids::steps::Placed`), a key a step places; **device** for a machine (a stolen device, a phone, the GPU's) and a store's storage (store tests' `Device`); **box** in the encryption sense (a sealed or symmetric box, spec/crypto.md, spec/wire.md §7), for a machine ("this box", notes/build.md) and outpost's **box** (notes/outpost.md); **tombstone** for sync's delete tombstones and crdt element tombstones (never for a purged write); **chained** in osis-crdt; **vouch** for addenda and snapshots; **accept** for a connection or an answer; **admit** for osis-sync's request flow control (`Act::Admit`, `Sessions::admit`), the relay gate and memory commits; **keeper** for a connection-lived thing's keeper accounts (issues/connection-lived-data.md); **shared here** for a sync ID in a connection's shared set; **unsynced** for a write whose sync to disk failed (`Fault::Unsynced`) or a channel not synced; a node's or a forger's **own keys**, a thing's **secrets of its own** (what makes it independent); made or created **under** an epoch, a lock, a grant or an element view; **team** in demo data ("Team standup"); the app's **Person** kind, an address-book contact; `on_change`/`Change<T>` (a value changing, notes/api.md); **server** for a chat community (notes/realms.md) and in third-party names; **blind** as the header's 16 random bytes (spec/crypto.md §7); **open** for opening a sync ID, a blob or an epoch's boxes; **batch** for a group of store writes, records or events; **demote** for crdt linearize's cycle break (spec/crdt.md §6.2); **ended**, **ending** for what has a span: a grant's `until`, a link, a stream, a pass, a connection, a subscription, a shared-set member (a thing is never ended but **destroyed**).

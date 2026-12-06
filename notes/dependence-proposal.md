# Dependent things: the design record
> Summary: The design (built) that replaced dependent and independent things: why being dependent changes behaviour (four root causes), the design that removes all four (epochs derived or random, explicit actors, an address per thing with bags toward keepers, write authority by a bag's current writers), what it deletes, its plain limits, what the joint models (core/test/tla/depjoint, depcarry) check and what they do not, what of the build is open, and Tess's answers. Detail: notes/epoch-derivation.md, notes/write-authority.md, notes/purge-options.md, notes/carriage-design.md, notes/actors-study.md.

## Verdict
No fundamental conflict found. Each part is modelled on its own, keys, store heads and actors together, and carriage with keys (Checked together); every model fails under deliberately weakened rules. Two limits are fundamental and stated as properties (Limits). The build is a rewrite of keys, store authority and carriage, restarted from main; it deletes more than it adds.

## The requirement
Dependence is a representation: per-thing state (address, secrets, keyset, steps) shared with another thing, so that millions of churning things under one admin cost close to their content (Tess: a design property, not Later). The model has no such concept, so it must be invisible:
1. **Same behaviour**: every act allowed on a thing is allowed with the same preconditions, with the same outcome for every party (users, apps, nodes, stores keeping data unread), whatever its representation.
2. **Changes made by whoever causes them**: an act that needs the representation to change must be makeable by whoever may make the act, with what it holds; otherwise it is refused or waits on a designated node.
3. **Near-zero cost while nothing needs more**; dropping dependence (every thing at today's independent cost, ~10-18 KB at rest and a rotation per thing per removal upstream) is not an option.
4. **The mint admin is never special** in a way observable through the API (Tess). Readers may learn what a thing was minted with.

## Four root causes
An audit of every spec rule found about a dozen behaviour, authority and privacy differences between a dependent thing D and the same thing independent D'; all reduce to these:
1. **No address**: D syncs only under units that happen to carry it; writes silently stop crossing between its holders (the most serious face).
2. **Keys all-or-nothing, switched by an admin**: promotion rotates all four roles, which only an admin may make, while others trigger it.
3. **Sealing to a holder needs keys only its rotators publish**: true of an independent thing that holds nothing too; dependence makes the rotator an admin.
4. **The record chain works as authority**: depth cap, delete keys up the chain, an adminless D derived by the removed mint admin's holders, floors.

## The design
**Keys: epochs derived or random** (notes/epoch-derivation.md; model core/test/tla/derive). No dependent or independent state, no promotion. Each role's epoch is derived, `kdf(mint admin's epoch secret, tid, salt)`, or random and boxed, chosen by its rotator: derived when it holds the mint admin's covering epoch and the record grant stands, else random. A thing nothing has rotated stores nothing (implicit salt zero). Conditions, each one a model failure without it:
- a fresh salt per derived rotation, never a counter (concurrent departures would share a secret);
- the mint admin gets KEM keys (once, ~1.2 KB per role, kept) when something minted with it gets a writer that does not reach it through the mint admin, made by that grant's granter, who always may;
- derivation stops at the mint admin's edge: a role a holder outside it holds is derived only as published by a grant, which a rotation of the mint admin never moves; after that rotation the role goes random (notes/epoch-derivation.md, The outside rules).
- From write authority: a derived write epoch's signing key is additively derived (below), so it never reaches a holder outside the mint admin: a write or admin grant to such a holder comes with a random rotation of write by the granter. Read, sync and admin derive by hash and may be boxed anywhere.
Lowering the record grant forces a random rotation by its author (an admin), so derivation ends with the mint admin's role and the mint admin keeps nothing. Derivation reads one hop, so the depth cap goes.

**Holders: explicit actors** (notes/actors-study.md; Tess's direction). Only a thing an admin made an actor (publishing KEM keys, its epochs random from then) may be granted a role; a grant to anything else is refused at once, for every thing alike. Un-making ends its roles as a destroyed holder's (each target rotated when next due), or making is one-way. A model change: vision/.

**Write authority at stores** (notes/write-authority.md; model core/test/tla/heads). A store follows only its bag's thing's current roles:
- per-blob delete keys go: a bag's current writers delete at its stores, as they stamp;
- admin-issued steps go: a rotation commit moves the head, a writer's included, and a store takes a stamp only under an epoch covering every lowering it holds. This also closes a gap real today for every thing (a writer's rotation moves no head until an admin acts);
- a derived write epoch's public key is the mint admin's write public key plus H(that key, tid, salt)·B (Ed25519 additive derivation, own nonce prefix), computed by keepers from the mint admin's keyset: zero bytes per thing.

**Carriage** (notes/carriage-design.md; models: held-model `addresses`, `reconcile`). Every thing syncs among its readers under its own address; nodes keeping data unread keep one bag per kept thing (Tess). Opens are per sharing point (a thing minted with a key or with a grant other than its record grant): every holder of a thing reaches the first one up its record chain, and an unshared thing costs no open. Finding shared things by a per-peer change log: O(change) per reconnect, O(smaller set) at first contact. A reader finds a role through a holder by following the holders on held rosters as stubs. A wanted thing is answered with its record chain, on the answerer's word (the record verifies by tid). A grant gives the past epochs its history setting promises, derived ones included. With keys (model core/test/tla/depcarry), each a model failure without it:
- **Outside M, D's derived epochs are the published ones** (spec/crypto.md §4 Derived epochs, Published): a direct holder or keeper of D moves its head only by D's rotations; a published epoch is judged as a random one boxed to M, so a writer outside M rotates D random once M's newer keyset reaches it (`C_f1`; `E_f1stale` fails `NoServe` without it), and through M an epoch an outside holder lacks is blocked (`E_blocks` fails `Conv` without it). The re-box design (a box naming its epoch of M, logged first) fails finding 1 (`E_f1`).
- **An ended open is served up to where the superseding entry was first logged here** (spec/sync-opens.md §6), M's rotation included, never past it; a direct holder behind catches up by its claim key at the head, a holder through a group at sync by the group's sync-level claim (spec/sync-store.md §3 Claims).
- **Only head epochs open whole**, the head being the current epochs covering every departure the node knows (spec/sync-store.md §3): a removed direct writer's random rotation, concurrent with its removal, is current beside the removal's but not covering.
- **A departure through a holder at sync blocks the thing's head** until a rotation, which its writers make before writing (spec/crypto.md §4 Encrypting under): the removed sync holder holds the epoch through the holder's old keyset.
The held-set log must let a re-judged open move on (credential changes re-judge, spec/sync-opens.md §6), an ended open's position stop at its until, and a lost record list.

## What goes
Dependent and independent things, promotion, the admin's promotion pass and every rule reading them; `MAX_CHAIN_DEPTH` as a validity rule; steps, the step forest, `sync.0` and admin step duty; per-blob delete keys (spec/crypto.md §7 whole, commitments in blob prefixes, delete bases, miskeyed and unjudgeable-by-key states); carriers, bridges, Dependent entry, the local part's log; KEM-key-due waits; "a thing to be granted a role becomes independent first". It removed the faces of being dependent: writes not crossing between holders, the public's read lost at promotion, grants refused or waiting on an admin, the mint admin staying special.

## Limits, stated as properties
- **Purges through other bags**: a purge of a thing reaches the stores of another bag carrying it only through that bag's current writers. A store follows only its own bag's thing's roles and must not learn which thing a blob serves; per-blob keys that keep a non-writer's direct reach all leave removed parties a window, and the one private O(1) form costs a new proof system (notes/purge-options.md).
- **A malicious current writer** can delete entries of its bag at stores and publish a junk write key until an honest writer rotates: availability only, recovered by holders.
- **A malicious reader of the mint admin** M (a reader of D through it): `steps` and `derived` entries are valid only along a path through M (spec/permissions.md §3), so a reader outside M writes none, but one through M can publish a junk step key or a made-up derived epoch. A store or holder outside M then finds no claim at that sync epoch, or counts an epoch nobody holds current, until a writer rotates D (superseding every derived epoch of the salts it lists); with D random only a writer could do this (spec/permissions.md, Same thing, other cost). Nodes through M never read the entries (they derive), and no claim is forged (blocks are signed by the sync key). Availability only.
- **Costs above O(change)**: first contact O(smaller shared set); a role through a holder found in O(holders on a roster) worst case; a shared thing pays a random rotation of each role a holder outside its mint admin holds per rotation of the mint admin, and a thing with a writer outside its mint admin (its write epoch random, sealed to the mint admin) a write rotation by any of its writers after each removal from the mint admin, its stores taking no stamp until then (as an independent thing held by the mint admin at write today); attaching a thing costs its size toward keepers of the enclosing bag.
- Signing stays classical (Ed25519, as the suite is); post-quantum KEM boxes are unchanged, since derived epochs are never sealed to.

## Checked together
Model core/test/tla/depjoint (README there): read and write epochs derived or random, the keyed mint admin, the outside rules (and the re-box design as controls), additive derived write keys never boxed outside the mint admin (a write grant outside it comes with the granter's random write rotation), store heads by current covering write epochs, explicit actors; departures from D (removal by an admin inside or outside the mint admin, self-removal), from the mint admin, and of it (the record grant lowered to read or to nothing), concurrent with grants and rotations. `NoLeak`, `NoMLeak` (no holder outside the mint admin holds its write scalar), `NoStale`, `Live` (whoever may remove or grant makes every rotation needed, keying the mint admin first) and `NoStuck` hold in every instance (largest: 2.2M states). Each fails under a weakened rule:
- a write grant boxing the derived write epoch: the grantee holds the mint admin's write scalar, and once removed derives the removal's own derived write epoch from it and stamps (`E_recon`, `E_reconstale`);
- a store taking stamps under any current write epoch: a grant to x concurrent with x's removal leaves x's epoch current (`E_nocover`); with the covering rule the store refuses it and a writer rotates;
- no keyed mint admin: an outside admin cannot remove x, its random read rotation reaching no holder through the mint admin (`E_unkeyed`).
The epoch model's `S_all` (every action together) does not fit: stopped at 118M states, BFS depth 15, queue still growing, no violation.

Model core/test/tla/depcarry (README there): carriage with keys. Opens per sharing point (M, and D with direct grants) by their epochs, derived (moving with M) or random; claim keys of direct holders, a group's at sync; ended opens; a per-peer position with listing after a dropped record; departures from M, from D (with the removed reader's concurrent random rotation), from a group holding read on D held by a node at sync; a grant concurrent with a rotation; links keeping the writer away from the new holder and the keeper. `NoServe` (no write made knowing a party's departure reaches its node) and `Conv` (once nothing moves, every entitled node linked to the writer through entitled nodes holds every write, readers open it, all agree on the head) hold in every instance (largest: `C_drop`, 278K states); each rule of Carriage above fails one of them when weakened (README, Instances).

## Not yet checked
- Sync and admin epochs apart from read and write, floors and forks of the mint admin in a joint model: depcarry rotates read and sync together, depjoint has no sync (sync and forks are in their own models).
- Carriage with more than one rotator of M or of D through M (depcarry has one), with nodes disagreeing whether a thing is a sharing point, and with holder stubs (held-model `addresses` only, without epochs).
- A writer's sync rotation under derived epochs with an outside grantee below write (write-authority question 3).
- The branch's ~5 failures where a removed reader is still served: the rule is modelled (depcarry `NoServe`), the branch's code untraced; the restart tests it.

## Build order
Built: keys and heads (derived or random epochs, actors, the outside rules with published epochs, heads by current covering epochs, no steps or `sync.0`), carriage (thing and kept units by address, opens per sharing point with finding, wants and found, holder stubs, kept units at readers, ending opens) and purge (a bag's current writers delete; no per-blob delete keys). What is open, by the ignore labels naming this section (`step 3 piece N`, `tools/ignores.py 'step 3'`):
- **Piece 1** (the walk per thing): minting n things costs minutes at 2000 and its work moves with the batch size (issues/minting-work-by-batch.md); fetching again at a new strong; the walk missing a change holder stubs read.
- **Piece 2** (opens and finding): a member closed while away lists its open again (issues/carriage-close-while-away-lists.md).
- **Piece 3** (kept units at readers, holder stubs): units leaving the sync set stop at once (issues/units-stop-at-once.md); a store apart from a reader while the head moved never reopens (issues/store-apart-never-reopened.md); a reader dropping its kept unit at a head move (issues/kept-unit-at-reader-dropped-at-head-move.md); the holder stub bound (notes/carriage-design.md, Open); `first::a_first_sync_of_n_units_*` (issues/many-units-cost.md).
- **Piece 4** (derived epochs at holders outside M): the `order::` fixed histories (issues/order-plain-fails-on-main.md); the tests labelled `untraced since randomize went`.
- **Purge**: no test of a purge reaching another carrying bag's stores once that bag's writer passes (issues/purge-not-prompt-at-carrying-bags.md); issues/freed-chunk-unheld-other-thing.md; `flows::a_reader_joining_after_role_compaction_*` (ignored, untraced).
- **Models**: the steps TLA models (core/test/tla/steps, rotation/StepKeys) to rework as notes/write-authority.md §2 says.
- **Code and models still naming the old design** (dependent things, steps, `sync.0`, delete keys; code marked `interim (notes/dependence-proposal.md Build order)`): issues/deprecated-terms.md (Still in the repo).

## Tess's answers
- **Every holder is an actor, mint admins included**: a thing is minted only with an actor (or a key) as mint admin, so every role holder, by grant or by record, is an actor and the mint admin is represented like any admin. Cost accepted (a chat costs a few KB); nesting is by references, roles by grants (a directory shared means each thing in it gets keys). The keyed mint admin rule goes.
- **Purge**: deletes at a bag's stores by its current writers (notes/purge-options.md option (a)); per-blob delete keys go. Prompt purge at other carrying bags' stores is the goal, left for later: issues/purge-not-prompt-at-carrying-bags.md.
- **Unread keepers**: bags; a commit going to every sync unit it affects is fine; keepers learning a unit's structure, its dependents' included, is dispreferred.
- **The record**: readers may learn what a thing was minted with, so long as the mint admin keeps no authority.
- **May-grant**: liked, but its working in every case is less critical than other properties; narrowing it is acceptable where that fixes a problem. A path gives may-grant only where every hop gives admin or carries the flag (spec/permissions.md §2).

- **Un-making actors**: allowed (as a destroyed holder's roles end).
- **Heads**: any rotation moves the head, no admin steps.
- **Costs** (the mint admin's KEM keys, a shared thing's rotations after the mint admin's, write rotations after removals from the mint admin, holder stubs, a log entry per held-set change per peer sharing the open): fine.
- **Sync through a holder**: a holder's sync secret gives a claim key, so roles held through a holder at sync work, if it works.

## May-grant below write: no wait at the grant
A reader G with may-grant grants an outside actor H read or sync on D whose epochs are derived. Every sync epoch's step secret comes from D's own secrets and its claim epoch (a published derived one's in its `steps` entry), so G computes it wherever it holds D, inside the mint admin or outside it, and H reads at once by its claim whoever granted (notes/adversarial-review-1.md finding 2; notes/epoch-derivation.md).

## Prior art
No surveyed system hides cheap from full. Keyhive gives every document its own key tree and pays a removal once per document; Peergos, Cryptree and WNFS make every document a cheap child and promote on sharing write access; Matrix and MLS pay per room or group. Derivation from the group's epoch is the only known way to make a removal O(1) across many things. Beelay reconciles document sets with RIBLT; additive key derivation is BIP32's and Tor v3's.

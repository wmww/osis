# A thing's representation
> Summary: The design hub keeping a thing's representation invisible (each role derived or boxed, every holder an actor, store authority by a bag's current writers, an address per thing): the requirement, its root causes, limits, joint models, what is open.

## The requirement
Things under one admin share per-thing state (secrets, keys) with it, so that millions of churning things cost close to their content. That is a design property, not a later optimisation. The model has no such concept, so the representation must be invisible:
1. **Same behaviour**: every act allowed on a thing is allowed with the same preconditions, with the same outcome for every party (users, apps, nodes, stores keeping data unread), whatever its representation.
2. **Changes made by whoever causes them**: an act that needs the representation to change must be makeable by whoever may make the act, with what it holds; otherwise it is refused or waits on a designated node.
3. **Near-zero cost while nothing needs more**; every thing at an actor's cost (~10-18 KB at rest and a rotation per thing per removal upstream) is not an option.
4. **The mint admin is never special**: any difference between the mint admin and another admin observable through the API is a bug. Readers may learn what a thing was minted with, so long as the mint admin keeps no authority.

## Four root causes
What breaks the requirement, found by auditing an earlier design that marked a thing D dependent (sharing its mint admin's address and keys) or independent: about a dozen behaviour, authority and privacy differences, all reducing to these:
1. **No address**: D synced only under units that happened to carry it; writes silently stopped crossing between its holders (the most serious face).
2. **Keys all-or-nothing, switched by an admin**: promotion rotated all four roles, which only an admin may make, while others triggered it.
3. **Sealing to a holder needs keys only its rotators publish**: true of a thing with random epochs that holds nothing too; in that design D's rotator was always an admin.
4. **The record chain worked as authority**: depth cap, delete keys up the chain, an adminless D derived by the removed mint admin's holders, floors.

## The design
**Keys: each role derived or boxed** (notes/epoch-derivation.md; models core/test/tla/derive, depjoint). No per-thing mode and no switch between modes. A role is derived while every holder holds it through the mint admin M: its epochs `kdf(M's epoch secret, tid)`, never rotated, nothing stored, moved by M's rotations. Once a grant outside M applies (or the record grant drops below it) the role is boxed for good: its epochs fixed, M boxed like any holder, so M's rotations make them stale at every node alike. A derived write epoch's signing key is additively derived (notes/write-authority.md §3), so it never reaches a holder outside M: a write or admin grant outside M comes with the granter's random rotation of that role. Lowering the record grant forces a random rotation by its author, so M keeps nothing. Derivation reads one hop, so the depth cap goes (issues/derivation-one-hop.md). Every sync epoch's step secret comes from the thing's own secrets, so a reader with may-grant, inside M or outside, grants with a real claim.

**Holders: explicit actors** (spec/keys.md §1 Actors). Only an actor is granted a role; a grant to anything else is refused at once, for every thing alike. Why:
- Sealing to a holder needs a published keyset of its own, written by a node that may rotate its roles; a granter with no role on the holder cannot write one. So someone with roles on the holder must act before any grant, and making an actor is that act: refused grants instead of silent waits. A target needs no act before a grant (a grant boxes the epochs its granter holds).
- An actor's epochs are random: no post-quantum KEM derives public keys, so a derived epoch has no publishable KEM key.
- Every holder is an actor, M included: a thing is minted only with an actor or a key as mint admin, so M is represented like any admin and always publishes KEM keys. The cost: a thing minted with a doc or a chat makes it an actor first (a few KB of keysets); nesting is by references, roles by grants, so a shared directory means each thing in it gets keys.
- Being an actor is the `actor.0` aspect, role-class: admin-only, travelling with role commits, stubs and key commits by the generic rules. Making an actor carries a rotation of all four roles. Un-making is a closing part (spec/permissions.md §1.5 Close), so final: a closed holder holds nothing, for keys or validity, and each target rotates when next due. Under a fork `actor.0` is a register like any; the gate is a writer's check plus "a non-actor holds nothing for keys", never a validity rule reading another thing's flag.

**Write authority at stores** (notes/write-authority.md; model core/test/tla/heads). A store follows only its bag's thing's current roles: a bag's current writers stamp and delete at its stores (no per-blob delete keys); any rotation moves the head, a writer's included, and a store takes a stamp only under an epoch covering every lowering it holds (no admin-issued steps); a derived write epoch's public key is computed by keepers from M's keyset (zero bytes per thing).

**Carriage** (notes/carriage-design.md; models: held-model `addresses`, `reconcile`, core/test/tla/depcarry). Every thing syncs among its readers under its own address; a node keeping data unread keeps one bag per kept thing. A commit going to every sync unit it affects is fine; keepers learning a unit's structure, its dependents' included, is not wanted (issues/keeper-learns-past-promise.md). Opens are per sharing point (a thing minted with a key or with a grant other than its record grant): every holder of a thing reaches the first one up its record chain, and an unshared thing costs no open. Shared things are found by a per-peer change log: O(change) per reconnect, O(smaller set) at first contact. A reader finds a role through a holder by following the holders on held rosters as stubs; a holder's sync secret gives a claim key, so roles held through a holder at sync work. A wanted thing is answered with its record chain, on the answerer's word (the record verifies by tid). A grant gives the past epochs its history setting promises, derived ones included. With keys, each a model failure without it:
- **An outdated open is served only the superseding entries of its epoch** (spec/sync-opens.md §6), judged per entry, never by log position; a direct holder behind catches up by its claim key at the head, a holder through a group at sync by the group's sync-level claim (spec/sync-store.md §3 Claims).
- **Only head epochs open whole**, the head being the current epochs covering every departure the node knows (spec/sync-store.md §3): a removed direct writer's random rotation, concurrent with its removal, is current beside the removal's but not covering.
- **A departure through a holder at sync blocks the thing's head** until a rotation, which its writers make before writing (spec/keys.md §11 Encrypting under): the removed sync holder holds the epoch through the holder's old keyset.

**Forks** (notes/forks-principle.md): a node's side decides which lowerings it applies, and a key or content part naming one it defeats waits there; a write under a shared pre-fork epoch counts on both sides (the ordinary removal race).

**May-grant** matters less than the properties above: narrowing it is acceptable where that fixes a problem. A path gives may-grant only where every hop gives admin or carries the flag (spec/permissions.md §2.3).

## Limits
- **Purges through other bags**: a purge of a thing reaches the stores of another bag carrying it once one of that bag's current writers syncs with them (notes/write-authority.md §4; spec/history.md, Prompt).
- **A hostile current writer** can delete entries of its bag at stores and publish a junk write key until an honest writer rotates: availability only, recovered by holders.
- **Costs above O(change)**: first contact O(smaller shared set); a role through a holder found in O(holders on a roster) worst case (issues/keeper-learns-past-promise.md); a shared thing pays a rotation of each boxed role per rotation of M, and a thing with a writer outside M a write rotation by any of its writers after each removal from M, its stores taking no stamp until then; attaching a thing costs its size toward keepers of the enclosing bag. Also accepted: M's KEM keys, holder stubs, a log entry per held-set change per peer sharing the open.
- Signing stays classical (Ed25519, as the suite is); post-quantum KEM boxes are unchanged, since derived epochs are never sealed to.

## Checked together
Every model fails under deliberately weakened rules (READMEs there, Instances):
- core/test/tla/depjoint: read and write epochs, additive derived write keys never boxed outside M, store heads by current covering write epochs, explicit actors; departures from D, from M and of M (the record grant lowered), concurrent with grants and rotations. `NoLeak`, `NoMLeak` (no holder outside M holds its write scalar), `NoStale`, `Live` and `NoStuck`. Controls include a write grant boxing the derived write epoch (`E_recon`) and a store taking stamps under any current write epoch (`E_nocover`).
- core/test/tla/depcarry: carriage with keys: opens per sharing point by their epochs, claim keys of direct holders and a group's at sync, outdated opens, a per-peer position with listing after a dropped record, departures from M, from D and from a group, links. `NoServe` (no write made knowing a party's departure reaches its node) and `Conv` (once nothing moves, every entitled node linked to the writer holds every write, readers open it, all agree on the head).

Not yet checked: sync and admin epochs apart from read and write, floors and forks of M in a joint model (depcarry rotates read and sync together, depjoint has no sync); carriage with more than one rotator of M or of D through M, with nodes disagreeing whether a thing is a sharing point, and with holder stubs (held-model `addresses` only, without epochs); a writer's sync rotation under derived epochs with an outside grantee below write; what a keeper learns (issues/keeper-learns-past-promise.md).

## Build order
Built: keys and heads (roles derived or boxed, actors, heads by current covering epochs, no steps or `sync.0`), carriage (thing and kept units by address, opens per sharing point with finding, wants and found, holder stubs, kept units at readers, ending opens) and purge (a bag's current writers delete; no per-blob delete keys). What is open, by the ignore labels naming this section (`step 3 piece N`, `tools/ignores.py 'step 3'`):
- **Piece 1** (the walk per thing): minting n things costs minutes at 2000 and its work moves with the batch size (issues/many-things-cost.md); fetching again at a new strong; the walk missing a change holder stubs read.
- **Piece 2** (opens and finding): a naming ended while away lists its open again (issues/carriage-close-while-away-lists.md).
- **Piece 3** (kept units at readers, holder stubs): the locator tests at a store; the holder stub bound (notes/carriage-design.md, Open); `first::a_first_sync_of_n_units_*` (issues/many-units-cost.md).
- **Piece 4** (boxed roles at holders outside M): the `order::` fixed histories (issues/order-plain-fails-on-main.md); the tests labelled `untraced since randomize went`.
- **Purge**: `flows::a_reader_joining_after_role_compaction_*` (ignored, untraced).
- **Models**: the steps TLA models (core/test/tla/steps, rotation/StepKeys) to rework as notes/write-authority.md §2 says.
- **Code and models still naming the old design** (dependent things, steps; code marked `interim (notes/representation.md Build order)`): issues/deprecated-terms.md (Still in the repo).

## Prior art
No surveyed system hides cheap from full. Keyhive gives every document its own key tree and pays a removal once per document; Peergos, Cryptree and WNFS make every document a cheap child and promote on sharing write access; Matrix and MLS pay per room or group. Derivation from the group's epoch is the only known way to make a removal O(1) across many things. Beelay reconciles document sets with RIBLT; additive key derivation is BIP32's and Tor v3's.

# Dependent things: the proposal
> Summary: Design proposal (not built) replacing dependent and independent things: why being dependent changes behaviour (four root causes), the design that removes all four (epochs derived or random, explicit actors, an address per thing with bags toward keepers, write authority by a bag's current writers), what it deletes, its plain limits, what the joint model (core/test/tla/depjoint) checks and what it does not, the build order, and the questions for Tess. Detail: notes/epoch-derivation.md, notes/write-authority.md, notes/purge-options.md, notes/carriage-design.md, notes/actors-study.md; faces: issues/dependent-things.md.

## Verdict
No fundamental conflict found. Each part is modelled on its own, and keys, store heads and actors together (Checked together); every model fails under deliberately weakened rules. Carriage is not yet in the joint model. Two limits are fundamental and stated as properties (Limits). The build is a rewrite of keys, store authority and carriage, restarted from main; it deletes more than it adds.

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
- a shared thing's holders outside the mint admin are re-boxed after each rotation of the mint admin (or the thing's own writers rotate it random).
- From write authority: a derived write epoch's signing key is additively derived (below), so it never reaches a holder outside the mint admin: a write or admin grant to such a holder comes with a random rotation of those roles by the granter. Read and sync derive by hash and may be boxed anywhere.
Lowering the record grant forces a random rotation by its author (an admin), so derivation ends with the mint admin's role and the mint admin keeps nothing. Derivation reads one hop, so the depth cap goes.

**Holders: explicit actors** (notes/actors-study.md; Tess's direction). Only a thing an admin made an actor (publishing KEM keys, its epochs random from then) may be granted a role; a grant to anything else is refused at once, for every thing alike. Un-making ends its roles as a destroyed holder's (each target rotated when next due), or making is one-way. A model change: vision/.

**Write authority at stores** (notes/write-authority.md; model core/test/tla/heads). A store follows only its bag's thing's current roles:
- per-blob delete keys go: a bag's current writers delete at its stores, as they stamp;
- admin-issued steps go: a rotation commit moves the head, a writer's included, and a store takes a stamp only under an epoch covering every lowering it holds. This also closes a gap real today for every thing (a writer's rotation moves no head until an admin acts);
- a derived write epoch's public key is the mint admin's write public key plus H(that key, tid, salt)·B (Ed25519 additive derivation, own nonce prefix), computed by keepers from the mint admin's keyset: zero bytes per thing.

**Carriage** (notes/carriage-design.md; models: held-model `addresses` `Rule::CRED`, `reconcile`). Every thing syncs among its readers under its own address; nodes keeping data unread keep one bag per kept thing (Tess). Opens are per sharing point (a thing minted with a key or with a grant other than its record grant): every holder of a thing reaches the first one up its record chain, and an unshared thing costs no open. Finding shared things by a per-peer change log: O(change) per reconnect, O(smaller set) at first contact. A reader finds a role through a holder by following the holders on held rosters as stubs. A wanted thing is answered with its record chain, on the answerer's word (the record verifies by tid). A grant gives the past epochs its history setting promises, derived ones included.

## What goes
Dependent and independent things, promotion, the admin's promotion pass and every rule reading them; `MAX_CHAIN_DEPTH` as a validity rule; steps, the step forest, `sync.0` and admin step duty; per-blob delete keys (spec/crypto.md §7 whole, commitments in blob prefixes, delete bases, miskeyed and unjudgeable-by-key states); carriers, bridges, Dependent entry, the local part's log; KEM-key-due waits; "a thing to be granted a role becomes independent first". Issues solved on landing: dependent-things and its faces (dependent-carriage, public-read-through-holders, own-secrets-waits, sync-only-reference, the dependence half of behaviour-depends-on-own-keys), lowered-writer-deletes-at-stores, the may-grant refusal on dependents.

## Limits, stated as properties
- **Purges through other bags**: a purge of a thing reaches the stores of another bag carrying it only through that bag's current writers. A store follows only its own bag's thing's roles and must not learn which thing a blob serves; per-blob keys that keep a non-writer's direct reach all leave removed parties a window, and the one private O(1) form costs a new proof system (notes/purge-options.md).
- **A malicious current writer** can delete entries of its bag at stores and publish a junk write key until an honest writer rotates: availability only, recovered by holders.
- **Costs above O(change)**: first contact O(smaller shared set); a role through a holder found in O(holders on a roster) worst case; a shared thing pays a box per outside holder per rotation of its mint admin, and a thing with a writer outside its mint admin (its write epoch random, sealed to the mint admin) a write rotation by any of its writers after each removal from the mint admin, its stores taking no stamp until then (as an independent thing held by the mint admin at write today); attaching a thing costs its size toward keepers of the enclosing bag.
- Signing stays classical (Ed25519, as the suite is); post-quantum KEM boxes are unchanged, since derived epochs are never sealed to.

## Checked together
Model core/test/tla/depjoint (README there): read and write epochs derived or random, the keyed mint admin, re-boxes after the mint admin rotates, additive derived write keys never boxed outside the mint admin (a write grant outside it comes with the granter's random write rotation), store heads by current covering write epochs, explicit actors; departures from D (removal by an admin inside or outside the mint admin, self-removal), from the mint admin, and of it (the record grant lowered to read or to nothing), concurrent with grants and rotations. `NoLeak`, `NoMLeak` (no holder outside the mint admin holds its write scalar), `NoStale`, `Live` (whoever may remove or grant makes every rotation needed, keying the mint admin first) and `NoStuck` hold in every instance (largest: 2.2M states). Each fails under a weakened rule:
- a write grant boxing the derived write epoch: the grantee holds the mint admin's write scalar, and once removed derives the removal's own derived write epoch from it and stamps (`E_recon`, `E_reconstale`);
- a store taking stamps under any current write epoch: a grant to x concurrent with x's removal leaves x's epoch current (`E_nocover`); with the covering rule the store refuses it and a writer rotates;
- no keyed mint admin: an outside admin cannot remove x, its random read rotation reaching no holder through the mint admin (`E_unkeyed`).
The epoch model's `S_all` (every action together) does not fit: stopped at 118M states, BFS depth 15, queue still growing, no violation.

## Not yet checked
- Carriage with the rest: the joint model has no addresses or opens.
- Sync and admin epochs, floors and forks of the mint admin in the joint model (sync and forks are in their own models).
- A writer's sync rotation under derived epochs with an outside grantee below write (write-authority question 3).
- Sync-level claim keys: a role through a holder held at sync only is found only by a node reading that holder (Tess: a holder's sync secret gives a claim key; spec-keys writes it), against the model's "roles may be used indirectly".
- The branch's ~5 failures where a removed reader is still served: its own code, untraced; the restart must test it.

## Build order
1. Spec: keys (spec/crypto.md §3-§4 epochs, §7 out), permissions §3, store heads (spec/sync-store.md §2-§3, §6); carriage is written (spec/sync.md, spec/sync-set.md §2, spec/sync-opens.md §4-§5). Carriage joins the joint model next.
2. Keys and heads in the engine and perm; delete keys and steps out.
3. Carriage restarted from main in the order of notes/carriage-design.md (Build order), reusing the branch's walk and `Unit` keying as reference.

## Tess's answers
- **Unread keepers**: bags; a commit going to every sync unit it affects is fine; keepers learning a unit's structure, its dependents' included, is dispreferred.
- **The record**: readers may learn what a thing was minted with, so long as the mint admin keeps no authority.
- **May-grant**: liked, but its working in every case is less critical than other properties; narrowing it is acceptable where that fixes a problem. A path gives may-grant only where every hop gives admin or carries the flag (spec/permissions.md §2).

- **Un-making actors**: allowed (as a destroyed holder's roles end).
- **Heads**: any rotation moves the head, no admin steps.
- **Costs** (the mint admin's KEM keys, re-boxes, write rotations after removals from the mint admin, holder stubs, a log entry per held-set change per peer sharing the open): fine.
- **Sync through a holder**: a holder's sync secret gives a claim key, so roles held through a holder at sync work, if it works.

## Questions for Tess, in order
1. **Store authority**: drop per-blob delete keys? Recommended: yes, option (a) of notes/purge-options.md: a bag's current writers delete at its stores. A removed party loses delete power at once, with no window and at O(1); what a purger that holds a carrying bag below write loses is direct reach there, its purge waiting for one of that bag's writers (readers drop purged content at once either way). Every per-blob alternative keeps a removed party's power for a window; the comparison, costs and the "pick two" check are there. Built last.
2. **May-grant below write**: the wait for a writer seems avoidable (a granter that reads can compute the derived epochs' public keys and put them in the grant); being checked. Narrowing it is off the table: it would break read-only links (a joiner's grant is a may-grant grant).

## Prior art
No surveyed system hides cheap from full. Keyhive gives every document its own key tree and pays a removal once per document; Peergos, Cryptree and WNFS make every document a cheap child and promote on sharing write access; Matrix and MLS pay per room or group. Derivation from the group's epoch is the only known way to make a removal O(1) across many things. Beelay reconciles document sets with RIBLT; additive key derivation is BIP32's and Tor v3's.

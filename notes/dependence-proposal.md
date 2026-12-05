# Dependent things: the proposal
> Summary: Design proposal (not built) replacing dependent and independent things: why being dependent changes behaviour (four root causes), the design that removes all four (epochs derived or random, explicit actors, an address per thing with bags toward keepers, write authority by a bag's current writers), what it deletes, its plain limits, what the joint models (core/test/tla/depjoint, depcarry) check and what they do not, the build order, and the questions for Tess. Detail: notes/epoch-derivation.md, notes/write-authority.md, notes/purge-options.md, notes/carriage-design.md, notes/actors-study.md; faces: issues/dependent-things.md.

## Verdict
No fundamental conflict found. Each part is modelled on its own, keys, store heads and actors together, and carriage with keys (Checked together); every model fails under deliberately weakened rules. The carriage spec as written fails one of them: a holder following a shared thing alone never learns that a rotation of its mint admin moved the thing's head (Carriage, below; issues/derived-head-at-direct-holders.md). Two limits are fundamental and stated as properties (Limits). The build is a rewrite of keys, store authority and carriage, restarted from main; it deletes more than it adds.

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

**Carriage** (notes/carriage-design.md; models: held-model `addresses` `Rule::CRED`, `reconcile`). Every thing syncs among its readers under its own address; nodes keeping data unread keep one bag per kept thing (Tess). Opens are per sharing point (a thing minted with a key or with a grant other than its record grant): every holder of a thing reaches the first one up its record chain, and an unshared thing costs no open. Finding shared things by a per-peer change log: O(change) per reconnect, O(smaller set) at first contact. A reader finds a role through a holder by following the holders on held rosters as stubs. A wanted thing is answered with its record chain, on the answerer's word (the record verifies by tid). A grant gives the past epochs its history setting promises, derived ones included. With keys (model core/test/tla/depcarry), each a model failure without it:
- **A commit at a derived epoch carries the mint admin's rotation** it derives from, as a certificate copy cut to keys under the thing's unit, logged before the commit. A direct holder or keeper of D follows M as a stub (spec/sync-set.md §2 Stubs), but no open it holds covers M, and serving it M's roster would break who sees the roster; so without the copy it never learns D's head moved, splits from D's other holders, and serves a party removed from M the writes made knowing its removal. Not in the spec yet.
- **An ended open is served up to where the superseding entry was first logged here** (spec/sync-opens.md §6), M's rotation included, never past it; a direct holder behind catches up by its claim key at the head (its re-box is a head claim), a holder through a group at sync by the group's sync-level claim (spec/sync-store.md §3 Claims).
- **Only head epochs open whole**, the head being the current epochs covering every departure the node knows (spec/sync-store.md §3): a removed direct writer's random rotation, concurrent with its removal, is current beside the removal's but not covering.
- **A departure through a holder at sync blocks the thing's head** until a rotation, which its writers make before writing (spec/crypto.md §4 Encrypting under): the removed sync holder holds the epoch through the holder's old keyset.
The held-set log must let a re-judged open move on (credential changes re-judge, spec/sync-opens.md §6), an ended open's position stop at its until, and a lost record list.

## What goes
Dependent and independent things, promotion, the admin's promotion pass and every rule reading them; `MAX_CHAIN_DEPTH` as a validity rule; steps, the step forest, `sync.0` and admin step duty; per-blob delete keys (spec/crypto.md §7 whole, commitments in blob prefixes, delete bases, miskeyed and unjudgeable-by-key states); carriers, bridges, Dependent entry, the local part's log; KEM-key-due waits; "a thing to be granted a role becomes independent first". Issues solved on landing: dependent-things and its faces (dependent-carriage, public-read-through-holders, own-secrets-waits, sync-only-reference, the dependence half of behaviour-depends-on-own-keys), lowered-writer-deletes-at-stores, the may-grant refusal on dependents.

## Limits, stated as properties
- **Purges through other bags**: a purge of a thing reaches the stores of another bag carrying it only through that bag's current writers. A store follows only its own bag's thing's roles and must not learn which thing a blob serves; per-blob keys that keep a non-writer's direct reach all leave removed parties a window, and the one private O(1) form costs a new proof system (notes/purge-options.md).
- **A malicious current writer** can delete entries of its bag at stores and publish a junk write key until an honest writer rotates: availability only, recovered by holders.
- **Costs above O(change)**: first contact O(smaller shared set); a role through a holder found in O(holders on a roster) worst case; a shared thing pays a box per outside holder per rotation of its mint admin, and a thing with a writer outside its mint admin (its write epoch random, sealed to the mint admin) a write rotation by any of its writers after each removal from the mint admin, its stores taking no stamp until then (as an independent thing held by the mint admin at write today); attaching a thing costs its size toward keepers of the enclosing bag.
- With the record grant lowered to sync, the mint admin's readers (sync holders of D) know D's derived step secrets, so they can write claims on D, which otherwise only readers can (spec/sync-store.md §3 Step key).
- Signing stays classical (Ed25519, as the suite is); post-quantum KEM boxes are unchanged, since derived epochs are never sealed to.

## Checked together
Model core/test/tla/depjoint (README there): read and write epochs derived or random, the keyed mint admin, re-boxes after the mint admin rotates, additive derived write keys never boxed outside the mint admin (a write grant outside it comes with the granter's random write rotation), store heads by current covering write epochs, explicit actors; departures from D (removal by an admin inside or outside the mint admin, self-removal), from the mint admin, and of it (the record grant lowered to read or to nothing), concurrent with grants and rotations. `NoLeak`, `NoMLeak` (no holder outside the mint admin holds its write scalar), `NoStale`, `Live` (whoever may remove or grant makes every rotation needed, keying the mint admin first) and `NoStuck` hold in every instance (largest: 2.2M states). Each fails under a weakened rule:
- a write grant boxing the derived write epoch: the grantee holds the mint admin's write scalar, and once removed derives the removal's own derived write epoch from it and stamps (`E_recon`, `E_reconstale`);
- a store taking stamps under any current write epoch: a grant to x concurrent with x's removal leaves x's epoch current (`E_nocover`); with the covering rule the store refuses it and a writer rotates;
- no keyed mint admin: an outside admin cannot remove x, its random read rotation reaching no holder through the mint admin (`E_unkeyed`).
The epoch model's `S_all` (every action together) does not fit: stopped at 118M states, BFS depth 15, queue still growing, no violation.

Model core/test/tla/depcarry (README there): carriage with keys. Opens per sharing point (M, and D with direct grants) by their epochs, derived (moving with M) or random; claim keys of direct holders, a group's at sync; ended opens; a per-peer position with listing after a dropped record; departures from M, from D (with the removed reader's concurrent random rotation), from a group holding read on D held by a node at sync; a grant concurrent with a rotation; links keeping the writer away from the new holder and the keeper. `NoServe` (no write made knowing a party's departure reaches its node) and `Conv` (once nothing moves, every entitled node linked to the writer through entitled nodes holds every write, readers open it, all agree on the head) hold in every instance (largest: 163K states); each rule of Carriage above fails one of them when weakened (README, Instances).

## Not yet checked
- Sync and admin epochs apart from read and write, floors and forks of the mint admin in a joint model: depcarry rotates read and sync together, depjoint has no sync (sync and forks are in their own models).
- Carriage with more than one rotator of M or of D through M (depcarry has one), with nodes disagreeing whether a thing is a sharing point, and with holder stubs (held-model `Rule::CRED` only, without epochs).
- A writer's sync rotation under derived epochs with an outside grantee below write (write-authority question 3).
- Interim delete keys (spec/crypto.md §7): a derived admin epoch's delete key needs the mint admin's admin keyset, which a store of an outside sync holder lacks, so a Delete by the head delete key is unavailable there until admin rotates random.
- A junk derived step key: a hostile reader that may grant writes a wrong step key with its grant; stores cannot check a derived step key, so first contact at that epoch can fail for the grantee until a rotation. To design or state as a bound on malicious readers.
- The branch's ~5 failures where a removed reader is still served: the rule is modelled (depcarry `NoServe`), the branch's code untraced; the restart tests it.

## Build order
1. Spec: keys, actors and heads are written (spec/crypto.md §3-§4, §7 interim; spec/permissions.md §1-§3; spec/sync-store.md §2-§4, §6; spec/wire.md §4, §7-§8); carriage is written (spec/sync.md, spec/sync-set.md §2, spec/sync-opens.md §4-§5) but for the carried rotation of the mint admin (Carriage).
2. Keys and heads in the engine and perm, schema/core.osis with them (`keys.0`: `actor`, `steps`, keyset salt, offset, salts, public keys; `sync.0` out); delete keys and steps out. Code citations of removed rules are marked `notes/dependence-proposal.md; interim`.
3. Carriage restarted from main in the order of notes/carriage-design.md (Build order), reusing the branch's walk and `Unit` keying as reference.

## Tess's answers
- **Unread keepers**: bags; a commit going to every sync unit it affects is fine; keepers learning a unit's structure, its dependents' included, is dispreferred.
- **The record**: readers may learn what a thing was minted with, so long as the mint admin keeps no authority.
- **May-grant**: liked, but its working in every case is less critical than other properties; narrowing it is acceptable where that fixes a problem. A path gives may-grant only where every hop gives admin or carries the flag (spec/permissions.md §2).

- **Un-making actors**: allowed (as a destroyed holder's roles end).
- **Heads**: any rotation moves the head, no admin steps.
- **Costs** (the mint admin's KEM keys, re-boxes, write rotations after removals from the mint admin, holder stubs, a log entry per held-set change per peer sharing the open): fine.
- **Sync through a holder**: a holder's sync secret gives a claim key, so roles held through a holder at sync work, if it works.

## May-grant below write: no wait at the grant
Checked against the spec rules. A reader G with may-grant grants an outside actor H read or sync on D whose epochs are derived:
- G holds D's current derived read and sync epochs, so its may-grant grant boxes H at each (spec/permissions.md §2); a grant below write keys no mint admin and rotates nothing.
- H's first claim needs the step key of a derived sync epoch, which no store can compute; G, a reader, computes it and puts it in D's `keys.0` `steps`, which a may-grant grant may (spec/crypto.md §3, spec/sync-store.md §3). Stores serve it in Head.
- So H reads at once. What still waits on a writer, none of it at the grant: a store of H's node keeping D's kept unit unread cannot compute a derived write key, so writers find derived write blocked and rotate write random before they next stamp, that store taking deposits meanwhile (spec/crypto.md §4 Derived epochs, Boxed); after each rotation of the mint admin H is re-boxed by a writer (accepted cost); a sync-only granter still cannot compute a step key, so its grantee waits for a reader, as before.
- Cost: a `steps` entry is unverifiable at stores, so a hostile may-grant reader can put a junk one and deny first claims at that epoch until it moves (availability only).

## Questions for Tess, in order
1. **Store authority**: drop per-blob delete keys? Recommended: yes, option (a) of notes/purge-options.md: a bag's current writers delete at its stores. A removed party loses delete power at once, with no window and at O(1); what a purger that holds a carrying bag below write loses is direct reach there, its purge waiting for one of that bag's writers (readers drop purged content at once either way). Every per-blob alternative keeps a removed party's power for a window; the comparison, costs and the "pick two" check are there. Built last.
2. **The word actor**: the spec now uses it for a kind of thing (only actors are granted roles), where vision/abstract-model.md defines an actor as a thing that authorizes an action (issues/actors-term.md).

## Prior art
No surveyed system hides cheap from full. Keyhive gives every document its own key tree and pays a removal once per document; Peergos, Cryptree and WNFS make every document a cheap child and promote on sharing write access; Matrix and MLS pay per room or group. Derivation from the group's epoch is the only known way to make a removal O(1) across many things. Beelay reconciles document sets with RIBLT; additive key derivation is BIP32's and Tor v3's.

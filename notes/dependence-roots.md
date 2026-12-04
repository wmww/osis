# Dependent things: the root causes
> Summary: Design study (not built): why being dependent changes behaviour, reduced to four root causes, the requirement each fix must meet (whoever causes a representation change can make it, nobody observes it), what each cause's options cost, and the questions for Tess. Faces: issues/dependent-things.md. Earlier studies it builds on: notes/thing-sync-study.md (addresses), notes/actors-study.md, the address build on branch `cleat-addresses` (its thing-addresses note).

## The requirement
Dependence is a representation: a compression of per-thing state (address, secrets, keyset, steps) into its independent's, so that millions of churning things under one admin cost close to their content (Tess: a design property, not Later). The model has no such concept, so a representation must be invisible:
1. **Same behaviour**: every act allowed on D' is allowed on D with the same preconditions, and has the same outcome for every party: users, apps, other nodes, stores keeping data unread.
2. **Changes made by whoever causes them**: an act that needs D's representation to change (promotion today) must be makeable by whoever may make the act, with what that party holds. Otherwise the act is refused or waits on a designated node.
3. **Near-zero cost while nothing needs it**, and dropping all dependence (every thing pays independent cost, ~10-18 KB at rest and a rotation per thing per removal upstream) is not an option.

Today promotion breaks 2 in every case: it is a rotation of all four roles plus a step, which only an admin of D may make, while what triggers it (a grant on D by a may-grant writer, a grant to D by anyone admin on the target, an invalidated promotion) is made by others.

## Four root causes
An independent audit of every spec rule (this session) found about a dozen behaviour, authority and privacy differences; all reduce to these.

**1. No address.** D syncs only under units that happen to carry it. Faces: split units and every carriage case (writes silently stop crossing: data divergence, the most serious face), a strong from a sync-only holder, a weak to D, locators (which also name D's independent's tid in the clear), and in reverse, stores see a promotion (D' gets a unit).
- Fix: an address per thing among its readers, bags toward keepers (Tess), opens per sharing point, finding by a per-peer change log, holders on a roster followed as stubs. Design, verdict (viable), what the `cleat-addresses` branch keeps and redoes: notes/carriage-design.md. Costs: notes/thing-sync-study.md.

**2. Keys are all-or-nothing per thing, and the switch is an admin's.** D's four roles derive together; promotion makes all four random at once, so it needs an admin. Faces: a may-grant writer refused a grant on D; an invalidated promotion waits for an admin's pass; writes concurrent with a promotion encrypted under derived epochs (read by the mint admin's holders, not D''s other holders until a rotation).
- Direction (not designed): **any grant on D still promotes it, but per role, by the granter.** A role of D is dependent while no grant gives it but the record grant; a grant promotes the roles the granter may rotate (sync to write for a writer, all four for an admin). A writer must never generate D's admin secret (it would hold it), so admin stays derived until an admin promotes it; correct, since the mint admin's admins are D's admins. Mirrors D', whose roles a writer rotates per role already. An invalidated promotion is redone by any rotator of those roles, not an admin alone.
- Superseded by epoch-level derivation (every epoch derived or random, chosen by its rotator; no promotion; to model). Rejected for now: grants on D with no promotion (derived secrets boxed to the new holder, a counter per role re-derived at a departure). Not a goal in itself; it only saves cost on shared things, which may pay independent cost.
- Steps and step keys are an admin's today (spec/crypto.md §3), so a writer's sync rotation moves no head; note write-authority (to come) §2 drops steps (a rotation moves the head).

**3. Sealing to a holder needs a public key that only the holder's rotators can publish.** Not a dependence problem at root: an independent thing that holds nothing publishes no KEM key either (spec/crypto.md §3 Published KEM keys), so a grant to it by a granter that may not rotate it leaves it out until one of its rotators syncs (KEM key due; notes/key-holding.md). Dependence makes it worse: the rotator must be an admin, and the act is a promotion. The options are a genuine choice:
- (a) **Public key derivation**: pk_D = pk_I + H(pk_I, tid)·G (BIP32 non-hardened, Tor v3 blinding); anyone holding I's public key seals to D, only holders of I's secret open, and at D's promotion D's derived private key is handed to its new holders, so nothing is re-sealed. Zero bytes per thing. Works for X25519 only: no standard post-quantum KEM supports it (lattice "updatable PKE" shifts exist in research, one or a few hops). Pitfalls: a leaked child secret plus the parent's public key gives the parent's secret (so derive from a derivation-only key, not role secrets); children are publicly linkable to their parent.
- (b) **A KEM key for every thing from birth**: ~1.2 KB per role for ML-KEM. Breaks requirement 3.
- (c) **Seal through the independent, re-seal at promotion**: the re-seal is a write on every thing D holds a role on, which needs a role there that D's promoter may lack (built and dropped on the branch).
- (d) **Explicit actors** (notes/actors-study.md; Tess's direction, not decided): making a thing an actor is an explicit act, by an admin, promoting it if needed and publishing its KEM keys; only actors may be granted roles. Fixes this cause for D and D' alike (a grant to a non-actor is refused at once, never left out). A model change (vision/); open: one-way or un-made by ending the roles held.
- (e) **Accept the wait**: breaks No designated node.

**4. The mint admin stays special.** Tess: the mint admin must not be special in any way observable through the API. Derivation reads the record chain, and rules built for it apply to independent things too. Observable today: chain depth (a thing minted 64 links down is unwritable, independent or not); an adminless D still derived by the removed mint admin's holders (their access never ends); history floors through the mint admin; delete keys up the record chain (who may purge); the stub by the record (what a reader holds); evidence carrying every record up the chain. Survives any fix to 1-3. Direction: the record chain decides only where derived secrets come from, and only while the record grant stands; no rule of authority, depth or evidence reads it. Lowering the record grant ends derivation (D gets secrets of its own from the lowering's writer, an admin of D).
- The record grant survives an audit that drops a written grant whose granter was cut: it has no granter. Not a mint admin difference: a key-minted thing's key grant is the same, and every thing has a first admin no write made.

## Prior art
No surveyed system hides cheap from full. Keyhive gives every document its own key tree and pays a removal once per document; Peergos, Cryptree and WNFS make every document a cheap child and promote on sharing write access, made by the granter; Matrix and MLS pay per room or group. Derivation from the group's epoch is the only known way to make a removal O(1) across many things. Tahoe derives storage indexes from secrets, Peergos uses unlinkable per-block tokens, Beelay reconciles document sets with RIBLT.

## Tess's answers
- **Unread keepers**: bags. A commit going to every sync unit it affects is expected and fine; keepers learning the structure of a unit, its dependents' included, is dispreferred. Left: attaching or detaching a thing costs work in its size toward keepers of the enclosing unit (issues/attach-pulls-unit-anew.md).
- **The record**: readers may learn what a thing was minted with, so long as the mint admin keeps no authority.
- **Actors**: one-way is acceptable if needed. Candidate for un-making: as for a destroyed holder, every role it holds ends as at a removal, and each target's rotators rotate when next due (spec/permissions.md §3 Who rotates; issues/destroyed-holder-write-authority.md for that path's open gap), so un-making costs the admin doing it nothing per role held.

- **May-grant**: liked, but its working in every case is less critical than other properties; narrowing it is acceptable where that fixes a problem.

## Delete keys up the record chain
A write on D commits to delete keys of its delete base's steps, and readers accept a step key of any thing up D's record chain (spec/crypto.md §7 Checked keys), so the mint admin's admins purge D's writes at stores for good after their removal. Design: note write-authority, to come (delete keys go; a bag's current writers delete, as they stamp; rotations move the head with no admin step; derived write keys by additive derivation). Its verdict: every authority a store checks follows its bag's thing's current roles; purges of a carried thing reach other bags' stores only through those bags' writers, a fundamental limit.

## Questions for Tess, in order
1. **Explicit actors**: adopt (admin-only, promoting if needed), one-way if un-making as above fails?
2. **Epoch-level derivation** (cause 2, replacing promotion): design and model it first.

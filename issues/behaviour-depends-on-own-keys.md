# Behaviour depends on whether a thing is independent
> Summary: Faces of issues/dependent-things.md without an issue of their own: the divergences between a dependent thing and the same thing independent that look fixable locally, the ways the mint admin stays special, and what differs in cost only or not at all.
> Priority: normal
> Tags: api, perm, engine, sync, spec

The promise, its root cause and the faces needing design: issues/dependent-things.md. Promotion needs an admin is also a face of issues/waits-on-a-designated-node.md.

The rule: no API behaviour depends on it. Docs may state the cost difference where it matters, hedged and without the internal terms (notes/api-design.md, Public docs). Compared like with like: dependent D of M against D' the same thing independent, held only through M (by the record grant). "Probe" marks an unlanded hand test run on both (dependent result first).

## Fixable locally
- **Grants without history through the mint admin**: a holder granted on M without history reads D's state only (D's epochs carry M's floor) but all of D''s history (D' rotates for the stale box and its history box carries everything). The design is issues/history-less-grant.md (From now through holders).
- **M's grant gone, adminless**: D stays dependent, held and read by M's readers with no role on it (spec/permissions.md §1, The last admin; spec/sync-set.md §2 T's keys open counts derivation alone); D' leaves every unit. Probe (engine `flows.rs`): `role None held true` against `role None held false`. The removed mint admin's holders still derive D's secrets for good, so their access never ends, not only carriage. Fix: lowering the record grant ends derivation (D gets secrets of its own, by the lowering's writer, an admin of D); hiding D from units alone is not enough.
- **Promotion needs an admin of the thing**: a may-grant writer of M granting on D gets `Permission { needs: Admin }`, on D' it succeeds (probe, engine; `flows::grants`, `!is_independent(&target) && !admin`). A grant to D as holder by a non-admin of D leaves D out until an admin node's pass (issues/own-secrets-waits.md); D' is boxed at once. Fix: a writer promotes the roles it may rotate, or a may-grant grant boxes from derived epochs.
- **`Osis::keys` and the docs**: `keys(D)` is `UnknownKeys` at a node holding D, `keys(D')` answers; `create_with_keys` exists to choose; `locator`'s doc says "no keys of its own here yet" though the engine names D's independent and works.
- **A weak to D** (argued): it brings M's stub, which carries no record of D, so a reader of the unit cannot judge D's roster; a weak to D' brings D''s stub with its record.

## The mint admin stays special
- **A stub by the record** (spec/sync-set.md §2 Stubs): a unit holding M's record of X carries X's stub for good, whatever became of the record grant, so a reader holding the record without its removal does not judge X dependent and read it. Its certificate copies are whole grant-class parts: a commit writing M's grant beside other grants on X shows those grants too (a lone `lower` shows nothing more).
- **Delete keys up the record chain** (spec/crypto.md §7 Checked keys, argued): a key of M's steps stays right for D''s deltas, so writes of its dependent era (and any writer listing M's key) are deleted at stores only by holders of M's step keys, M removed from D' or not.
- **Depth** (to study): a delta more than `MAX_CHAIN_DEPTH` (64) links down its record chain is invalid (spec/permissions.md §1), however many of the things between are independent. Minting such a thing is not refused; nothing can write it.
- **The record names the mint admin for good** (to study): every holder of the record learns which admin the thing was minted with after that admin is gone.

## Cost only
Section chains and path forms in headers, one more unit per independent thing (issues/many-units-cost.md), published KEM keys, the record placed in the promotion, promotion cost growing with depth (engine `scale::a_deep_dependent_made_independent_costs_its_depth_per_rotation`).

## No difference
- Sharing what a tag holds: a strong grants nothing either way; n grants is cost.
- What D wrote while dependent stays openable under M's old epochs: D''s boxes to M's old keysets open alike for whoever holds those secrets.
- A destroyed mint admin: issues/destroyed-holder-write-authority.md.

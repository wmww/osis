# Epoch-level derivation
> Summary: Why epochs are derived from the mint admin's or random, and the outside rules (not yet built: issues/outside-epochs-build.md): a derived epoch reaches a holder outside the mint admin only as published by a grant, is judged there like a random epoch boxed to the mint admin, is never moved by the mint admin nor re-boxed, and its step secret comes from the thing's own secrets. Conditions, what cannot be had, the remaining difference, and the TLA models (derive, depjoint, depcarry).

D a thing minted with admin M (an actor: its epochs random, with KEM keys), r a role. A holder of D holds it **through M** by the record grant, else **outside M** (spec/crypto.md §4 Derived epochs). Today's spec (built) differs from the outside rules below; issues/outside-epochs-build.md lists what changes.

## Verdict
**Viable.** Derivation buys one thing: a removal from M rotates no thing that only M holds. A thing shared outside M gains nothing from it once M rotates, so the design lets derivation stop at M's edge. Each rule below fails a model without it (Models).

## Conditions
1. **Salts, not counters.** Two departures handled at once by two rotators each bumping a counter make one secret, which the rotator unaware of the other departure boxes to the departed party (derive `E_int`). Each derived rotation picks a fresh random salt; concurrent ones fork, as random rotations do.
2. **The mint admin carries KEM keys.** A rotator without M's secret can only go random, and a random epoch is sealed to M. M is an actor, so its keysets publish KEM keys (derive `E_unkeyed`).
3. **No node outside M follows M's epochs.** This is the outside rules' point (below). Under today's spec a node outside M takes D's current derived epoch from the newest epoch of M a box of D names, and only a re-box by a node through M moves it. A writer outside M then keeps encrypting under the epoch a party removed from M derives, for as long as no node through M writes D (finding 1 of notes/adversarial-review-1.md; depjoint and depcarry `E_f1`).

## The outside rules
- **Derive only unshared.** A rotation of r of D is derived only where today's conditions hold and no holder outside M holds r or above; of write, only where D has no holder outside M at all (every holder's store judges the write head, and a store outside M follows no epoch of M). Any other rotation is random, sealed to M.
- **A grant publishes, never rotates.** A grant boxes the grantee at the current epochs its granter holds, derived ones included, whoever grants: a writer, or a reader by may-grant (through M or outside it). A derived epoch boxed to a holder outside M for the first time is **published** by that box: its salt and epoch of M (the `derived` entry), and of sync its step key and claim epoch (the `steps` entry). Only a node through M publishes (it derives what it writes); an outside granter boxes epochs already published. A grant boxing an outside holder at a derived epoch also publishes D's current derived write epoch, so the grantee's stores compute its key from M's keyset. A write or admin grant outside M still rotates write random first: a derived write epoch's scalar gives M's.
- **Outside, a published epoch is a random one boxed to M.** At a node holding no secret of M's role, a published derived epoch is established by its publishing commit, current until a rotation of D supersedes it (one listing its salt), and stale, so blocked as any epoch with a stale box (spec/crypto.md §4 Encrypting under), once the node holds a valid keyset of M superseding its epoch of M. M's rotations move nothing there. So a writer outside M, once M's knowing keyset reaches it (M's public key record under D's unit), rotates D random before it writes again, exactly as it would with a random epoch sealed to M's old keyset.
- **Inside, an epoch an outside holder lacks is blocked.** At a node through M, a derived epoch of r is blocked where some holder outside M of r or above has no box at it, or, of write, where D has a holder outside M and the epoch is not published. After M rotates this holds of every shared role still derived: a node that may rotate rotates it random (in the step rotating M, as for any rotation then due), another waits for one. Nothing re-boxes a derived epoch.
- **One step secret formula.** Every sync epoch's step secret is `kdf("step key", sync secret, roles secret)` of its claim epoch: a random epoch's claim epoch is in its keyset, a published derived one's in its `steps` entry. Every reader holding both computes it, so a reader outside M granting by may-grant writes a real claim (finding 2). An unpublished derived sync epoch boxes nobody and needs no step key; a node holding only sync secrets computes none, M's readers with the record grant at sync included.

What it costs: an unshared thing nothing; a share by grant two entries; each rotation of M one random rotation per shared thing (its boxes: M and each outside holder), made by any node that may rotate it, as an independent thing pays. Today's design pays one box per outside holder per rotation of M instead: about the same bytes.

What it deletes from today's spec: the re-box rule; named epochs of M as the head at outside nodes, and the take order tied to them (a commit under an epoch a node does not hold established awaits it, as any); `kdf("thing step", …)`; the derived write block for outside sync holders (now the first rule, with its reason); the limits "a false epoch of M pins D's head" and "M's readers at sync write claims".

## What cannot be had
- **Nobody without M's secret derives.** "Derived" is a choice of rotators through M.
- **A derived epoch has no KEM public key** (no post-quantum KEM derives public keys), so nothing is sealed to it, and an actor's epochs are random. An Ed25519 key can derive additively, which the derived write key uses.
- **A publishing entry is not checkable by a store.** A malicious reader through M can publish a junk step key, denying claims at that epoch until a writer rotates; with D random only a writer could. This is the one behaviour difference left between derived and random epochs (spec/permissions.md, Same thing, other cost, must state it). Tess may weigh it against the alternative: a granter that may not rotate boxes no derived epoch, its grantee waiting for a writer's rotation (a wait at the grant, for random things too if made uniform).

## Models
- `core/test/tla/derive` (README there): one role, salts, the record grant lowered, forks of M, re-boxes as built. Its conditions (`E_int`, `E_nobump`, `E_lower`, `E_nomcover`, `E_unkeyed`, `E_deriveonly`) stand under the outside rules; its re-box actions are today's spec.
- `core/test/tla/depjoint` (README there): read and write, store heads; h, a writer outside M, writes content. Constants `Named`, `Share`, `StaleByKeys`, `Blocks` select today's spec or the outside rules.
- `core/test/tla/depcarry` (README there): carriage and claims; x, outside M, writes content and grants h by may-grant (h told the locator only). Constants `Share`, `StaleByKeys`, `Blocks`, `StepOwn`.

| model, cfg | what | result |
|---|---|---|
| depjoint `E_f1` | today's spec: h knows y left M, writes under the derived read epoch its boxes name | fails `NoLeak` |
| depjoint `C_f1`, `C_dep`, `C_low1`, `C_low0` | outside rules | pass |
| depjoint `E_f1stale` | outside rules, but a departure from M blocks no published epoch outside M | fails `NoStale` (and `NoLeak`) |
| depcarry `E_f1` | today's spec: x writes under the named epoch knowing y left M, serves y | fails `NoServe` |
| depcarry `C_f1`, `C_share`, `C_shareg`, `C_f2share` | outside rules (x may rotate and write; a grant by m; g removed from R; x grants h) | pass |
| depcarry `E_f1stale` | outside rules without staleness by M's keyset | fails `NoServe` |
| depcarry `E_blocks` | outside rules, but m writes under a derived epoch x and R lack | fails `Conv` |
| depcarry `E_f2` | today's step secret: x grants h, h never gets a claim | fails `Conv` |
| depcarry `C_f2` | today's spec with the one step formula | pass |
| depcarry `E_f2share` | outside rules with today's step secret | fails `Conv` |

Not modelled: sync apart from read (depcarry rotates them together), admin epochs, floors, the publishing of the write epoch by a reader's grant (depjoint publishes only the genesis write epoch), several rotators through M.

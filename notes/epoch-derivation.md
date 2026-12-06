# Epoch-level derivation
> Summary: Why epochs are derived from the mint admin's, and the two role states (spec/crypto.md §4 Derived epochs): a role is derived while every holder holds it through the mint admin, boxed (frozen or random, the mint admin boxed like any holder) once a grant outside it applies, never back. Conditions, what cannot be had, and the TLA models (derive, depjoint, depcarry).

D a thing minted with admin M (an actor: its epochs random, with KEM keys), r a role. A holder of D holds it **through M** by the record grant, else **outside M**. The engine: `rotation::role_boxed` (the role state, off the role history), `ActorEpochs::settle_boxed` (a boxed role's view: frozen epochs judged as random, other derived epochs not current), `rotation::derive_from` (derived rotations: `rotation_due` asks none, and `cut_into` rotates a derived role derived or not at all, never random), `flows::grants::freezing` and `box_write` (the freezing grant); tests `rotation::tests_derived`.

## Verdict
Derivation buys one thing: a removal from M rotates no thing that only M holds. A thing shared outside M gains nothing from it once M rotates, so derivation stops at M's edge, per role, and M is never special (Tess: any observable difference between M and another admin is a bug). Each rule below fails a model without it (Models).

## Conditions
1. **Salts, not counters.** Two departures handled at once by two rotators each bumping a counter make one secret, which the rotator unaware of the other departure boxes to the departed party (derive `E_int`). Each derived rotation picks a fresh random salt; concurrent ones fork, as random rotations do.
2. **The mint admin carries KEM keys.** Every holder is an actor, M included, so a rotator without M's secret seals to M's KEM key (derive `E_unkeyed`).
3. **No node follows M's epochs for a role held outside M.** A node outside M that took D's current derived epoch from M's epochs it is told of (by re-boxes naming them) keeps encrypting under the epoch a party removed from M derives, for as long as no node through M writes D (depjoint and depcarry `E_f1`). A node through M that keeps following M's epochs for such a role writes under epochs the outside holders lack (depcarry `E_mixed`).

## The two states
- **Derived** while every holder of r holds it through M: secrets derived on demand, nothing boxed or stored; a rotation of M moves them.
- **Boxed** once a grant giving a holder other than M r or above applies (judged by the walk, so a reader cannot forge it by a keyset), or the record grant drops below r. Sticky: the state is read off the role history every node holds, whoever leaves later. Its epochs are fixed: the frozen one, then random rotations. M is boxed like any holder, so a frozen or random epoch goes stale when M's knowing keyset arrives (spec/crypto.md §4 Holders, Stale), at every node alike: a writer outside M rotates D random before it writes again, exactly as for a random thing.
- **Freezing** (the grant making r boxed): read and sync are hash-derived, so safe to box: the granter boxes the current derived epoch to the grantee and to M's keyset and writes its frozen keyset (of sync, step key and claim epoch). No rotation, so a reader with may-grant can do it. Write and admin cannot be frozen (a derived write epoch's scalar is M's scalar plus a public tweak): the first grant outside M of write or admin comes with the granter's random rotation of those roles. Where M has forked, the granter freezes the epoch current on its side, naming it in its box to M.
- **One step secret formula.** Every sync epoch's step secret is `kdf("step key", sync secret, roles secret)` of its claim epoch, from its keyset (random or frozen). Every reader holding both computes it, so a reader outside M granting by may-grant writes a real claim. A derived role's sync epoch boxes nobody and needs no step key.

What it costs: an unshared thing nothing; the first share of r a frozen keyset and a box to M (write or admin: a random rotation); each later rotation of M one random rotation of each boxed role whose box to M it makes stale, made by any node that may rotate it, as an independent thing pays.

## What cannot be had
- **Nobody without M's secret derives.** A derived role has only holders through M.
- **A derived epoch has no KEM public key** (no post-quantum KEM derives public keys), so nothing is sealed to it, and an actor's epochs are random. An Ed25519 key can derive additively, which the derived write key uses.
- **A frozen keyset is not checkable by a store.** A reader granting by may-grant can write a junk step key, denying claims at that epoch until a writer rotates sync; at a random epoch only a writer could (spec/permissions.md, Same thing, other cost).

## Models
- `core/test/tla/derive` (README there): one role, salts, the record grant lowered, forks of M, re-boxes (the rejected design).
- `core/test/tla/depjoint` (README there): read and write, store heads; h, a writer outside M, writes content; write derived until granted outside M.
- `core/test/tla/depcarry` (README there): carriage and claims; x, outside M, writes content and grants h by may-grant (h told the locator only).

| model, cfg | what | result |
|---|---|---|
| depjoint `E_f1`, depcarry `E_f1` | re-box design: the writer outside M writes under the derived epoch its boxes name, knowing y left M | fails `NoLeak` / `NoServe` |
| depjoint `J_m`, depcarry `C_f1` | the two states: it rotates random first | pass |
| depjoint `E_f1stale`, depcarry `E_f1stale` | a frozen epoch not stale by M's keyset outside M | fails `NoLeak` / `NoServe` |
| depcarry `E_mixed` | m follows M's epochs for a boxed role | fails `Conv` |
| depjoint `E_recon`, `E_reconstale` | a write grant boxing the derived write epoch; a boxed write role rotating derived | fails `NoMLeak`, `NoStale` |
| depcarry `E_f2`, `E_f2box` | the derived step secret (`kdf("thing step", M's, tid || salt)`): x grants h, h never gets a claim | fails `Conv` |
| depcarry `C_f2`, `C_f2box` | one step formula | pass |

Not modelled: freezing a derived read role by a grant (read is boxed from genesis in both models; depjoint freezes nothing, write going boxed by a rotation), a freeze concurrent with a rotation of M, sync apart from read (depcarry rotates them together), admin epochs, floors, several rotators through M. Stickiness has no failing control (depjoint passes without it): it is what lets every node read the state from the history it holds.

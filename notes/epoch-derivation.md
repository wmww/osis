# Epoch-level derivation
> Summary: Why epochs are derived from the mint admin's, and the two role states (spec/crypto.md §4 Derived epochs): a role is derived while every holder holds it through the mint admin, boxed (frozen or random, the mint admin boxed like any holder) once a grant outside it, a box or a rotation applies, never back. Conditions, what cannot be had, and the TLA models (derive, depjoint, depcarry, freeze, rotboxed).

D a thing minted with admin M (an actor: its epochs random, with KEM keys), r a role. A holder of D holds it **through M** by the record grant, else **outside M**. The engine: `rotation::role_boxed` (the role state, off the role history), `ActorEpochs::settle_boxed` (a boxed role's view: frozen epochs judged as random, other derived epochs not current), `rotation::cut_into` (a derived role rotates only random, where a grant makes it boxed or a cut; `rotation_due` asks none), `flows::grants::freezing` and `box_write` (the freezing grant); tests `rotation::tests_derived`.

## Verdict
Derivation buys one thing: a removal from M rotates no thing that only M holds. A thing shared outside M gains nothing from it once M rotates, so derivation stops at M's edge, per role, and M is never special (Tess: any observable difference between M and another admin is a bug). Each rule below fails a model without it (Models).

## Conditions
1. **A derived role is due no rotation.** Every holder holds it through M, so a departure from it is M's own (M's rotation moves its epochs) or makes it boxed (a grant outside M, the record grant lowered, a box or a rotation). It rotates only random (as it is made boxed, or a cut). So one derived epoch per epoch of M, `kdf` of M's secret and the tid alone; a rotation supersedes every derived epoch, frozen ones included. (The derive model's design, with holders outside M while derived, needed derived rotations at departures from D, each under a fresh salt: derive `E_int`, `E_nobump`.)
2. **The mint admin carries KEM keys.** Every holder is an actor, M included, so a rotator without M's secret seals to M's KEM key (derive `E_unkeyed`).
3. **No node follows M's epochs for a role held outside M.** A node outside M that took D's current derived epoch from M's epochs it is told of (by re-boxes naming them) keeps encrypting under the epoch a party removed from M derives, for as long as no node through M writes D (depjoint and depcarry `E_f1`). A node through M that keeps following M's epochs for such a role writes under epochs the outside holders lack (depcarry `E_mixed`).

## The two states
- **Derived** while every holder of r holds it through M: secrets derived on demand, nothing boxed or stored; a rotation of M moves them.
- **Boxed** once a grant giving a holder other than M r or above applies (judged by the walk, so a reader cannot forge it by a keyset), or the record grant drops below r, or a box of r or a rotation of r applies, whatever became of the grant it came with (each needs write, or an applying may-grant grant: a reader cannot force it). A grant made void by its granter's concurrent lowering leaves its boxes and its cut valid; were the role still derived, nothing would ever be due and the void grantee would keep a current epoch (rotboxed `E_grant`: the cut; `E_rot`: a freeze, boxed at the derived epoch). Boxed, its box is a departure the next rotation covers, as on a random thing. Sticky: the state is read off the role history every node holds, whoever leaves later. Its epochs are fixed: the frozen one, then random rotations. M is boxed like any holder, so a frozen or random epoch goes stale when M's knowing keyset arrives (spec/crypto.md §4 Holders, Stale), at every node alike: a writer outside M rotates D random before it writes again, exactly as for a random thing.
- **Freezing** (the grant making r boxed): read and sync are hash-derived, so safe to box: the granter boxes the current derived epoch to the grantee and to M's keyset and writes its frozen keyset (the epoch and its epoch of M, no public key). No rotation and no read secret, so a reader or a sync holder with may-grant can do it. Write and admin cannot be frozen (a derived write epoch's scalar is M's scalar plus a public tweak): the first grant outside M of write or admin comes with the granter's random rotation of those roles. Where M has forked, the granter freezes the epoch current on its side, naming it in its box to M.
- **Every freeze counts.** Grants concurrent with each other (M rotated between their views, a fork of M) freeze different epochs; each is current until a rotation supersedes it, as concurrent rotations fork (freeze `E_first`: a key-order winner leaves the loser's grantee holding nothing until a writer acts). A freeze arriving after a random rotation is superseded on arrival at every node, a junk one included: a rotation supersedes every derived epoch, frozen ones included, wherever it derives or not.
- **A frozen epoch is a random epoch boxed to M** at the epoch of M its keyset names (whatever the box says), current whatever becomes of M's record grant: M's close or lowering is a box departure from it, blocking it until a rotation, as for any admin (freeze `E_record`).
- **A frozen epoch is the derivation**: a node holding its epoch of M derives it, never taking it from a box (freeze `E_box`: a junk freeze would leave the nodes through M nothing current). A keyset naming no derived epoch at its epoch of M (junk) freezes there every derived epoch at it, **unkeyed** (`EpochInfo::unkeyed`): current through M, unknown outside, due a rotation by any node that may rotate r, and frozen by the next grant boxing it, which writes its keyset (freeze `E_refreeze`); the junk keyset's own epoch counts everywhere, held by its grantee alone, and is due a rotation (`EpochInfo::junk`) at every node through M, which can tell it is no derivation; so a writer through M rotates both away.
- **Step keys come with the claims that use them** (spec/sync-store.md §3 Step key). Every sync epoch's step secret is `kdf("step key", sync secret, roles secret)` of a claim epoch; a reader writing claims at e puts its own step entry unless one it derives is there. No keyset carries a step key, so nothing a reader writes is trusted by others: a junk entry leaves only its writer's claims unfound, a sync-only freezer writes none (its claims are dummies, as on a random thing) and the next reader's claims bring one (freeze `E_key`, `E_junkkey`). A derived role's sync epoch boxes nobody and needs no step key.

What it costs: an unshared thing nothing; the first share of r a frozen keyset and a box to M (write or admin: a random rotation); each later rotation of M one random rotation of each boxed role whose box to M it makes stale, made by any node that may rotate it, as an independent thing pays.

## What cannot be had
- **Nobody without M's secret derives.** A derived role has only holders through M.
- **A derived epoch has no KEM public key** (no post-quantum KEM derives public keys), so nothing is sealed to it, and an actor's epochs are random. An Ed25519 key can derive additively, which the derived write key uses.
- **A public derivation for frozen keys.** A step key (or any public key) additively derived from M's published one would let anyone check a frozen keyset, but a frozen epoch's step secret reaches its readers outside M, and a non-hardened child secret plus public data gives the parent's: M's step secret (so M's claim keys, opening M's unit as any holder of M) and every sibling thing's. The reason write and admin cannot be frozen.
- **Checking a frozen secret outside M.** Only a node holding the epoch of M a frozen keyset names can tell a frozen secret from the derivation, so a hostile reader with may-grant can freeze a secret of its choosing. That harms only its own grantee, as a reader boxing junk to its grantee on a random thing does: the nodes through M derive the frozen epoch whatever the keyset and boxes say (below).

## Models
- `core/test/tla/derive` (README there): one role, holders outside M while derived, derived rotations under fresh salts, the record grant lowered, forks of M, re-boxes (the rejected design).
- `core/test/tla/depjoint` (README there): read and write, store heads; h, a writer outside M, writes content; write derived until granted outside M.
- `core/test/tla/depcarry` (README there): carriage and claims; x, outside M, writes content and grants h by may-grant (h told the locator only).
- `core/test/tla/freeze` (README there): the freezing grant against a random thing, without a writer acting.
- `core/test/tla/rotboxed` (README there): what makes the role boxed when a grant is void but its boxes and cut stand.

| model, cfg | what | result |
|---|---|---|
| depjoint `E_f1`, depcarry `E_f1` | re-box design: the writer outside M writes under the derived epoch its boxes name, knowing y left M | fails `NoLeak` / `NoServe` |
| depjoint `J_m`, depcarry `C_f1` | the two states: it rotates random first | pass |
| depjoint `E_f1stale`, depcarry `E_f1stale` | a frozen epoch not stale by M's keyset outside M | fails `NoLeak` / `NoServe` |
| depcarry `E_mixed` | m follows M's epochs for a boxed role | fails `Conv` |
| depjoint `E_recon`, `E_reconstale` | a write grant boxing the derived write epoch; a boxed write role rotating derived | fails `NoMLeak`, `NoStale` |
| depcarry `E_f2`, `E_f2box` | the derived step secret (`kdf("thing step", M's, tid)`): x grants h, h never gets a claim | fails `Conv` |
| depcarry `C_f2`, `C_f2box` | one step formula | pass |
| freeze `C_der`, `C_rnd` | the freezing grant against a random thing: sync-only, concurrent and junk freezes, M closing | pass |
| freeze `E_key`, `E_junkkey`, `E_first`, `E_record` | step key in the frozen keyset; first freeze by key order; frozen ends with the record grant | fail |
| freeze `E_box`, `E_refreeze` | the frozen epoch through M is what the box to M carries; a grant boxes an unkeyed derivation without its keyset | fail |
| rotboxed `S_box` | a grant void by its granter's concurrent lowering: boxed by its box or cut, the grantee rotated out | pass |
| rotboxed `E_grant`, `E_rot` | boxed by grants alone; by grants and rotations | fail |

Not modelled: freezing read apart from sync (freeze models sync; depjoint and depcarry hold read boxed from genesis), admin epochs, floors, several rotators through M. Stickiness has no failing control (depjoint passes without it): it is what lets every node read the state from the history it holds.

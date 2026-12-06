# Carriage with keys (TLA+)
> Summary: TLC model of carriage under the dependence proposal (notes/dependence-proposal.md, notes/carriage-design.md) with keys: opens per sharing point whose credentials are its epochs (derived, moving with each rotation of the mint admin, or random), claim keys of direct holders (a group's at sync), ended opens served up to the superseding entry, a per-peer cursor with listing after a dropped record. `NoServe` (no write made knowing a party's departure reaches it) and `Conv` (once nothing moves, every entitled node holds every write, readers can open it, all agree on D's head), with links that keep the writer away from h and g (no designated node); probes and negative controls.

`DepCarry.tla`. D minted with M (key-minted). m admin of M (its only rotator) and of group R; y reader of M, removable from M; x direct reader of D, removable, may make a random rotation of D (as a direct writer, sealed to M by M's KEM key) or spoof (box itself and R at a derived epoch naming an epoch of M that does not exist, of n above any real one); g holds R at sync, R holds read on D, so g keeps D unread, removable from R; h may be granted read on D (told out of band). Points: M (covers M and D) and D (covers D). Commits move only by carriage: `Sync(a, b, P)` serves, in a's log order, what a's judgement of b's credentials of P allows, if b takes every commit served. Crypto as access over the boxes a node holds; a node derives D's epochs at each epoch of M it holds or that a box of D names. Roles read and sync rotate together; write authority and store heads are core/test/tla/depjoint's, finding by address held-model `reconcile`'s.

Rules, each a constant (TRUE in the design; FALSE is the control):
- `ReboxHead`: a box of D at a derived epoch (re-box, grant, rotation) names M's epoch it derives from; a node holding D only moves D's head by it. It names no departure from M.
- `NamedByM`: a commit of D naming an epoch of M is invalid unless its writer holds M (spec/permissions.md §3: `steps` and `derived` entries only along a path through the mint admin).
- `ReboxFirst`: a node takes a write at a derived epoch only once it holds a box of D at that epoch or M's epoch itself; the writer logs one (its re-box) first.
- `PubKey`: M's public key record brings M's rotations to D's holders, in no order (today's spec: no head moves by it, `HeadByKeys`; the outside rules: it makes published epochs stale, used by the `f1` instances).
- `Claims`: a head claim (a box at a current epoch to a holder the peer acts for) opens whole; `SyncClaim`: a holder's sync secret gives its claim key.
- `Hist`: grants and rotations box the past epochs (history boxes), derived ones included.
- `SyncDue`: a departure through a holder at sync makes D's rotation due before the next write.
- `OpenCover`: a credential opens whole only while its epoch covers every departure the judging node knows; else it is ended at that departure.
- `CursorUntil`: an ended open's cursor stops at its until; `Listing`: a dropped record lists from the start; `CredLog`: an open is judged again at each credential change.
- `PointsD`: D opens as a sharing point.

The outside rules (notes/epoch-derivation.md), each a constant, all FALSE for today's spec (the instances above `E_f1`): `Share` (no re-box at a derived epoch; at a node holding no epoch of M a derived epoch is current as published, never moved by M; m's rotations of D random, D being shared), `StaleByKeys` (there, a published epoch is a box to M at its epoch of M: blocked once a departure from M is known), `Blocks` (at m, a derived epoch x or R lacks is blocked: m rotates random), `StepOwn` (TRUE in the older instances too: every sync epoch's step secret from D's own secrets, so x's grant at a derived epoch carries a real claim). `HeadByKeys` (C_pubkey's question): a node holding no epoch of M moves D's head by M's keysets. Further acts: `xwrite` (x, a writer outside M, writes content), `xgrant` (x grants h by may-grant; h is told the locator only, so it opens D by its claim). A random rotation of D carries the keyset of M its box to M names.

m rotates D (derived, a fresh salt) while any current epoch of D does not cover a departure it knows, and re-boxes the direct holders lacking a box at a current epoch.

Ended opens: a credential the judge holds as superseded is served up to the position of the superseding entry (a rotation of D listing its lineage, M's rotation, or a box of D naming M's newer epoch), never past it.

## Run
`../run.sh depcarry`; by hand, from the parent directory:
```
java -XX:+UseParallelGC -cp ~/.cache/tla/tla2tools.jar tlc2.TLC -workers 8 -metadir ../../../target/tlc-states -config depcarry/C_y.cfg depcarry/DepCarry
```

## Instances
Links (but `C_xh`): m–y, m–x, x–g, g–h, y–h: h and g reach m only through other nodes.

| cfg | instance | result | distinct states |
|---|---|---|---|
| `C_x` | x removed from D while it makes a random rotation | pass | 5,539 |
| `C_g` | g removed from R, y removed from M | pass | 1,070 |
| `C_yr` | y removed from M while x makes a random rotation | pass | 5,239 |
| `C_y` | by hand: y removed from M, h granted | pass | 52,184 |
| `C_xh` | by hand: h granted concurrently with x's random rotation (links m–x, x–h, m–y) | pass | 16,288 |
| `C_drop` | by hand: as `C_y`, one record dropped | pass | 278,208 |
| `C_spoof` | x spoofs, y removed from M | pass | 4,352 |
| `C_pubkey` | no re-box rules, M's public key record (`PubKey`) | `Conv` holds: `E_split` is the model's gap, not the spec's | 1,255 |
| `E_pubkey` | by hand: as `C_pubkey` with h granted | fails `NoServe`, as `E_carry`: the public key record gives the head but in no order | |
| `P_h`, `P_g` | probes: h holds, g keeps, a write made knowing y's removal | fail (expected) | |
| `E_spoof` | `NamedByM` off | fails `Conv`: x and g take the made-up epoch of M as M's newest, so D's head there sticks at an epoch nobody holds and no re-box of a real (lower) epoch moves it | |
| `E_carry` | `ReboxFirst` off | fails `NoServe`: m writes at the new derived epoch before its re-box; h, granted before y's removal and holding D only, takes the write while its head is still at M's old epoch, and serves it to y | |
| `E_split` | `ReboxHead` off | fails `Conv`: x and g never learn D's head moved | |
| `E_claim` | no claim keys | fails `Conv`: x, behind after M rotates, is served by m only up to M's rotation | |
| `E_syncclaim` | claim keys only from a holder read (links m–g, not x–g) | fails `Conv`: g likewise. Served by x, g needs no claim: there the re-box is the superseding entry and is served | |
| `E_hist` | no history boxes | fails `Conv`: h cannot open a write made before its grant under an epoch derived from an older epoch of M | |
| `E_points` | only key-minted things open | fails `Conv`: h never opens D | |
| `E_cover` | whole under any current epoch | fails `NoServe`: x's random rotation, concurrent with its removal, stays current beside the removal's and keeps x served | |
| `E_syncdue` | g's departure from R makes no rotation of D due | fails `NoServe`: g, holding D's epoch through R's old keyset, is served the next write | |
| `E_listing` | a dropped record resumes at the log's end | fails `Conv` | |
| `E_credlog` | an open judged once per record | fails `NoServe`: y, removed from M, stays open whole | |

Findings 1 and 2 of notes/adversarial-review-1.md (the `f1` instances: links m–y, m–x, x–y, and `PubKey`):

| cfg | instance | result | distinct states |
|---|---|---|---|
| `E_f1` | today's spec, M's public key record: x, knowing y left M, writes under the derived epoch its boxes name and serves y | fails `NoServe` | 475 |
| `C_f1` | by hand: outside rules, y removed, x writes and may rotate (links m–x, x–y; with m–y too: no violation, unfinished at 96K states) | pass | 23,549 |
| `P_xw` | probe: under the outside rules x rotates and writes knowing y's removal | fails (expected) | |
| `E_f1stale` | outside rules without `StaleByKeys` | fails `NoServe` | 910 |
| `E_blocks` | outside rules without `Blocks`: m writes under the derived epoch M's rotation moved to, which x and R lack | fails `Conv` | 27 |
| `C_share`, `C_shareg` | outside rules: as `C_y` (h granted), as `C_g` | pass | 62,168; 1,070 |
| `E_f2` | today's step secret: x grants h at a derived epoch, h never finds a claim | fails `Conv` | 54 |
| `C_f2` | today's spec with `StepOwn` | pass | 1,884 |
| `C_f2share`, `E_f2share` | outside rules with x's grant and y removed; without `StepOwn` | pass; fails `Conv` | 153,863; 57 |

`C_yr2` and `E_until` (by hand): as `C_yr` with two writes; `E_until` (an ended open's cursor goes to the log's end) fails `Conv`, `C_yr2` passes (38,868 states). With one write no instance needs `CursorUntil`: the re-box is both the superseding entry and a head claim, so an ended open turns whole with nothing past its until.

Not finished: x spoofing with h granted (over 20 minutes at 12 workers); y removed while x makes a random rotation with h granted (over 20 minutes at 14 workers, even without g), and two writes in `C_y`.

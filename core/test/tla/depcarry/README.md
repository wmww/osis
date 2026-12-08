# Carriage with keys (TLA+)
> Summary: TLC model of carriage under the dependence proposal (notes/representation.md, notes/carriage-design.md) with keys: opens per sharing point whose credentials are its epochs (derived, moving with each rotation of the mint admin, or of a boxed role frozen or random), claim keys of direct holders (a group's at sync), outdated opens served up to the superseding entry, a per-peer cursor with listing after a dropped record. `NoServe` (no write made knowing a party's departure reaches it) and `Conv` (once nothing moves, every entitled node holds every write, readers can open it, all agree on D's head), with links that keep the writer away from h and g (no designated node); probes and negative controls.

`DepCarry.tla`. D minted with M (key-minted). m admin of M (its only rotator) and of group R; y reader of M, removable from M; x direct reader of D, removable, may make a random rotation of D (as a direct writer, sealed to M by M's KEM key) or spoof (box itself and R at a derived epoch naming an epoch of M that does not exist, of n above any real one); g holds R at sync, R holds read on D, so g keeps D unread, removable from R; h may be granted read on D (told out of band). Points: M (covers M and D) and D (covers D). Commits move only by carriage: `Sync(a, b, P)` serves, in a's log order, what a's judgement of b's credentials of P allows, if b takes every commit served. Crypto as access over the boxes a node holds; a node derives D's epochs at each epoch of M it holds or that a box of D names. Roles read and sync rotate together; write authority and store heads are core/test/tla/depjoint's, finding by address held-model `reconcile`'s.

Rules, each a constant (TRUE in the design; FALSE is the control):
- `ReboxHead`: a box of D at a derived epoch (re-box, grant, rotation) names M's epoch it derives from; a node holding D only moves D's head by it. It names no departure from M.
- `NamedByM`: a commit of D naming an epoch of M is invalid unless its writer holds M (spec/keys.md §4 Boxes: `steps` and `derived` entries only along a path through the mint admin).
- `ReboxFirst`: a node takes a write at a derived epoch only once it holds a box of D at that epoch or M's epoch itself; the writer logs one (its re-box) first.
- `PubKey`: M's public key record brings M's rotations to D's holders, in no order (the re-box design: no head moves by it, `HeadByKeys`; `Boxed`: it makes frozen epochs stale, used by the `f1` instances).
- `Claims`: a head claim (a box at a current epoch to a holder the peer acts for) opens whole; `SyncClaim`: a holder's sync secret gives its claim key.
- `Hist`: grants and rotations box the past epochs (history boxes), derived ones included.
- `SyncDue`: a departure through a holder at sync makes D's rotation due before the next write.
- `OpenCover`: a credential opens whole only while its epoch covers every departure the judging node knows; else it is outdated at that departure.
- `CursorUntil`: an outdated open's cursor stops at its until; `Listing`: a dropped record lists from the start; `CredLog`: an open is judged again at each credential change.
- `PointsD`: D opens as a sharing point.

The two role states (notes/epoch-derivation.md): `Boxed` (D's read and sync are held outside M, by x and R, from genesis, so boxed: at every node, m included, a derived epoch counts only as frozen, named by a box of D, current until a rotation of D supersedes it, never moved by M; m's rotations of D random; no re-box), with controls `Mixed` (m still follows M's epochs for D: a node through M treating a boxed role as derived) and `StaleByKeys` FALSE (a frozen epoch outside M is not stale by M's keyset); `StepOwn` (TRUE in the re-box instances too: every sync epoch's step secret from D's own secrets, so x's grant carries a real claim). `Boxed` FALSE is the re-box design (the instances above `E_f1`). `HeadByKeys` (C_pubkey's question): a node holding no epoch of M moves D's head by M's keysets. Further acts: `xwrite` (x, a writer outside M, writes content), `xgrant` (x grants h by may-grant; h is told the locator only, so it opens D by its claim). A random rotation of D carries the keyset of M its box to M names.

m rotates D (in the re-box design derived, a fresh salt; D boxed, random) while any current epoch of D does not cover a departure it knows, and re-boxes the direct holders lacking a box at a current epoch.

Outdated opens: a credential the judge holds as superseded is served up to the position of the superseding entry (a rotation of D listing its lineage, M's rotation, or a box of D naming M's newer epoch), never past it.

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

The re-box design's failures (the `f1` instances: links m–y, m–x, x–y, and `PubKey`):

| cfg | instance | result | distinct states |
|---|---|---|---|
| `E_f1` | the re-box design, M's public key record: x, knowing y left M, writes under the derived epoch its boxes name and serves y | fails `NoServe` | 384 |
| `C_f1` | by hand: `Boxed`, y removed, x writes and may rotate (links m–x, x–y) | pass | 23,549 |
| `P_xw` | probe: `Boxed`, x rotates and writes knowing y's removal | fails (expected) | |
| `E_f1stale` | `Boxed` without `StaleByKeys` | fails `NoServe` | 639 |
| `E_mixed` | `Boxed` with `Mixed`: m writes under the derived epoch M's rotation moved to, which x and R lack | fails `Conv` | 28 |
| `C_box`, `C_boxg` | `Boxed`: as `C_y` (h granted; by hand), as `C_g` | pass | 62,377; 1,070 |
| `E_f2` | the re-box design with the derived step secret (`kdf("thing step", M's, tid || salt)`): x grants h at a derived epoch, h never finds a claim | fails `Conv` | 29 |
| `C_f2` | the re-box design with `StepOwn` | pass | 1,884 |
| `C_f2box`, `E_f2box` | `Boxed`, x's grant at the frozen epoch and y removed (by hand); without `StepOwn` | `C_f2box` unfinished (no violation in 25 minutes at 4 workers); fails `Conv` | ; 62 |

The carriage instances above `E_f1` run under the re-box design's key rules; their carriage rules (claims, history boxes, covering, listing, cursors) do not read how derived epochs are judged, and were not re-run under `Boxed`.

`C_yr2` and `E_until` (by hand): as `C_yr` with two writes; `E_until` (an outdated open's cursor goes to the log's end) fails `Conv`, `C_yr2` passes (38,868 states). With one write no instance needs `CursorUntil`: the re-box is both the superseding entry and a head claim, so an outdated open turns whole with nothing past its until.

Not finished: x spoofing with h granted (over 20 minutes at 12 workers); y removed while x makes a random rotation with h granted (over 20 minutes at 14 workers, even without g), and two writes in `C_y`.

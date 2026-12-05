# Carriage with keys (TLA+)
> Summary: TLC model of carriage under the dependence proposal (notes/dependence-proposal.md, notes/carriage-design.md) with keys: opens per sharing point whose credentials are its epochs (derived, moving with each rotation of the mint admin, or random), claim keys of direct holders (a group's at sync), ended opens served up to the superseding entry, a per-peer cursor with listing after a dropped record. `NoServe` (no write made knowing a party's departure reaches it) and `Conv` (once nothing moves, every entitled node holds every write, readers can open it, all agree on D's head), with links that keep the writer away from h and g (no designated node); probes and negative controls.

`DepCarry.tla`. D minted with M (key-minted). m admin of M (its only rotator) and of group R; y reader of M, removable from M; x direct reader of D, removable, may make a random rotation of D (as a direct writer, sealed to M by M's KEM key); g holds R at sync, R holds read on D, so g keeps D unread, removable from R; h may be granted read on D (told out of band). Points: M (covers M and D) and D (covers D). Commits move only by carriage: `Sync(a, b, P)` serves, in a's log order, what a's judgement of b's credentials of P allows, each D commit preceded by the copies it carries. Crypto as access over the boxes a node holds; a node derives D's epochs at each epoch of M it holds. Roles read and sync rotate together; write authority and store heads are core/test/tla/depjoint's, finding by address held-model `reconcile`'s.

Rules, each a constant (TRUE in the design; FALSE is the control):
- `Carry`: a D commit made at, or boxing at, a derived epoch at M's epoch k carries M's rotation k as a copy under D's unit.
- `Claims`: a head claim (a box at a current epoch to a holder the peer acts for) opens whole; `SyncClaim`: a holder's sync secret gives its claim key.
- `Hist`: grants and rotations box the past epochs (history boxes), derived ones included.
- `SyncDue`: a departure through a holder at sync makes D's rotation due before the next write.
- `OpenCover`: a credential opens whole only while its epoch covers every departure the judging node knows; else it is ended at that departure.
- `CursorUntil`: an ended open's cursor stops at its until; `Listing`: a dropped record lists from the start; `CredLog`: an open is judged again at each credential change.
- `PointsD`: D opens as a sharing point.

Ended opens: a credential the judge holds as superseded is served up to the position of the superseding entry (a rotation of D listing its lineage, or M's rotation), never past it.

## Run
`../run.sh depcarry`; by hand, from the parent directory:
```
java -XX:+UseParallelGC -cp ~/.cache/tla/tla2tools.jar tlc2.TLC -workers 8 -metadir ../../../target/tlc-states -config depcarry/C_y.cfg depcarry/DepCarry
```

## Instances
Links (but `C_xh`): m–y, m–x, x–g, g–h, y–h: h and g reach m only through other nodes.

| cfg | instance | result | distinct states |
|---|---|---|---|
| `C_x` | x removed from D while it makes a random rotation | pass | 2,853 |
| `C_g` | g removed from R, y removed from M | pass | 1,121 |
| `C_y` | by hand: y removed from M, h granted | pass | 33,759 |

Two writes in `C_y` (`MaxW = 2`) did not finish inside the heavy lane's 10 minutes at 14 workers.
| `C_xh` | by hand: h granted concurrently with x's random rotation (links m–x, x–h, m–y) | pass | 16,288 |
| `C_drop` | by hand: as `C_y`, one record dropped | pass | 163,333 |
| `P_h`, `P_g` | probes: h holds, g keeps, a write made knowing y's removal | fail (expected) | |
| `E_carry` | no carried rotation of M | fails `NoServe`: h, holding D only, takes a write without M's rotation and serves it to y, whose derived epoch is still current there | 8,688 |
| `E_split` | ... | fails `Conv`: x and g never learn D's head moved | 83 |
| `E_claim` | no claim keys | fails `Conv`: x, behind after M rotates, is served only up to M's rotation; its re-box comes later | 21 |
| `E_syncclaim` | claim keys only from a holder read | fails `Conv`: g likewise | 47 |
| `E_hist` | no history boxes | fails `Conv`: h cannot open a write made before its grant under an epoch derived from an older epoch of M | 5,813 |
| `E_points` | only key-minted things open | fails `Conv`: h never opens D | 4 |
| `E_cover` | whole under any current epoch | fails `NoServe`: x's random rotation, concurrent with its removal, stays current beside the removal's and keeps x served | 367 |
| `E_syncdue` | g's departure from R makes no rotation of D due | fails `NoServe`: g, holding D's epoch through R's old keyset, is served the next write | 62 |
| `E_until` | an ended open's cursor goes to the log's end | fails `Conv`: entries past the until are skipped when the open turns whole | 1,072 |
| `E_listing` | a dropped record resumes at the log's end | fails `Conv` | 33 |
| `E_credlog` | an open judged once per record | fails `NoServe`: y, removed from M, stays open whole | 123 |

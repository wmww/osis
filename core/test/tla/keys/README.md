# Key models (TLA+)
> Summary: TLC model of spec/keys.md §9 Taken in for writes (unbacked epochs): an honest write under an epoch whose rotation commit a removal its writer had not received makes invalid (`CutEpoch.tla`).

Run: `../run.sh cutepoch`. A model goes once the design it checks is built and default tests carry its controls (notes/principles.md, Model before building).

## Unbacked epochs (`CutEpoch.tla`)
Thing T, read alone. A (admin) removes W (writer) once (R: a rotation boxing the holders A knows but W, naming the commits of W A holds) and may grant G read with history once (a rotation boxing G). Z and A write under a current epoch not blocked at them (blocked: made by or boxing W once R is held, or leaving out a holder known), rotate, re-seal a current holder lacking a box at a current epoch (blocked or not: a box is encrypted under its holder's keyset), and make history adds at an epoch not blocked. W, hostile, makes one rotation ordered before every other commit or after every one made yet, boxing any of A, Z, G, and hands it to any honest node at any time; honest nodes sync whole. An epoch waits while its keyset is not held whole (an epoch it lists; R, where its rotator held R). Current needs a valid rotation commit (W's: R not held, or ordered before R and named by it).

`Rule` (which epochs take a write in): `rc` (a valid rotation commit, the rule before), `cut` (also one invalid only by a cut: ordered before R), `any` (the rule: any held rotation commit; its own boxes give its secret; history carries it where a held write names it, whatever its n), `nocarry` (`any`, history carrying it never), `carryall` (`any`, history carrying every such epoch held). Invariants: `Kept` (settled, every honest write taken in and read by every holder of read), `NoGain` (a write made holding R is under no epoch W reads), `NoCur` (a node holding R counts no epoch without a valid rotation commit current), `Bound` (every epoch history carries as not established is named by a write); probe `Probe` (an honest write under W's epoch read at a node holding R). `MaxH` honest rotations and writes (`HRots`: whether A and Z rotate; Z alone writes), `MaxW` 1.

| cfg | setting | result | distinct states |
|---|---|---|---|
| `CE_any` | `any`, `MaxH` 1 (by hand: 760 CPU-s, about 70 s on 14 workers) | pass | 233,867 |
| `CE_any_rot` | `any`, `HRots`, `MaxH` 2 (by hand) | no violation (unfinished: stopped at 1.9M distinct states, depth 11, 1.3M queued, 4 min on 14 workers) | 1,921,190+ |
| `CE_rc` | `rc` (by hand, 3 min at one worker) | **fails** `Kept`: R, then W's rotation stamped before it reaches Z first; Z writes under it; nobody takes the write in | 36,941 |
| `CE_cut` | `cut` | **fails** `Kept`: W's rotation stamped after R reaches Z first; Z writes under it; it is no cut, and the write is lost | 38,155 |
| `CE_nocarry` | `nocarry` (by hand, under 2 min at one worker) | **fails** `Kept`: A grants G after R; Z's write under W's epoch is kept, but G never gets the epoch's secret | 69,309 |
| `CE_carryall` | `carryall` | **fails** `Bound`: W's rotation, boxed to A with no write under it, goes into A's history add (engine: `rotation::tests_reseal::an_unbacked_epoch_no_write_names_is_carried_in_no_history`) | 1,032 |
| `CE_probe` | probe | **fails**, as meant | 21,940 |

Not modelled: several roles, forks (the keyset's names: spec/validity.md §5.4, `ForkIntake`), floors, stores and deposits, W's lists and history boxes, snapshots.

# Key models (TLA+)
> Summary: TLC models of keys: spec/keys.md §9 Taken in for writes (unbacked epochs: an honest write under an epoch whose rotation commit a removal its writer had not received makes invalid, `CutEpoch.tla`); when a node takes a thing's secrets so Removed is never held (`NeverHeld.tla`, notes/never-held.md); a design study of a roster served by the roster (`RosterServed.tla`).

Run: `../run.sh cutepoch`, `../run.sh neverheld`. A model goes once the design it checks is built and default tests carry its controls (notes/principles.md, Model before building).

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

## Never held (`NeverHeld.tla`)
The rule of notes/never-held.md and the rules it replaces; the module header says what is modelled. `Rule` (main, third, gate1, two, fix, fixNoPass, roster), `Cover` (ever, narrow, now), `Copies` (a deciding write also under its holder's grant commit's epoch), `All` (take only where every held role entry opens and every epoch they name is reached), `ProveRO` (prove older epochs with reading-only secrets while undecided), `MaxE` entries (the mint among them), `MaxCur` 3, `LMax` passes, `Steps` (N's steps after Done before `Live` asks it settled; 0 off), `Lag` (none: sources serve by N's proofs as they are; naive: by the proofs they took, a pass ending heard out; settled: and ending only once they took N's proofs as they are). Invariants: `QSecrets`, `QHeld`, `QOpens` (at quiet N holds, keeps and opens what a twin given its roles now does), `NoLoop`, `Bound`, `Latency`, `Live`.

| cfg | setting | result | distinct states |
|---|---|---|---|
| NH_fix | fix, narrow, copies, all, ProveRO, 5 entries | pass | 5,152,545 |
| NH_fix4 | NH_fix at 4 entries, `Live` (12 steps) | pass | 786,170 |
| NH_fix_nocopy | NH_fix without copies | pass | 5,055,326 |
| NH_lag | NH_fix, `Lag` settled (by hand: 3,500 CPU-s) | pass | 13,900,330 |
| NH_lag4 | NH_fix4, `Lag` settled, `Live` at 22 steps (by hand: 660 CPU-s) | pass | 1,983,730 |
| NHC_lag_naive | NH_fix4, `Lag` naive | fails `Bound`: joining after its removal, judged before its claim's older proof is taken | 620,125 |
| NHC_fix_noall | NH_fix without `All` | fails `QSecrets`: overlooked, then removed under the epoch it missed, N keeps its old sync secret | 2,711,649 |
| NHC_fix_noro | NH_fix without `ProveRO` | fails `Bound`: joining after its removal, N is served M's coverage only up to the lowering; its own claim would have proved the epoch the removal lies under | 552,058 |
| NHC_fix_ever | NH_fix, coverage ever | fails `QHeld`: a removed N is served T's entries for good | 1,246,362 |
| NHC_fix_now | NH_fix, coverage now | fails `QSecrets`: a derived-role reader of M is never served the lowering | 118,752 |
| NHC_fix_nopass | judged at once | fails `Bound`: derives on the record before the lowering arrives | 4,962 |
| NHC_first4 | NH_fix4, and once a pass judged since N began following T, a role's growth taken at once (`fixFirst`) | fails `Bound`: removed before it joined, judged none at its first pass, then granted sync: the grant's coverage serves N its old read grant before the removal, and it reads | 181,316 |
| NHC_main | today | fails `Bound` | 5,012 |
| NHC_main_quiet | today, quiet only | fails `QHeld`: keeps the stub's entries | 166,878 |
| NHC_third | the third option, ever | fails `Bound` | 5,012 |
| NHC_third_live | ... `Live` only, 4 entries | fails `Live` | 3,263,160 |
| NHC_gate1 | the direction as built, narrow | fails `Bound`: judged on the record, the lowering held but unopened | 112,692 |
| NHC_gate1_loop | ... `NoLoop` only | fails `NoLoop` | 4,591,058 |
| NHC_two_narrow | option a, narrow, `LMax` 1 | fails `Latency`: two passes | 120,607 |
| NHC_two_reach | ... `LMax` 2 | fails `QSecrets`: overlooked then removed, as NHC_fix_noall | 3,975,890 |
| NHC_two_loop | option a, ever, `NoLoop` only | fails `NoLoop`: a claim's stored sync secret, dropped, served again | 5,780,768 |
| NHC_roster | option b, narrow | fails `QSecrets`: overlooked then removed, the removal never served | 1,965,699 |
| NHC_roster_ever | option b, ever | fails `QHeld` | 1,170,423 |

## Served roster (design study, not adopted)
A thing's role entries open to whoever holds them, and a source judges by its own roster whom it serves. `NeverHeld.tla` rules `served`, `servedEager`, `servedNow` (`../run.sh neverserved`): one source. `RosterServed.tla` (`../run.sh rosterserved`): four nodes, each holding part of the roster. Settings and controls: the module headers and the comments in `../run.sh`. Open findings: `RS_line_given`, `RSC_saw`.

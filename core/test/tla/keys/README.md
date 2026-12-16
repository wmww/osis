# Key models (TLA+)
> Summary: TLC models of keys: spec/keys.md §9 Taken in for writes (unbacked epochs: an honest write under an epoch whose rotation commit a removal its writer had not received makes invalid, `CutEpoch.tla`); when a node takes a thing's secrets so Removed is never held (`NeverHeld.tla`, notes/never-held.md); a design study of a roster served by the roster (`RosterServed.tla`); the four models of the simple keys design (issues/simple-keys-build.md): `ActorRemovals.tla`, `KeyRot.tla`, `OpenKem.tla`, `StoreStamps.tla`, `ForkKeys.tla`, `HostileRot.tla`.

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

## Simple keys (issues/simple-keys-build.md)
Each module's header says what is modelled. Run: `../run.sh actorremovals|keyrot|openkem|storestamps|forkkeys|hostilerot`. Distinct states; "by hand" configs are not in `run.sh`'s list.

**`ActorRemovals.tla`**: how an end inside an actor that makes no key reaches a thing above. `HeardStops` (no party accepted against what carriers held when they synced), `SeenStops` (the same once the store held a write on the party), `NeverRefused`, `Private`.

| cfg | setting | result | states |
|---|---|---|---|
| AR_eager, AR_eager4 (by hand) | every end carried at once; 3 and 4 writes | pass | 690,457 at 4 |
| AR_eager_relay, AR_eager_grant | two levels, an actor between; with a member that may only grant | pass | 122,545; 760,003 |
| ARC_eager_private | | **fails** `Private`: its cost | |
| AR_use, AR_use4 (by hand) | carried once the party showed itself | pass (`SeenStops`, `NeverRefused`, `Private`) | 549,405 at 4 |
| ARC_use_heard, ARC_use_relay | | **fail** `HeardStops`: accepted once after carriers that knew had synced | |
| AR_enc, AR_enc4 (by hand) | candidate 2: ends sealed per party | pass, all four | 579,633 at 4 |
| ARC_none | nothing carried | **fails** `SeenStops` | |
| ARC_rootall | candidate 1, every head version | **fails** `NeverRefused` | |
| ARC_rootany, ARC_rootany_grant | candidate 1, any head | **fail** `HeardStops`; `NeverRefused` with a non-admin granter | |

The measure compares with the role writes, so it does not fit candidate 1's safety: only its refusals and the any-head admission are shown.

**`KeyRot.tla`**: one read key, sealed to actors' current keys. `Excluded` and `BothWays` at rest, `NoRegress` always, `Bounded`.

| cfg | setting | result | states |
|---|---|---|---|
| KR_chain, KR_chain2 (by hand: 284 s), KR_chain_self | a removal two actors down, by an admin (one and two spurious rotations) or by the party itself | pass | 41,326 at two; 1,103 |
| KRC_chain_lazy | actors rotated lazily | **fails** `Excluded` | |
| KR_conc | two rotators of the actor, one without the removal | pass | 11,634 |
| KRC_conc_single | sealed to one concurrent key | **fails** `NoRegress` | |
| KR_cycle, KR_cycle_self, KR_cycle3 | things that read each other, rule "reach" | pass (`Excluded`, `BothWays`, `Bounded`) | 106; 130; 1,519 |
| KRC_cycle_naive, KRC_cycle_naive_leak | each sealed at the other's current key | **fail** `Bounded`, `NoRegress` | |
| KRC_cycle3_one | looking one box deep | **fails** `NoRegress` | |
| KRC_cycle_race | rule "reach" | **fails** `NoRegress`: a finding. A writer of X that has not heard seals X to Y's old key after Y rotated; the window ends when X rotates | |

| KR_ringw (by hand: 2,370 CPU-s; 8 keys a thing) | a ring whose X is written only through Y, rule "pair" | pass | 345,987 |
| KRC_ringw_plain, KRC_ringw_excl (by hand, the same 8 keys: 600 CPU-s) | any key a writer cannot open is due; but those the rule leaves Y out of | **fail** `Bounded`: the second is a finding | |
| KRC_noclosed | role commits handed on without their basis | **fails** `NoUndo` | |

Due is read from the basis (`knew`). `NoUndo`: no rotation supersedes a key made holding the removal without holding it. "pair" is one step in the model; in the build it is three commits.
Not modelled: floors, derived keys, history, nodes that hold only some of an actor's records (issues/simple-keys-build.md §3a). Two spurious rotations with two rotators did not finish in 12 minutes at 6 workers.

**`OpenKem.tla`**: whom a peer serves by a challenge to an actor's keys. `NoWrong`, `GetsIn` at rest.

| cfg | setting | result | states |
|---|---|---|---|
| OK_sides, OK_sides5 (by hand) | every current key of one side; 4 and 5 keys | pass | 1,539,872 at 5 |
| OK_fork, OK_fork5 (by hand: 530 s at 6 workers) | the actor forked | pass | 644,816; 9,840,672 |
| OK_forge | a removed writer signing key records | pass | 231,488 |
| OK_behind | the peer hears only through a member | pass | 740,896 at 5 |
| OKC_any, OKC_ever | one current key enough; any key held | **fail** `NoWrong` | |
| OKC_all_fork | every side's keys asked for | **fails** `GetsIn` | |
| OKC_noevidence | key records counted whatever role signed them | **fails** `NoWrong` | |

**`StoreStamps.tla`**: two blind stores around a writer's removal. `HonestKept` and `JunkGoes` at rest, `NoLateTake`, `GenBound`.

| cfg | setting | result | states |
|---|---|---|---|
| SS_now | the rule | pass | 49,377 |
| SS_nodeposit | no deposits, the depositor reaching a writer | pass | 6,446 |
| SSC_nodeposit_away | ... not reaching one | **fails** `HonestKept`: what leaving deposits out costs | |
| SSC_norestamp, SSC_date, SSC_relay, SSC_rolesafter | each rule dropped | **fail** | |

**`RosterServed.tla`**, `ShowNewer`: RS_line_shown passes (the two who could not meet do), RSC_shown_later fails `NoLater` (a node truly removed is shown one later grant).

**`ForkKeys.tla`**: one read key through a fork. `NoOpen`, `EndKeeps` at rest, `Bounded`.

| cfg | setting | result | states |
|---|---|---|---|
| FK_rule | Counts by base, a history carrying its own side or a side void for good; 6 keys, 2 writes | pass | 3,927 |
| FKC_any | a key record counts wherever its writer does | **fails** `Bounded` | |
| FKC_carryall | a history carries every key its writer opens | **fails** `NoOpen` | |
| FKC_carrycounts | ... only keys that count | **fails** `EndKeeps` | |

Not modelled: blind stores (opens: `OpenKem`), a ring of three removals, default sides, the walk itself (a reading is a set of applied removals).

**`fork_above.py`** (`python3 fork_above.py`): a thing T written through a forked actor M by a member on each side. Counting a key of T by T's ends alone (`own`) **fails** `Bounded` in every world: each side's box is sealed to a key of M that does not count on the other, so each rotates T against the other for as long as the fork stands. The rule (`sealed`, spec/keys.md §1) passes `Bounded`, `NoOpen` and `Rest` with T read by M, two levels up, in a ring of readers, with a record never held, and with a hostile writer adding boxes (at most 2,633 states). A box added later unmaking its key (`anybox`) **fails** `Bounded` where the hostile boxes are sealed to the sides' keys (`cross`): each costs a side a rotation, none under the rule. Where one side closed M (`close`), `sealed` **fails** `Bounded` and the mark (`mark`) passes. Due has all four clauses. Not modelled: the paired rotation, floors.

**`held_beside.py`**: a rotation whose basis may not reach an applied removal. `basis` **fails** `NoReseal`, naming it in the basis **fails** `Counts`, `beside` passes.

**`log_counts.py`** (`python3 log_counts.py [LEN]`): a follower judging an actor's keys from what its log shows against a holder, over every run of LEN role commits (3: 98,304 readings; 4 by hand, 30 s: 3,145,728) in three readings, a fork among them, by a simplified walk. `shown` passes `Same`; a plain reader's end as a header alone, or a writer's grant, **fails**.

**`withheld.py`**: role commits held without their `roles.0` part, with a hostile reader and a hostile server, over five stories of who ended C. Stopping every writer (`untold`) **fails** `Live`; reading the part as absent **fails** `NoGain` (the removed party is boxed at the key made after its removal); ends named in the header, the key frozen only while its commit pends (`named`), **fails** `NoGain` where a reader's junk header names the admin whose grant is held back; freezing also what fails while a held-back part may be why (`undecided`) passes 9,126 showings, and without the freeze **fails** `NoGain`.

**`log_served.py`**: who is served a log, with parties that name logs they do not hold, a second node of the same party, and a removed member showing the log as it had it. Taking a peer's word that a log is named for a thing (`word`) **fails** `NoLeak` to all three; counting the word only of a peer that shows the log (`given`) **fails** it to the removed member; the thing itself showing the actor used, by a role commit signed along a path through it that gives a role now (`shown`), passes, and reaches a follower three hops from any member.

`fork_above.py` also checks `NoHand`: carrying a key by the ends of its own thing alone hands one side's key of T to the admin that side removed; by the ends of what it is sealed to as well (spec/keys.md §7) it passes every world.

**`HostileRot.tla`**: a hostile writer of actor M under A under G. `Live`, `Heal`, `Work`.

| cfg | setting | result | states |
|---|---|---|---|
| HR_rule, HR_rule4 (by hand: 420 s at 6 workers) | 3 and 4 records | pass | 198,403; 8,210,766 |
| HRC_all | a writer rotates only when it opens no current key | **fails** `Live` | |

Argued, not modelled: a basis naming what does not exist (the record never arrives); a basis leaving a removal out (Due 1: one honest rotation); a box made to lead back (it names a superseded key: Due 2, one honest rotation of M); a reader of M (it signs nothing that counts; it answers challenges for M until M rotates).

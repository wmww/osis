# Unjudged entries (TLA+)
> Summary: TLC model `Unjudged.tla`: how long a reader keeps what it cannot judge, whatever it awaits (notes/pending.md). Kept while issues/parked-kept-for-good.md is open.

Files: `Unjudged.tla`, one `.cfg` per instance (`UJ_*` pass; `UJC_*` must fail). Run: `../run.sh unjudged` (under a minute).

## What is modelled
How long a reader keeps what it cannot judge (notes/pending.md). A logger L stands by entry e (a minting) while its judgement needs it; what e awaits is, by `Kind`, record blob R that L logs with it ("src") or a local input that reaches each reader on its own ("local"; `LocalFair`: eventually, else maybe never). L's need flips up to `Flips` times, and between flips it logs or drops e and R one at a time in any order. Readers r1, r2 meet L and each other. A reader holding e without its input pends it; with both it has applied e and judges as L does. `Rule`: what ends a pending entry ("keep": nothing; "shown": no source shows e; "pass": a complete pass begun after it came ended still pending; "now": at any time, which covers the built grace, the passes in flight as its commit came). `Hide`: a reader shows e only once applied (FALSE: every entry its store holds). `Memo`: after such a drop e is not fetched again while ("none") never, ("shown") a source shows e, ("ground") what it awaits is not to be had, ("both") a source shows e and what it awaits is not to be had; ("copy") a carrier stands, the reader keeping its pending copy meanwhile, which applies as a pending one does (the built rule). `Carry`: what carries a copy ("rows": its rows show e; "followed": a source it does not know serves it outdated shows e; "supply": ... and also shows what e awaits). `Out`: r1 removed, its rows only growing ("once", "back": whole again). `Restarts`: r1 restarts, the outdated stance lost until a connection tells it again. `Hostile`: a source never withdrawing, showing "e" or "eR". `Part`: e's parts carried separately: "also", a second part B on a thing T outside each reader's closure whose minting it holds, so B has no carrier and leaves at any time while it waits, e's blob staying for its other part; T may enter (`EnterFair`), applying a waiting B and pulling T's unit anew, which brings B again; "only", B the only part the reader holds (Kind "local", its input T entering). Properties: `Agree` (liveness: each reader with its input in hand comes to hold e exactly while L needs it), `Settles` (no copy or pending e for good), `Grounded` (in the end e is kept unjudged only while L or the hostile source shows it), `Quiet` (no storm).

| cfg | result |
|---|---|
| UJC_keep | fails `Agree`: L withdraws e and R; a reader keeps e pending for good (world seed 208062627705) |
| UJC_shown | fails `Agree`: r1 and r2 both pend e, L withdraws it; each shows it to the other for good |
| UJ_shown_hide | pass, 447 |
| UJC_pass | fails `Agree`: r1 drops e, fetches it back from r2, which drops it and fetches it from r1, for good |
| UJC_pass_memo | fails `Agree`: both drop e before L shows R; L shows e throughout, so neither fetches it again |
| UJ_pass_ground, UJ_pass_both | pass |
| UJ_pass_copy | a grace of a pass: pass, 624 |
| UJC_copy_out | fails `Settles`: a removed reader's rows lose nothing, its copy kept for good |
| UJ_copy_out, UJ_copy_back | pass |
| UJ_built_src, UJ_built_local | a grace of a pass with a hostile source, a removed reader whole again and a restart: pass `Agree`, `Grounded`, `Quiet` (6,934 and 2,304); swept by hand over every `Kind`, `LocalFair`, `Out`, `Hostile` and `Restarts` 0-1: all pass |
| UJ_now_src, UJ_now_local | a drop at any time, so any grace, the built one (the passes in flight) included, with a hostile source, a removed reader and a restart: pass (the grace is cost alone) |
| UJ_ground_local | no copy, not fetched again until the local input arrives: pass |
| UJC_supply_local | fails `Quiet`: no source supplies a local input, so the copy is dropped and fetched again for good |
| UJC_keep_local | fails `Grounded`: kept until judged, an input that never comes keeps a withdrawn entry for good (parked today) |
| UJ_part_src, UJ_part_local, UJ_part_now_src, UJ_part_now_local | `Part` "also" with the built rule and with a drop at any time, a hostile source, a removed reader whole again and a restart: pass `Agree`, `Grounded`, `Quiet` (B held exactly while L needs it once T entered); swept by hand over `Rule` pass and now, every `Kind`, `LocalFair`, `EnterFair`, `Out` none and back, `Hostile`: all 88 pass |
| UJC_part_only | fails `Quiet`: a blob whose every part the reader holds lies outside its closure: nothing keeps it known, so it is fetched and dropped for good while T stays out (notes/pending.md, The model) |

## Not modelled
Several bodies or units; a store (it keeps what no writer deletes, so under rule "shown" its readers keep a withdrawn deposit while it does).

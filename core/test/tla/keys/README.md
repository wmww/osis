# Key models (TLA+ and Python)
> Summary: Models of one read key per thing, actors and rosters in the clear (spec/keys.md, spec/sync-judgement.md §2 Logs, spec/sync-opens.md, spec/sync-store.md): what each is for, its settings, results and controls, and what no model covers.

A model goes once the design it checks is built and default tests carry its controls (notes/principles.md, Model before building). Each module's header says what is modelled. Distinct states; "by hand" configs are not in `run.sh`'s list. A pass is "no failure this small". `python3 <file>` runs the Python ones.

| model | run | question |
|---|---|---|
| `KeyRot.tla` | `../run.sh keyrot` | who opens a current key once nothing is due, through actors, concurrent keys and rings of readers |
| `HostileRot.tla` | `../run.sh hostilerot` | what a hostile writer of an actor can force |
| `ForkKeys.tla` | `../run.sh forkkeys` | one read key through a fork |
| `fork_above.py` | | a thing above a forked actor |
| `held_beside.py` | | a basis that may not reach an applied removal |
| `withheld.py` | | role commits held without their `roles.0` part |
| `ActorRemovals.tla` | `../run.sh actorremovals` | how an end inside an actor that makes no key reaches a thing above |
| `log_counts.py` | | what an actor's log must show for a follower to judge as a holder |
| `log_served.py` | | whom an actor's log is served to, and what shows a member that never acted |
| `OpenKem.tla` | `../run.sh openkem` | whom a challenge to an actor's keys lets in |
| `RosterServed.tla` | `../run.sh rosterserved` | one roster held in parts, served by what each node holds |
| `StoreStamps.tla` | `../run.sh storestamps` | blind stores around a writer's removal |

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

Due is read here from the basis (`knew`); spec/keys.md §4 compares each current key's boxes with the roster, which gives the same where both read the same roster. `NoUndo`: no rotation supersedes a key made holding the removal without holding it. "pair" is one step in the model; in the build it is three commits.
Not modelled: floors, derived keys, history, nodes that hold only some of an actor's records. Two spurious rotations with two rotators did not finish in 12 minutes at 6 workers.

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

**`RosterServed.tla`**: four nodes, each holding part of one thing's roster. The rule (RS_full, RS_line, RS_star, RS_fork, RS_founder, RS_hostile, RS_line_shown) passes. Two nodes that each know the other as removed never meet (RS_line_given **fails** `Converge`) unless each shows its newer grant (spec/sync-opens.md §6 Show); its cost is that a party truly removed is shown one later grant (RSC_shown_later **fails** `NoLater`). Open finding: RSC_saw, an admin told of an end it cannot hand on writes a grant that a node not told serves to the removed party. The controls: the comments in `../run.sh`.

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

The same file, a grant shown where it is used (spec/sync-judgement.md §2 Evidence): the follower holds every header, an end is its header (whom it ends, its list), and a grant's part is shown once its receiver signed a shown role commit; a writer that may grant, and a party granted sync, raised, signing, leaving and removed (3: 52,728 readings). `used` and `bare leave` (a leave shows nothing of who left) pass `Same` with nothing undecided. `held back` (a server holds one owed part back; the header says the commit grants a party that signed; what the part could change is undecided) passes. `untold` (the header says nothing) **fails** `Same`: a raise held back, and a grant held back that makes a later may-grant grant apply. `false tag` (a granter marks its grant as another party's; shown by receiver alone) **fails** `Live`: that party's keys stay undecided for good; `tag shown` (shown also once the marked party signed) passes. A stranger's leave named in a writer's basis: taken by its signature alone (`any leave`), or by a secret alone, which every reader of the actor knows (`unbound mark`), it **fails** `Same`, the follower counting a key that pends at holders; with a mark that binds the actor (`bound mark`) it passes. A granter's header marking the stranger while its part grants another: **fails** where holders judge the leave by parts, passes where everyone judges a key actor's leave by headers alone.

**`withheld.py`**: role commits held without their `roles.0` part, with a hostile reader and a hostile server, over five stories of who ended C. Stopping every writer (`untold`) **fails** `Live`; reading the part as absent **fails** `NoGain` (the removed party is boxed at the key made after its removal); ends named in the header, the key frozen only while its commit pends (`named`), **fails** `NoGain` where a reader's junk header names the admin whose grant is held back; freezing also what fails while a held-back part may be why (`undecided`) passes 9,126 showings, and without the freeze **fails** `NoGain`.

**`log_served.py`**: who learns which member of an actor M, as a table of who is shown which fact, with an admin of a thing that grants M a role there, a removed member that kept M as it held it and does the same, a store that tells her all, members that sign nothing, and one that proves itself by signature. The rule (`spec`: a log goes wherever a shared thing reaches its actor; a stamp's evidence goes with its entry, a proof's is held for the connection) passes `Private`, `Quiet`, `Agree`, `NoLate` and `Live`. The granter is shown who signed M's role commits and whom they ended; with the removed member, which of those it knew a later key is boxed for. Each other rule fails: whoever takes a thing up signing a role commit there (`statement`) **fails** `Quiet`; a log with every grant part, a holder of M naming the logs of its roster, a Show of every grant the shower has, a body's evidence open under the kept unit, and a proof's evidence kept under the unit each **fail** `Private`; a stamp judged with no evidence **fails** `Live`, and by the grant shown without the log's ends `NoLate`. Not modelled: the walk, forks, the order things arrive in, a ring.

`fork_above.py` also checks `NoHand`: carrying a key by the ends of its own thing alone hands one side's key of T to the admin that side removed; by the ends of what it is sealed to as well (spec/keys.md §7) it passes every world.

**`HostileRot.tla`**: a hostile writer of actor M under A under G. `Live`, `Heal`, `Work`.

| cfg | setting | result | states |
|---|---|---|---|
| HR_rule, HR_rule4 (by hand: 420 s at 6 workers) | 3 and 4 records | pass | 198,403; 8,210,766 |
| HRC_all | a writer rotates only when it opens no current key | **fails** `Live` | |

Argued, not modelled: a basis naming what does not exist (the record never arrives); a basis leaving a removal out (Due 1: one honest rotation); a box made to lead back (it names a superseded key: Due 2, one honest rotation of M); a reader of M (it signs nothing that counts; it answers challenges for M until M rotates).

## What no model covers
- **Forks**: a ring of three removals; a store taking a delete only where its path holds on every side the stamp's does (spec/sync-store.md §4).
- **Floors, derived keys and freezing**, and a history box checked against an end inside an actor (spec/keys.md §7).
- **Raised then removed**: a party granted sync, raised to read and then removed. A log shows whoever ever held sync and no more for this (spec/sync-judgement.md §2 The log); `ActorRemovals` has no raise.
- **Actors inside actors at an open**: `RosterServed` has one thing, `OpenKem` one actor.
- **A follower judging through a chain of logs**: `log_counts.py` has one actor and a simplified walk.
- **Several writers awake**: each rotates once per cause, so the work is times the nodes awake.

**`nested_fork.py`**: a fork inside an actor N that nobody used, N in M, M read by T, seen by a writer of T that follows M; every order of what it is brought, and a source that holds back. Whom M's keys are boxed for hidden from followers (`hidden`) **fails** `Rest`: T stays sealed to both sides' keys. A writer of M naming N once it knows (`named`) passes at three rotations of T; showing N's grant, which names its boxes, where they divide the keys (`divides`, spec/sync-judgement.md §2 Logs) passes at two and writes nothing. Sides are fixed and there is one follower.

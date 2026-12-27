# Key models (TLA+ and Python)
> Summary: Models of one read key per thing, rosters in the clear (spec/keys.md, spec/sync-opens.md, spec/sync-store.md): what each is for, its settings, results and controls, and what no model covers.

A model goes once the design it checks is built and default tests carry its controls (notes/principles.md, Model before building). Each module's header says what is modelled. Distinct states; "by hand" configs are not in `run.sh`'s list. A pass is "no failure this small". `python3 <file>` runs the Python ones.

| model | run | question |
|---|---|---|
| `KeyRot.tla` | `../run.sh keyrot` | who opens a current key once nothing is due, through actors, concurrent keys and rings of readers |
| `HostileRot.tla` | `../run.sh hostilerot` | what a hostile writer of an actor can force |
| `ForkKeys.tla` | `../run.sh forkkeys` | one read key through a fork |
| `fork_above.py` | | a thing above a forked actor |
| `held_beside.py` | | a basis that may not reach an applied removal |
| `told_of.py` | | whom a writer that has not heard all may seal a key to |
| `RosterServed.tla` | `../run.sh rosterserved` | one roster held in parts, served by what each node holds |
| `StoreStamps.tla` | `../run.sh storestamps` | blind stores around a writer's removal |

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

Not modelled: blind stores, a ring of three removals, default sides, the walk itself (a reading is a set of applied removals).

**`fork_above.py`** (`python3 fork_above.py`): a thing T written through a forked actor M by a member on each side. Counting a key of T by T's ends alone (`own`) **fails** `Bounded` in every world: each side's box is sealed to a key of M that does not count on the other, so each rotates T against the other for as long as the fork stands. The rule (`sealed`, spec/keys.md §1) passes `Bounded`, `NoOpen` and `Rest` with T read by M, two levels up, in a ring of readers, with a record never held, and with a hostile writer adding boxes (at most 2,633 states). A box added later unmaking its key (`anybox`) **fails** `Bounded` where the hostile boxes are sealed to the sides' keys (`cross`): each costs a side a rotation, none under the rule. Where one side closed M (`close`), `sealed` **fails** `Bounded` and the mark (`mark`) passes. Due has all four clauses. Not modelled: the paired rotation, floors.

**`held_beside.py`**: a rotation whose basis may not reach an applied removal. `basis` **fails** `NoReseal`, naming it in the basis **fails** `Counts`, `beside` passes.

`fork_above.py` also checks `NoHand`: carrying a key by the ends of its own thing alone hands one side's key of T to the admin that side removed; by the ends of what it is sealed to as well (spec/keys.md §7) it passes every world.

**`told_of.py`** (about 12 CPU-minutes; `python3 told_of.py RULE WORLD` prints a failure's steps): things that read each other, role commits heard one by one or held back for good, each node acting at once on what it holds. A box is a leak (`Told`) where somebody its writer had something from knew that a removed party opens it. `Prompt`: all done and heard, a reader still waits for a pass. For issues/left-out-actor-sealed-to-an-old-key.md; it goes when that is built.

| rule | leaks (`Told`) in | else |
|---|---|---|
| today | 14 of 19 worlds | |
| `kept`, the one proposed | the four open: `given`, `regrant`, `beside`, `ring3-rotated` | `Prompt` fails under a false name alone |
| ... no rotation due for a key named | the four | readers shut out for good in `ring2-two`, `fork`, `lie` |
| ... parts dropped once a later one boxes the actor | the four | in `ring2`, `ring3`, `closed` too it leaks once a pass ends |
| ... names without what they are sealed to | the four | `Prompt` fails in 6 honest worlds |
| ... read from the commits of current keys alone | the four, `fork`, and five more | |
| ... names told on by each rotation; or read whoever wrote them | the four | removing the liar heals nothing (`lie-removed`) |
| ... names read for every thing | `given`, `regrant`, `beside` | who writes S alone shuts N out of M (`lie-other`) |
| ... read on the node's own side of a fork | the four, `fork` | |
| ... a closed actor's keys not named | the four | a key to a closed actor in `closed` |
| `told`: told on, for every thing, whoever wrote them | `given`, `regrant`, `beside` | `lie-removed` not healed; readers shut out in `fork` |
| the commits on every reading actor named | `given`, `regrant`, `fork` | the first case leaks once a pass ends without the remover |
| only an actor's keys made after the one boxed | `ring2-older`, `below`, `beside` | readers shut out for good in 14 worlds |

Every rule passes `Bounded`. Every world is played to its end but `fork`, cut at 31,000 states (`kept` once by hand at 500,000). What nobody told the boxer (`Any`) no rule keeps out. Not modelled: a node changing sides, floors, derived keys, a former writer of an actor signing its next key.

**`HostileRot.tla`**: a hostile writer of actor M under A under G. `Live`, `Heal`, `Work`.

| cfg | setting | result | states |
|---|---|---|---|
| HR_rule, HR_rule4 (by hand: 420 s at 6 workers) | 3 and 4 records | pass | 198,403; 8,210,766 |
| HRC_all | a writer rotates only when it opens no current key | **fails** `Live` | |

Argued, not modelled: a basis naming what does not exist (the record never arrives); a basis leaving a removal out (Due 1: one honest rotation); a box made to lead back (it names a superseded key: Due 2, one honest rotation of M); a reader of M (it signs nothing that counts).

## What no model covers
- **Forks**: a ring of three removals; a store taking a delete only where its path holds on every side the stamp's does (spec/sync-store.md §4).
- **Floors, derived keys and freezing**, and a history box checked against an end inside an actor (spec/keys.md §7).
- **Permissions units at rest**: `RosterServed` has one thing and no actor above it.
- **Several writers awake**: each rotates once per cause, so the work is times the nodes awake.

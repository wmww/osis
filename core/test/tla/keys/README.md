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
| `withheld.py` | | role commits held back, whole or without their `roles.0` part |
| `served.py` | | who is served what an actor reads, by signature and the grants the verifier holds |
| `taken.py` | | which role commits of an actor are taken from whoever knows its tid |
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

**`withheld.py`**: role commits held back, with a hostile reader and a hostile server, over five stories of who ended C. The rule (`spec`: a commit without its `roles.0` part is as one not come, the key of a pending commit is frozen) passes `Live` and `NoGain` in 1,668 showings. Refused: stopping every writer (`untold`) **fails** `Live`; the missing part read as no write (`absent`), a pending commit's key read as one that fails (`thawed`), a key frozen by its own commit alone (`alone`) and a key sealed to one not heard of carried in a history (`unheard`) each **fail** `NoGain`. Its second part, `tips`, is a key no history may carry, sealed to one not heard of. The rule boxes it once to each reading actor with no box there and passes `NoGain` and `Reads`; a key that fell left alone (`lost`) or its record not handed on (`unproved`) **fails** `Reads`, a second box to an actor already boxed (`reseal`) and a key of the other side of a fork boxed (`anyside`) **fail** `NoGain`. It says nothing of a reader through the actor boxed by the unheard key. Its third part, `gone`, is a key whose record went as spent before a fork came, over 14 worlds of when it was made and who says to supersede it, two rotations made apart among them. Resting on all that the keys carrying it rest on (`spec`, spec/keys.md §7) passes `NoGain`; resting on nothing (`nothing`), on the ends of the commits superseding it (`any`) or on those they share (`every`) **fails** it. The rule **fails** `Alone`: issues/keys-after-the-build.md. Not modelled: a raise held back inside an actor a removal's path goes through. No unit names it, so the reading is that of a node that has not heard, and the removal fails there.

**`served.py`**: who is served a thing that actor M reads, over nine stories (a removal, a leave, a timed role, a concurrent rotation, a fork, a role of sync, a new member, an actor inside M) and every part of the two permissions units a verifier may hold. The rule (`sign`) passes `NoWrong`, `NoMore` and `GetsIn`. A challenge to M's keys (`kem`) **fails** `NoWrong` (one that left or ran out still opens the keys) and `GetsIn` (a member that is behind). Signature serves a removed party where the challenge would not in one case: it was removed from N, inside M, and the verifier has M's next key but not N's removal. Whoever holds that removal back can hold the key back with it, and then the challenge serves it too. Refused: the path a peer claims (`word`), a grant that ever stood (`ever`), a peer that hands over no permissions units (`nohand`), and one wanting the thing that names only the unit its own grant is on (`near`, **fails** `Asks`).

**`taken.py`**: which role commits of an actor a node takes from whoever knows its tid, for two nodes that hold it, an honest admin who forgets once told of a removal, a grant that comes after what rests on it, and a stranger. Everything taken (`all`) **fails** `NoJunk`; only what gives (`gives`), and what stopped giving let go (`drops`), **fail** `Converge`: an honest removal made by one removed in turn is refused and forgotten, and nobody has it once that one's removal falls. The rule (`granted`, spec/sync-store.md §3: every hop of its path has a held grant write) passes in 10,878 states. Its second part, `nested`, is which grants count, for taking a commit and for reaching an actor. What could have applied (`could`, spec/validity.md §1.9) passes `Lands`, `NoJunk` and `NoReach`. Refused: reaching by what gives (`gives`: an admin's removal pends for good), the path without the grant a leave lowers (`path`), any held grant whoever wrote it (`every`: a reader names an actor all must sync), each write as it would apply were nothing taken down (`literal`), a self-removal not held to lowering (`raising`). So is a unit logged by what applies (`dropping`): a grant inside an actor that its holder no longer serves leaves an admin's removal pending. That whatever applies could have is checked against the walk's oracle: roles-model `whatever_applies_could_have_plain`.

`fork_above.py` also checks `NoHand`: carrying a key by the ends of its own thing alone hands one side's key of T to the admin that side removed; by the ends of what it is sealed to as well (spec/keys.md §7) it passes every world.

**`HostileRot.tla`**: a hostile writer of actor M under A under G. `Live`, `Heal`, `Work`.

| cfg | setting | result | states |
|---|---|---|---|
| HR_rule, HR_rule4 (by hand: 420 s at 6 workers) | 3 and 4 records | pass | 198,403; 8,210,766 |
| HRC_all | a writer rotates only when it opens no current key | **fails** `Live` | |

Argued, not modelled: a basis naming what does not exist (the record never arrives); a basis leaving a removal out (Due 1: one honest rotation); a box made to lead back (it names a superseded key: Due 2, one honest rotation of M); a reader of M (it signs nothing that counts).

## What no model covers
- **Forks**: a ring of three removals; a store taking a delete only where its path holds on every side the stamp's does (spec/sync-store.md §4).
- **Floors, derived keys and freezing**, and a history box checked against an end inside an actor (spec/keys.md §7).
- **Permissions units at rest**: `RosterServed` has one thing and no actor above it; `served.py` judges one open, not what then syncs.
- **Several writers awake**: each rotates once per cause, so the work is times the nodes awake.

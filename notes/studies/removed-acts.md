# Which acts of a removed actor stand
> Summary: Study, not a design: one rule for the grants and removals a removed admin made (an admin who had an act vouches for it, and it then stands on that admin's word), what it settles, what it costs, the one case it cannot save, and makings of actors, which need a second rule.

An **act** is a grant, a removal or lowering, or the making of an actor. **Modelled** = run in roles-model (`paths/signed.rs`; sizes in Checked). **Read** = from spec or notes. **Argued** = neither.

## The rule
1. **An act stands on someone's word**: its author's, or that of an admin who vouches for it.
2. **A removal vouches for the acts it names.** Any other admin of the thing who had an act before a removal that takes it down vouches for it too, unasked, in a short role commit on that thing.
3. **A vouch is worth what its voucher could have done on the act's own date.** It falls like the voucher's own acts: to a removal of the voucher that does not name both the act and the vouch.
4. **A vouch speaks against removals dated after it and those it names.** It does not speak against an earlier one it does not name: its writer had not heard of it.
5. **Every removal asks after every earlier act of the one it removes**, also where that one was out already.
6. **To remove Carol naming her removal of Bob, but not an act of Bob's that hers names, is to say one never had that act.** It then falls, unless an admin vouches against this removal too.

So the order of two removals decides nothing, and a second word is worth as much as a first.

It is the rule vision has for writes ("writes remaining writers had synced before the timestamp of the revoke"), with admins as the writers of roles. The spec's exception can go, but for the case under What it cannot save.

**Addenda?** The same idea and the same moment of writing, another carrier. An addendum is sealed content judged after the walk. A vouch changes the walk, so it is a role commit, in the open, in the thing's roster and permissions unit, and taken by §1.9 on its voucher's path (admin). It can say nothing for an act that could not itself have applied, so no rule needs a commit that nodes refuse (modelled). One rule can later cover purges too: whoever could have purged may vouch (argued; issues/addenda-gaps.md 1).

## Stories
All modelled as hand worlds, but where marked.
- **Far away** (issues/removal-undoes-grants-on-things-not-synced.md). Alice removes Bob from Org and does not sync D. Carol, an admin through Org who had Bob's acts on D, vouches for them: Dave keeps his role and writes, Mallory stays out.
- **The voucher goes too.** Alice then removes Carol. Erin had seen those acts stand before that, and vouches against both removals.
- **Two removals** (issues/two-removals-of-one-actor-fork.md). Alice and Carol both remove Bob, only Alice having his grant of Dave. If hers is first, her list vouches for it. If Carol's is first, Alice's node vouches once it hears. One reading, no fork, whichever is trusted.
- **A vouch is contested.** Bob removed Mallory, an admin; Alice removes Bob unaware; Carol vouches for Bob's removal. Mallory dates a removal of Carol back. That is Carol against Mallory, and a fork, as vision means it. Today Mallory is simply back in, and nobody is told. This is the case that "nothing can vouch for a role write" rested on (notes/removal.md): the two worlds still cannot be told apart, but a fork is the right answer to them.
- **A voucher who came later.** Erin became an admin after Bob let Dave in. She vouches *from her first day*, a date the vouch states. Dave has his role from then, and what he wrote earlier counts as written on that day.

## What it cannot save
**Only those whose own role rests on an act had it.** Bob lets Dave into D. Only Bob and Dave sync D. Alice removes Bob from Org. Dave falls, with all he wrote.

No rule saves him (proved). World 1 is that story. World 2: Bob, after his removal, makes up "Dave" and dates the grant and Dave's writes back. The commits are the same, and one world needs Dave in and the other out. The premises: anyone may date a commit as they like; no coordinator or trusted clock; whoever holds the same commits judges alike; everything completes offline; a removed admin can bring nobody in. Dropping any one ends the proof. A fork here would let any removed admin blank things at will.

**So a promise weakens: an act that no admin but its author had falls when that author is removed by one who had not received it.** The loss can be undone, by hand, by any admin of the thing. What users would face:
- **An admin who opens D later**, Alice through Org: "Removing Bob undid 3 changes: Dave can write, ... Restore or leave." Restoring is a vouch by hand for acts received only after the removal, never automatic. Dave's writes return as far as some node kept them.
- **Alice, when removing Bob**: "Bob may have shared things you do not sync. Those changes may be undone." Her node cannot say which things.
- **For Tess**: is this enough, or may a plain writer of D (Wendy, who had seen Dave let in) vouch too? Vision's words allow it. Then a writer and a removed admin together can let anyone in, which a writer cannot do alone. I advise admins only.

## Makings need a second rule
A making is vouched for like any act (argued): an admin of M who had it does so, and M was an actor all along. What must be settled apart is what others see where no vouch comes, since M's permissions unit is open only because M is an actor. Not modelled; three ways, none free:

| where no making of M stands | price |
|---|---|
| M goes on holding roles, its unit shut (the spec today: a making that could have applied is enough, spec/permissions.md §1.5) | nobody outside M hears who is removed from it: removed Yan reads and writes on, and honest commits pend for good |
| M goes on, its unit open | Yan, removed from a private M, dates a making back and opens every grant made since |
| **M gives nothing until a making stands** | M's whole team is off everything M had a role on until an admin of M acts |

I advise the third: it fails closed, everyone sees it, and one admin of M ends it by vouching for the making, which gives all back from its own date. M's admins should be asked at once. It needs:
- **M's unit then holds only the makings that could have applied and what judges them** (spec/validity.md §3), so every node sees that they fell. A making dated back opens the roles of its writer and of those who gave them, and none granted since.
- **A role commit through such a thing is taken unjudged once a role commit that could have applied names it** (its basis, or beside it), and applies nowhere while no making stands. Taking it unnamed would let strangers fill a roster, as nobody can check who may act for M.

So no honest removal hangs on what others cannot get. Eve makes her private P an actor, acts on T through it, and the making is cut inside P. Hal's removal of Eve names her act. Nodes without P take that act because he names it, his removal is judged, and Eve is out. Hal's node serves P's making and what cut it.

## What it costs
- **Messages**: one role commit per voucher, thing and removal, only where an act would fall. In random worlds 0.066 per removal. Two admins may both vouch before hearing of each other.
- **Storage**: for good, 32 B for each act and removal named, beside the commit itself (notes/growth.md needs the line). A vouch that no longer matters stays, as role commits do.
- **Lists**: a removal also names the acts that stand by the word of the one it removes, as far as its writer has them, and the earlier removals it vouches against. A list and a vouch each state from when their writer was an admin.
- **Work**: vouches are looked up only for acts that a removal takes down, by an index from act to vouch. A removal of one already out now asks after all their acts: the size of its list.
- **What users see**: between a removal and the first vouch Dave is out. His node, if it hears of the removal first, drops D with what it had not sent (spec/keys.md §12 Lost). An admin away for a week makes that a week. A node should keep its own writes until its user agrees to the loss.
- **A single-use link** redeemed at two nodes out of touch lets both joiners in, where today it is a fork (argued).

## Hardest case
A grant kept back. Bob makes Mallory admin and shows it to nobody but his friend Carol, who removes Bob and names it. Alice has Carol's removal but not the grant, and removes Carol. The grant then comes out.
- **Today it counts, with no fork and no warning** (modelled; issues/a-grant-kept-back-and-named-counts.md).
- Rule 6 closes it: Alice names Carol's removal and not the grant, so the grant falls.
- Its price: what Carol's removals kept on things Alice does not sync falls when Alice removes Carol, like what Carol did there herself, unless an admin there vouches.

A friend who is still an admin can vouch for anything a removed one makes up. It gains only what it could do itself (argued), and goes with it when it is removed and the acts are not named. An honest admin who sees such an act and names it takes it on.

## Rejected
Each with its smallest counterexample, all modelled.

| rule | fails |
|---|---|
| Lists vouch, nobody else (`ListsOnly`) | Alice removes Bob far away; Carol had his acts and cannot say so |
| The voucher's standing is read when it vouches (`AtSigning`) | Bob, removed, dates a grant of Mallory back; Erin, removed too, dates a vouch to when she was admin. Mallory is in |
| A list speaks against any removal, whatever the dates (`AnyDate`; the direction in the two-removals issue) | Alice removes Bob. He gives Erin, who has not heard, a grant dated back. Erin removes him and names it. It counts |
| A removed one's acts stand only on others' words (`Word`) | Bob made Dave admin. Dave cannot remove Bob: nobody vouches for their own role |
| A removal of one already out asks after nothing, as today (`FirstAsks`) | Two removals of Bob, an act that only the first one's writer vouched for: a fork where neither takes the other down |
| A removal of the voucher keeps all that a vouch it names speaks for (`Planted`) | the grant kept back |
| It keeps every vouch for an act it names (`ActNamed`) | A fallen grant of Bob's is named in Erin's removal of Carol; Carol dates a removal of Bob back that names it too, and it counts |
| Rule 6 for any removal that names Carol's, not only hers (found by the search) | Eve removes Alice and names Carol's removal, not Bob's act: the act falls, though Eve's removal has nothing to do with either |
| A vouch from a later day overrides what came between | Dave had left before Erin came; her vouch brings him back |
| A removed one's leave, itself fallen, counts there | Mallory, removed, dates a leave back and blocks the removal of Mallory that Carol vouched for |

## Checked
`cargo test -p roles-model signed` (hand worlds) and `-- --ignored signed_acts_hold` (search). Six people on a team that administers a thing some of them do not sync: random grants, removals, writes and syncing, vouches by the rule, then everyone hears all; after that removed people make up acts, removals, vouches and writes with any dates, and a grant kept back comes out.
- 4,000,000 worlds (12.2 million removals, 810,000 vouches, 1.3 million hostile ends): **two fail**, both because the walk never takes back what it judged (issues/walk-open-readings.md 4).
  - A removed admin dates a leave of their own back, and one removed is in again. Without the leave the world passes.
  - Nobody hostile: a removal takes an act down, then falls itself, and the act stays down. An open fork is shown at nodes trusting nothing.
- **The rule was mended several times on worlds the search found**, twice after a million or more had passed. Each mend is a row above. So take it as not yet broken, not as proved: a check of the final rules by proof or by every small world is owed before building.
- No open fork where every removal stands whichever is trusted; every act that somebody who is an admin to the end had before each removal it falls to stands, or was replaced; what removed people make up moves nothing at a node trusting the removals it held first; leaving out what nodes may refuse changes nothing.
- The same checks fail under today's rules (12 forks, 307 lost acts and 148 changed readings in 20,000 worlds) and under each of `FirstAsks`, `ListsOnly`, `Planted` and `AtSigning`. `AnyDate`, `Word` and the leave fail by hand worlds or by a found world, not by a property.
- **A hole of the walk itself**, today's too and in osis-perm: two removed admins take out one who is not, and no fork is shown (issues/walk-open-readings.md 4, with a hand world). The search counts worlds where a removal stands whose writer held nothing apart, about one in a million. The rule neither causes nor cures it, so "a removed admin cannot backdate a removal into effect" is true of neither until that is settled.

**Not checked**: may-grant grants, timed grants, lowerings to write, and keys of a thing, all under vouches; actors above actors; who picks which side of a fork where vouches are contested; purges; makings. Nodes held everything at the end: the hostile end is judged at one full view. Every admin was honest while the honest part ran, but for naming the grant kept back.

## If roles were private to a thing's members
- **Stays as it is**: vouching on D. Vouchers and readers are D's own.
- **Needs others to see who granted whom**: judging a voucher who acts through Org. D's readers must see that Carol was an admin of Org on the act's date and which removals inside Org name what. So must anyone checking a list as a vouch for acts on another thing.
- **What could stand in**: Org tells outsiders only "this key speaks for Org from here to there", and which of its acts stand after. Then a removal in Org vouches for nothing on D, and admins of D always do it there. Two admins at odds inside Org would reach outsiders as two such statements, and still be a fork.
- **Goes away**: the second rule for makings, since a making would open nothing (guessed).

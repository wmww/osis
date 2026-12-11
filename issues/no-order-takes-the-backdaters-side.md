# A node with no order between two lowerings takes the backdater's side
> Summary: A node that first holds both lowerings of a fight together records no side and reads by the plain walk, the backdater's: it writes there and seals new keys to the removed party. Direction (Tess): such a node takes no side until its user chooses and writes nothing in the fight's reach; either it shows what every side agrees on, or the reach does not read (both modelled, `ForkUndecided`). A fight ending when a party is removed on every side is modelled too (`ForkEnd`): well defined, with two gaps. Needs a vision update.
> Priority: normal
> Tags: engine, perm, keys, security, api

spec/validity.md §5.2 No order, no side; notes/disputes.md (Detection and sides). Model: core/test/tla/forks/README.md (A node with no side).

## The direction
It applies only where "no order, no side" applies today; a node's own lowerings, held first and a chosen side stay as they are.
1. The dispute stays told with no side.
2. Every fork lowering (spec/validity.md §5.4) of such a dispute is defeated, so every key and content part naming either side waits by the existing exclusion rule. The walk is unchanged: applying neither lowering would leave nobody removed and the node writing under the epochs from before the fight, which both parties read.
3. A node makes no `keys.0` or `secrets.0` part it would itself exclude. Paths are already covered: "may rotate" counts a grant at most at its seal cap and a keys-only role commit states a path over the capped grants (spec/keys.md §2 Who rotates), so with every fork lowering defeated the node rotates nothing through a grant made on either side since the fight; the rule left is for what its own parts name. Without this each rotation the node makes records the forked holder left out with the walk's lowering as cause, excludes itself, stays due and is made again (`U_free` fails `Quiet`); Withdraws (spec/keys.md §13) adds to it.
4. Choosing R also decides every lowering that cannot stand beside R (§5.2): else a chosen R that cannot stand beside a lowering of another dispute with no side is defeated though chosen. Reasoned, not modelled.
5. It shows only content valid on every side of its disputes with no side that names no fork lowering: one walk per side, which stores already compute (`side_walks`). The walk alone would show the backdater's side's roles and that side's writes under shared epochs.

No new kind of blocked: the epoch from before the fight does not cover the departure the walk knows, any epoch that would cover it names a fork lowering and is excluded here, and the other side's keysets are not held, so the node writes, seals, re-seals, rotates and adds history to nothing that boxes the forked holder. Its reach is what names a fork lowering, and the epochs blocked through the forked holder. Certificates still go out under shared sync epochs. `U_rule` and `U_ign` pass `NoLeak`, `UNoBox`, `UNoWrite`, `Quiet`, `LiveW`, `Kept` and `Readable`; `U_probe` shows the node writing again once it chooses.

## Alternative: the thing does not read
Tess: instead of showing what every side agrees on, an undecided node fails every read of the thing (a distinct reason, so an app can offer the choice) and treats it as kept unread (as a store does: no side, judges by every side, writes nothing). A thing read through it fails alike. The API gains no read-only disputed state, only a read failure and the existing dispute choice. Cost: a removed admin can blank a thing and its reach at new and long-offline nodes until their users choose.

Findings (`ForkUndecided`, `URot="unread"`: core/test/tla/forks/README.md):
- Modelled: it holds. `U_unread` (both sides grant) passes `NoLeak`, `NoTake`, `UNoBox`, `UNoWrite`, `UUnread` (no write on a thing in the reach), `Quiet`, `LiveW`, `Kept` and `Readable` (6,125,004 states); `U_unread_probe` shows the node writing once its user chooses. Not finished: `U_unread_bw` (Bob writing too: stopped at 18.5M states, no violation; `U_rule_bw` was never run either), Carol learning late.
- Rules (read): it deletes rules 2, 3 and 5 (no special reading with every fork lowering defeated, no own-parts rule, no every-side display); rules 1 and 4 stay. Nothing of the direction is built, so no code goes; what it adds is a reach, a read failure, and "kept unread" as a local mode where today it is a fact of the secrets held (in the node closure by a sync secret only, `Closure::kept`, spec/sync-set.md §2): a node holding read secrets of a thing in the reach syncs and judges it as a store does and reads nothing of it.
- The reach, most simply (read): the disputed thing and every thing it holds a role on, closed under that (so every thing whose epochs box it, directly or through holders). "Things the node reads through it" is too narrow: a node holding Y by its own grant would keep acting on Y by the walk's side and box the forked holder there, the leak this issue is about. The reach is dynamic: a grant to the disputed thing arriving puts its thing in (in the model, Y from the grant on).
- Breaks or costs (read, guessed): every thing the disputed account holds a role on blanks at every undecided node, the node's own user's things included; a node that is a thing's only admin on hand stops its upkeep there until its user chooses (others rotate as ever); stores lose nothing (the node serves every side, as a store). Readable once chosen is modelled only as the probe and `Readable` after a choice; that the node kept its own boxes while unread is assumed (stores keep `secrets.0` parts).

## A fight ends when a party is removed on every side
Tess: an admin standing on every side, or a party of the fight itself, can end a fight for every node through an existing action: when one party of a fight is removed on every side, its lowering is defeated everywhere, every node reads as the other side, local choices on it drop, undecided nodes decide. No wire or API change; a fight nobody ends stays.

Findings (`ForkEnd`, and `ForkUndecided` with `EndW`):
- Modelled: well defined and order independent for a held set. Ending a fight only drops sides, so "removed on every side" only grows: ended fights are a least fixpoint, whatever order they are ended in (`FE_all`: `Mono`). Nested fights end together: B removing itself ends both the fight it is in and the one its earlier removal of C made (`FE_probe`). Nothing ends without a removal beyond the fights' own (`Today`).
- Modelled, a gap: both parties of a fight can be removed on every side (C removes A and B, or one removes itself and C the other): two winners (`FE_one` fails `One`). The rule must say what then: apply neither lowering (both sides' named parts excluded everywhere), or the fight stays.
- Modelled, a gap: an end is not final as lowerings arrive. C (on every side) removes B and ends the fight; B then backdates a removal of C before it, a new fight that puts C's removal on one side only, and the first fight reopens (`FE_stays` fails `Stays`). An end by another admin lasts only where the loser cannot lower the ender (its role does not rest on the loser); a self-removal lasts (`FE_stays_final` passes). So readings may flip back after an end, as they flip at any new fight.
- Modelled: no gain. With the fight ended for z after only Bob (p) granted X, Q, now a member everywhere, reads nothing by that grant (`U_end_gain`; `U_end_gain_reseal` fails `NoGain` as a control). Readable and LiveW hold after an end with Bob granting (`U_end_p_read`, `U_end_z_read`); the full invariant set with both sides granting is unfinished (`U_end_p`: stopped at 28.8M states, no violation).
- Rules (read): adds one judgement over the walk's output (ended fights: a fixpoint over the trust assignments of the live fights, which stores already enumerate) and makes an ended fight's loser defeated at every node whatever its trust set; choices and the undecided state on it go. Removes nothing existing; with "the thing does not read" it ends the blanking without a user's choice. Stores: an ended fight adds no side; the loser's side's entries are taken by no side, so any party may delete them.
- Cost (read): the losing side's writes since the fight, under epochs naming its lowering, are excluded at every node, their writers' included.

## What it does not do
It does not let "No gain by a fight" go (notes/forks-principle.md, Roles and keys, It stays). It closes another leak: nodes with no order sealing new keys and writes to the removed party (`U_reseal`).

## Costs
- The reach stops taking writes at such a node until its user chooses; for a fight on a thing many others run their roles through, that is all of them.
- A node with nobody to ask stays so. A node keeping the thing unread has no side and is not affected.
- A removed admin can stop new and long-offline nodes writing the thing, never take it.
- "No rule waits for a dispute to settle" (notes/principles.md, Forks are permanent) holds between nodes; a node may wait for its own user.
- The API and apps gain a state: a thing disputed here and not writable.

## Before building
One model with issues/store-sides-found.md; nested and several fights under rule 4; rule 5's reading. Epoch intake at a node with every fork lowering defeated: modelled in `ForkIntake` (reader `Du`), neither stuck nor taking in Q's epochs, as built or judged by the rotation commit alone.

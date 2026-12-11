# A node with no order between two lowerings takes the backdater's side
> Summary: A node that first holds both lowerings of a fight together records no side and reads by the plain walk, the backdater's: it writes there and seals new keys to the removed party. Direction (Tess): such a node takes no side until its user chooses, writes nothing in the fight's reach, and shows only what every side agrees on. Modelled (`ForkUndecided`); three rule changes; needs a vision update.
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

## Alternative to model: the thing does not read
Tess: instead of showing what every side agrees on, an undecided node fails every read of the thing (a distinct reason, so an app can offer the choice) and treats it as kept unread (as a store does: no side, judges by every side, writes nothing). A thing read through it (a role via the disputed thing) fails alike. Would delete rule 5 and fold rules 2-3 into "kept unread writes nothing"; the API gains no read-only disputed state, only a read failure and the existing dispute choice. Cost: a removed admin can blank a thing and its reach at new and long-offline nodes until their users choose. Model it against the direction above before building either.

## To model with it: a fight ends when a party is removed on every side
Tess: an admin standing on every side, or a party of the fight itself, can end a fight for every node through an existing action. Rule: when one party of a fight is removed on every side (another admin's removal, or the party removing itself), the fight ends: that party's lowering is defeated everywhere, every node reads as the other side, local choices on it drop, undecided nodes decide. No wire or API change. Forks stay tolerated indefinitely: a fight nobody ends stays. Model: nested and overlapping fights, "No gain by a fight", stores' sides.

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

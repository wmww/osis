# A node with no order between two lowerings takes the backdater's side
> Summary: A node that first holds both lowerings of a fork together records no side and reads by the plain walk, the backdater's. Direction: vision/forks.md's pending state: such a node holds the forked thing, and every thing it holds a role on (closed under that), as a blind store does (no side, every operation judged by every side, nothing written), and reads and writes of them fail, until its user chooses or the fork ends. Modelled (`ForkUndecided` `U_unread`); not built.
> Priority: normal
> Tags: engine, perm, keys, security, api

spec/validity.md §5.2 No order, no side; notes/forks.md (Detection and sides). Model: core/test/tla/forks/README.md (A node with no side).

Reproducer: osis `it` `promises::a_node_holding_both_lowerings_at_once_holds_the_thing_pending` (ignored on this issue): a node away during the fork reads the thing after both lowerings arrive together (promises.rs, "a pending thing's read fails").

## The direction
It applies only where "no order, no side" applies today; a node's own lowerings, held first and a chosen side stay as they are.
1. The fork stays told with no side, and the node holds its **reach** pending: the forked thing and every thing it holds a role on, closed under that (so every thing whose epochs box it, directly or through holders). The reach grows as a grant to a thing in it arrives.
2. A pending thing is judged as one kept in a blind store (spec/validity.md §5.2 Sides of its forks; spec/sync-store.md §3 Readings): no side, every operation judged by every side, nothing written. A node holding read secrets of it keeps them and reads nothing by them. "Kept in a blind store" becomes a local mode as well as a fact of the secrets held (`Closure::kept`, spec/sync-set.md §2).
3. Every read or write of a pending thing, or of a thing read through one, fails with a reason of its own, so an app can offer the choice (`choose_side`). The API gains that failure and nothing else.
4. Choosing R also decides every lowering that cannot stand beside R (§5.2): else a chosen R that cannot stand beside a lowering of another pending fork is defeated though chosen. Reasoned, not modelled.
5. The pending state ends when the user chooses, or when the fork ends (issues/fork-ends-when-a-party-is-removed-everywhere.md).

The reach is no narrower than this: "things the node reads through the forked thing" lets a node holding Y by its own grant act on Y by the walk's side and box the forked holder there, the leak this issue is about.

## Findings
- Modelled (`ForkUndecided`, `URot="unread"`): `U_unread` (both sides grant) passes `NoLeak`, `NoTake`, `UNoBox`, `UNoWrite`, `UUnread` (no write on a thing in the reach), `Quiet`, `LiveW`, `Kept` and `Readable`; `U_unread_probe` shows the node writing once its user chooses. Unfinished: `U_unread_bw` (Bob writing too), a node learning of the fork late.
- Epoch intake at a pending node, with every fork lowering defeated: `ForkIntake` reader `Du`, neither stuck nor taking in the removed party's epochs.
- Assumed: the node keeps its own boxes while pending (stores keep `secrets.0` parts). Readable once chosen is modelled only as the probe and `Readable` after a choice.

## Costs
- A removed admin can blank a thing and its reach at new and long-offline nodes until their users choose; it never takes it. For a fork on an account, every thing the account holds a role on blanks, the node's own user's included.
- A node that is a thing's only admin on hand stops its upkeep there until its user chooses; others rotate as ever. A node with nobody to ask stays pending.
- Stores lose nothing: a node keeping a thing in a blind store has no side already.
- "No rule waits for a fork to settle" (notes/principles.md, Forks are permanent) holds between nodes; a node waits for its own user.

## What it does not do
It does not let "No gain by a fork" go (notes/forks-principle.md, Roles and keys, It stays). It closes another leak: a node with no order sealing new keys and writes to the removed party (`U_reseal`).

## Rejected: showing what every side agrees on
A pending node that reads on, showing only content valid on every side and writing under the epochs from before the fork (`URot="own"`: `U_rule`, `U_ign` pass). It needs three rules of its own: every fork lowering defeated, no `keys.0` or `secrets.0` part the node itself excludes (without it the node rotates for good, `U_free` fails `Quiet`), and a reading over every side for display. The pending state needs none of them.

## Before building
One model with issues/store-sides-found.md (both change what an epoch's side means at a node, and both judge per side); nested and several forks under rule 4.

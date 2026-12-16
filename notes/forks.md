# Forks
> Summary: Why a fork between equal admins is settled by each node for itself, and how: the ground rules, default sides, judging several sides together, the pending state, keys and content on a side, blind stores, an end for everyone (not built), the alternatives weighed, what was measured.

The rules: spec/validity.md §5. Code: engine `sides.rs`, osis-perm's walk.

**Principle: a side is an ordinary view.** A node runs the ordinary rules over what it holds plus its **trust set**, its own choices of which removals to believe. Its state follows from both. Forks are permanent, and no rule waits for one to settle.

## Ground rules
- No authority above the admins, nothing hidden, nothing a user may want to change fixed into a thing. The mint admin is history and has no power once removed.
- A node reading a forked thing is on a side or holds it **pending**. Its side comes from what it alone knows: its own act, or what it held first. Failing those it waits for its user. Only there do nodes stop agreeing. A user can switch back and forth, slowly if need be.
- **One side per party**: a party's writes go to its side. None is kept on both because its writer holds roles on both.
- Default sides take the simplest rule that finds the honest party where the node can tell.
- "Contained" is about the code, not the damage: a fork may do wide harm, but its handling must not spread. Fix the design rather than an odd case.
- **Not prevented**: a hostile party acting with a node's own keys; a wrong default sealing keys to a hostile party; a current admin Q that Y left in place quietly undoing Y's removal of Q's friend (Y should have removed Q too); a removed node erasing and having to fetch again if that turns around; role history growing; a removed admin raising a warning.
- A fork decided by a write that applies nowhere in the end (notes/reference-models.md, paths 34 to 36, 38) is shown only where a node's trust changes the reading. Otherwise there are no sides to choose. Nodes holding the same writes still agree.

## The coherence rule
No rule names the other side or asks whether a fork is open, except in three places:
1. **The walk** (osis-perm) takes the trust set and finds forks.
2. **The trust store and the API** (engine `sides.rs`): defaults, choices, notifications.
3. **Blind stores** read once per side (below): whose role a peer has, which keys count, what a stamp or delete may do.

`tools/policy.py` (`fork_types`) refuses fork queries elsewhere. A new corner case changes this list or the design. It is never a check where the case appeared.

## The walk
- **Candidates** for a fork are explicit lowerings only. A self-removal or a may-grant grant has no list, so an honest leave would look like a fork. Honest histories raise none (roles-model `paths`, property `fork`).
- **A trusted removal's seeds** are the removed party's unlisted writes it takes out before the walk. Voiding every failing one at once let a removed party's void write drag an honest removal down, unshown (control `-void-together`).
- **Seeds stop at the removal**, so a choice does not reject its author for good: what it writes after a third admin grants it again counts. Seeding all its writes whenever dated lost those, and raised more forks.

## Detection and sides
- **A default** per fork (removal R, the actor it removes), in this order:
  - **Its own**: a removal the node made, it trusts. Where a write that R takes out is its own, it takes the removed actor's side.
  - **Held first**: the side whose write it held before the other came. A removal that cannot stand beside one it already trusts is not taken.
  - **No order**: the fork is told once, and the node is pending. A later write may still decide.
- **One batch is one moment.** What one sync input brings counts as first held together, though the walk takes it in steps. Own writes wait for its end, else one would be written on a reading the batch never stood on.
- **A recorded side is an answer, not a derived fact**, so T, T', T reads as T. A choice is one transaction that judges everything again, and nothing is fetched for it but what newly counts and is missing. It goes when R is forgotten.
- **Told again**: a recorded side that decides nothing now is kept silent, and told once it does.
- **What is kept**: every role commit is held whole, but logged on only if some pass of a walk the node reads applies it, or it is the removal of a recorded fork. So a flood from the losing side spreads no further.
- **The list** shows open forks and every recorded side whose removal is still held, up to a limit, and counts the rest.

What follows:
- A removal counts as arrived when it is taken in, not when it is first seen. So a hostile admin X can pick a third node's side: X rewrites its own grant, gives that only to Y, and Y's removal waits elsewhere until X lets the write go. Counting from first sight would give the side to whoever plants a removal.
- A node gets "its own" only from its own writes. Another node of the account that got the backdated removal first takes that side until its user switches.
- Pairing passes on no trust, and nothing follows another node's choice.
- Nodes that got the backdated removal first stay with it. A new or long-offline node has no order to go by.
- In a prototype, backdating late lost at every honest node, backdating at once lost at 86 to 89%. A removed admin who acts first wins.

**Hole.** Y removes X and lists X's grant of Q. Q then removes Y, dated earlier. Y's removal is void, X is back, and nobody is warned. Y can remove Q too, which raises a fork. Widening detection to this cost 10 to 12% false alarms, against about 0.1%.

## Judging sides together
**A trusted side is never judged against the rest of the trust set left standing.** Two removals that take out the same write, or that each suffice alone, hide each other: judged one at a time, each changes nothing. So whatever asks what a side changes drops every side that may do the same with it.
- **Telling**: a side is told once it decides with all such sides dropped. Also once choosing the removed party's counter-removal would change the reading: dropping alone misses that where a third write voids the counter-removal anyway. Telling one may make another decide, so it repeats.
- roles-model checks this as `walk side`, with controls `-sides-rest`, `-sides-alone`.

## Pending and ending
- **Pending** covers the forked thing and all that it holds roles on. It is kept as in a blind store: it syncs, its keys stay, it can be neither read nor written, and the node does no upkeep on it.
  - It is that wide on purpose. Counting only what the node reads through the forked thing lets a node with its own grant on Y act on Y by one side, and box the forked actor there.
  - Rejected: showing what every side agrees on. It needed three rules of its own.
  - The price: a removed admin can blank a thing and what it holds roles on, at new and long-offline nodes, until their users choose. It never takes it. For a fork on an account that is everything the account reaches. A node with nobody to ask stays pending.
- **An end for everyone**, once a party is removed on every side, is not built: issues/fork-ends-when-a-party-is-removed-everywhere.md.

## Keys and content on a side
- **Keys follow the reading**: a key resting on a removal this side does not apply counts for nothing here (spec/keys.md §1), for the forked thing and for all that reads through it. Each side makes its own, boxed to its own actors, so no write made on a side is read by the party that side removed. `ForkKeys` and `fork_above.py` fail where a key counts wherever its writer does: the sides rotate against each other without end.
- **Content follows its author's path**, whatever side made its key. A writer both sides know reads and writes on both. A part a node could open only by the other side's keys waits (spec/keys.md §10 Another side's), so switching back and forth never hands one side's writes to the other.
- **What was made before the fork** is shared. Once a fork is over, the winner's keys carry the loser's, and what was written there is read.
- Nothing below the walk feeds back into it. Letting a defeated lowering's keys decide which grants count has cases with no answer.

## Blind stores
A node keeping a thing in a blind store has no side: it reads nothing, and acts only for others, who each have theirs. So it reads the roster once per side that gives it a role, and asks whether any reading allows an act (a delete: every reading in which the stamp stands, and one at least). Each reading is judged whole: a role put together from a path on one side and a grant on the other is nobody's.
- **It may not take a side.** Sides differ in what is valid before anything signed says so. A store with no order to go by takes the side of whoever dated lowest, the removed admin.
- **It may not ask for what all sides allow.** Then no removal would take effect while a fork stands, which a removed admin starts at will.
- The price: a writer on one side cannot delete there what one on the other stamped, so a purge may wait for the fork. And a removed admin can make more sides than a store tries (issues/store-sides-found.md).

## Scan bound
No simple filter finds which removals can make a fork. Skipping one that the walk already dropped hid a fork, and so did skipping one whose seeds the settled walk never applied (100,000 histories each). So each candidate is tried, at the cost of its component, and the list is limited (issues/resource-limits.md, issues/walk-open-readings.md).

## Coming back after erasing
Designed, not built. A node removed under its default side erases like any removed node. If that turns around it syncs again, and what nobody kept is lost. A node that wrote its own removal keeps its data, as it is on its own side. The one rule: a removal whose list drops another's removal of G reaches G as a grant does, by G being told or by what G still syncs.

## Testing
- Same held data and same trust set read the same.
- With no fork held, results equal the walk with no trust, and honest runs raise none.
- After a choice a node reads like one opened afresh with those choices, once what is missing has come.
- Things the fork does not reach read the same on both sides and still sync.

## Why no top authority
A removed holder can sign two conflicting writes and controls all that is in them: dates, hashes, lists. A rule reading only signed data has three outcomes: the removed holder picks the winner, nobody wins, or someone else's signature decides. Age cannot limit it without breaking "state follows from what is held".

An irremovable top admin fixed in the record would settle it, and was the first design. Its other jobs (naming the tid, inheritance, derived keys) need only a record and an ordinary mint admin (notes/mint-admins.md).

Weighed:
- **A. The earliest date wins**: a removed admin can take the thing back.
- **B. A mutual removal removes both**: one hostile admin can wipe out all of an account's.
- **C. A top role above admin that can be handed on**: two hand-offs at once make two, and an account's nodes lose power over its things.
- **D. A majority of the other admins**: is B below three admins.
- **E. An optional witness** that orders role changes: the only real prevention, and a trusted party unless one opts in.
- **F. Admins only, and each user settles it**: the design. Users who choose differently split one thing until someone switches.

Ranking admins does not avoid forks either (notes/rank-design.md).

## Measured
On an earlier walk, about 25 million histories, no failure: no trust reads as the plain walk, the same trust reads alike in any order, a choice changes nothing outside its thing's reach. The walk with stated paths is checked by `paths` (notes/reference-models.md).
- Settling which trusted writes are void took at most 2 rounds. Rejected: judging "void" again each round (loops in 1.6% of histories); removing void writes one at a time (depends on order).
- A lone removed admin makes one fork per pair of parties, however many writes it signs. k admins all removing each other make at most k(k-1)/2. A choice can reveal or hide others, in about 1% of histories with a fork.
- Forks in 2 million histories each: one remover, 0 online and 1 offline; anyone removes anyone, 16 online and 0.23% offline; several things, 0.5%. At most 4 in one history.

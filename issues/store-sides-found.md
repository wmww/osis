# Store sides are enumerated, not found
> Summary: A node keeping a thing unread tries every assignment of trust over the fights reaching it up to `SIDES_MAX`, so an honest side trusting seven or more of them goes unserved. The alternative, rotations stating their side, is modelled (`ForkSides`) and does not remove the cliff; the recommendation is to keep enumeration.
> Priority: normal
> Tags: engine, sync, keys, tess-call

notes/store-sides-design.md (`SIDES_MAX`). Model: core/test/tla/forks/README.md (Which sides a store serves), `../run.sh forksides`, two fights, four sides.

## The choice for Tess
**A. Enumerate (today).** The store tries every trust assignment over the fights reaching the thing, fewest trusted first, up to 64.
- Cliff: at seven or more fights reaching one thing, the sides trusting most of them go unserved (`FX_enum_cliff`, at two fights and a bound of three). It hurts the side of an admin that made its own lowerings, and the removed admin picks when: each backdated lowering it signs adds a fight. That side's readers find the store refusing their stamps and head.
- Privacy: nothing new on the wire.
- A side with no rotator: served, since every side is tried.
- Bound: 64 walks and trials per change of the thing's grants.

**B. Rotations state their side.** A rotation states its rotator's trust set over the fights reaching the thing; the store tries the sides its held epochs state.
- Cliff: cost follows the sides in use, not the fights. But a party stating many sides must be bounded (`FX_stated_flood`). Counting each author's newest statement alone bounds it by the rotators (`FX_stated_bound`), and the removed admin can grant its own side as many rotators as it likes, so a cap is still needed and past it the same cliff returns, more cheaply reached than by signing lowerings.
- Privacy: each rotation shows its rotator's choice on every dispute reaching the thing, to every sync holder of the thing, stores included, and that covers disputes on things above it they may hold no role on. Today a rotation shows only the side of the lowerings it names.
- A side with no rotator (readers only, or rotators offline) is unserved at stores once the other sides rotate (`FX_stated_norot`).
- A duty: a node whose shared epoch another side's rotation supersedes rotates once to state its own side, one rotation per side per such rotation, and its side is unserved until then (`FX_stated_noduty`).

**Recommendation: keep A.** B does not remove the cliff, it moves it to the count of rotators, which the same attacker controls more cheaply. It also adds a privacy cost, a duty, and two cases where an honest side goes unserved. A's cliff stays stated in notes/forks-principle.md (What leaks or stays open).

# Data that lives while its keepers are connected
> Summary: Parked by Tess. What ephemeral should mean: today's split, or Tess's model in which a thing names keeper accounts and a node holds it only while connected to one of them. The design, what a model of it showed, and the open questions.
> Priority: low
> Tags: sync, ephemeral, engine, transport, spec, tess-call

## Question for Tess
Together with issues/ephemeral-signals.md; vision marks durable versus ephemeral as a TODO.
1. **Keep `+` per aspect and drop relay-only signals**: a `+~` fire is held in memory like a value. Nothing is fire and forget, so a ring or a ping needs a short time to live.
2. **The keeper model** below, replacing `+`, keep-alive and superseded parts.
3. **Today's split.**

## The keeper model
A thing may name keeper accounts, by default its creator's, fixed as a class when it is made. A node holds the thing, in memory, only while it is connected, directly or through others, to a node of a keeper. A keeper leaving drops the data at once, with no periodic writes; one returning sends it again by ordinary sync. Naming others as keepers grants them nothing.

**Principle**: a strong reference into such a thing counts only while a keeper is connected. All else is the ordinary closure and release.
- Ephemeral state of a durable thing lives on a separate thing, held by a reference from it. The app keeps those bounded by overwriting (a map from account to its cursor thing).
- Each node learns which accounts are reachable by routes told between neighbours. Each neighbour is told the best route that avoids it, and a route through the receiver is ignored, so a loop keeps nobody alive.
- It would remove `KeepAlive`, superseded expiring writes and their memory code, and `+` as a marker.

**The model** (`git show a3678cccca:core/test/held-model/README.md`): one table sent to every neighbour drops copies it should keep, hence a route per neighbour. A connect at a node with n peers sends about n² route entries. A node keeping the thing in a blind store cannot judge keepers.

**Open under it**
1. Blind stores: never take such entries, so two readers meeting only there share none (lean); name keepers by tokens, which tells the store which entries share an author; or keep copies until restart, so that departed data comes back.
2. Everyone in a connected network learns which accounts are online there. Routes per unit would close that, at a cost per shared unit.
3. The n² at a hub.
4. A dishonest node can keep a departed keeper's data alive everywhere it reaches.

Promises that would weaken: such data shows at some nodes and not others while they disagree on who is connected, and is lost when nobody holds it.

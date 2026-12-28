# Data that lives while its keepers are connected
> Summary: Parked by Tess. What ephemeral should mean: today's split, or Tess's model in which a thing names keeper accounts and a node holds it only while connected to one of them. The design, what a model of it showed, and the open questions.
> Priority: low
> Tags: sync, ephemeral, engine, transport, spec, tess-call

**For Tess**, together with issues/ephemeral-signals.md (vision marks durable versus ephemeral as a TODO): (1) keep `+` per aspect and drop relay-only signals; (2) the keeper model below, replacing `+`, keep-alive and superseded parts; or (3) today's split.

## The keeper model
A thing may name keeper accounts, by default its creator's, fixed when it is made. A node holds the thing, in memory, only while it is connected, directly or through others, to a node of a keeper. A keeper leaving drops the data at once, with no periodic writes; one returning sends it again by ordinary sync. Naming others as keepers grants them nothing.

**Principle**: a strong reference into such a thing counts only while a keeper is connected. All else is the ordinary closure and release. Ephemeral state of a durable thing lives on a separate thing it references, which apps keep bounded by overwriting. Each node learns which accounts are reachable by routes told between neighbours: each is told the best route that avoids it, so a loop keeps nobody alive.

**The model** (`git show a3678cccca:core/test/held-model/README.md`): one table sent to every neighbour drops copies it should keep, hence a route per neighbour, and about n² route entries for a connect at a node with n peers.

**Open**
1. A blind store cannot judge keepers: never take such entries (lean), name keepers by tokens (which tells it which entries share an author), or keep copies until restart, so that departed data comes back.
2. Everyone in a connected network learns which accounts are online there. Routes per unit would close that, at a cost per shared unit.
3. A dishonest node can keep a departed keeper's data alive everywhere it reaches.
4. Promises that weaken: such data shows at some nodes and not others while they disagree on who is connected, and is lost when nobody holds it.

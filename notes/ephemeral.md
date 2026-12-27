# Ephemeral data
> Summary: Ephemeral data (`+` aspects): durable rules, held in memory; what follows from memory, the two sessions, caps, expiry, values that live while their author is there, superseded writes, rejected lifetimes.

## Principle
Ephemeral data has the same rules as durable data, just held in memory (spec/sync-compaction.md §2). It is shared with others and never stored. Every node holding it keeps it, it merges on reconnect, a joiner gets it from any of them, and a restart loses it at that node.
- It is cheap and disposable. It does not promise never to touch a disk.
- What ephemeral should mean is parked with Tess (issues/connection-lived-data.md, issues/ephemeral-signals.md).

## Model
- The key's markers decide: `+` ephemeral, `~` a signal. `+~` reaches only nodes connected now. What a late joiner should see is an ephemeral value.
- **New things are durable.** A draft held in memory until its first durable write was rejected: nothing needs it, and it splits membership in two.
- **Roles** are those the durable write would need: a reader cannot write ephemeral data.
- A `Write` is one commit, so durable and ephemeral writes do not mix in one.

## What follows from memory
- **Spent commits are forgotten whole**, header too, so memory follows live state. A forgotten one arriving again applies and goes again.
- **Own bodies under own covers**: each author keeps its own bodies until its own snapshot covers them. A fallen snapshot leaves no record of what it covered, so its author is who can bring a write back.
- Every ephemeral delta may be purged by any writer, since any writer compacts.
- Presence is learned again per connection (issues/many-units-cost.md).

## Local engine
- **Two sessions per open**: expiring writes use a second one. Under the first, forgetting an expired commit would leave a gap no snapshot passes. A write of both kinds is in commit form, which has no gaps.
- An own write that turns invalid starts fresh sessions, or everything later would be held uncovered until a restart.
- Memory commits page and compact as durable ones.

## Undo
It works as for durable data, from history held in memory. Without a setting that keeps history for the aspect, nothing is undone.

## Ephemeral signals
One relay-only commit per write, pushed to connected peers and held by none. A gate gives each source an equal share of a unit's rate, so one flooding source leaves the others theirs.

### In osis-sync
An ephemeral commit is logged, relayed and deleted as a durable body, with its rows in the store's memory part. The blob's class is in the clear, so a blind store can cap it without opening it.

## Caps
- Only a blind store caps ephemeral entries. No cap bounds a reader.
- At a peer that is full, a writer deletes forgotten entries without waiting for the snapshot that replaces them: that snapshot waits for their room.

### Bounds
`MAX_DELIVERED` and `MAX_RELAY_SEEN` (2^16) remember relayed signals, so none is delivered twice. Past them a floor in time drops late ones: per author for delivered signals, so one flooding writer does not drop everyone's. Ephemeral deletions are remembered for `MAX_DRIFT`.

## Restarts and lost access
After a restart a node gets back what others kept, its own earlier writes among it. Losing read access takes the memory too. A snapshot that turns invalid makes every stream list its live entries again; a write no node still holds is gone until its author writes it again.

## Expiry
At its time the values go and the body follows, at every node alike, and nothing is kept per expired write. It never waits for a timer: the API expires what is due before every call. Nothing is kept "until every receiver has seen it": the receivers are an open set. State that must be seen belongs in durable data that its receiver clears.

## Values that live while their author is there
A cursor or an "online" mark is an ephemeral value with a short expiry that its author rewrites (`keep_alive`, every half of the expiry). When the author goes, the value ends by itself and nobody has to notice.
- Key it by node, not by account, or two nodes overwrite each other.
- Rejected: "until the author disconnects". Connection is per path, so nodes behind different peers would disagree.
- A `set` of an equal value writes nothing, so the rewrite is an overwrite. At a map key it sheds the one before; at the root of an aspect it does not (issues/keep-alive-never-sheds.md).

## Superseded expiring writes
The one rule durable data lacks: a later expiring write to the same place drops the earlier one before it expires. Without it a cursor costs a commit per move at every node, until each expires.
- Judged per part, by the two parts alone. The later one lasts at least as long, and neither carries a reset: with one, whether a third part survives depends on arrival order.
- A part that creates a record (a map entry, a list element) is never superseded: others may write into that record. So edit an entry rather than putting it afresh.
- If the later part falls, the earlier is asked for again.

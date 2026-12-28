# A rejected sync unit: one independent thing and its dependents
> Summary: A rejected design, kept because the question returns and its answer was costly: a sync unit made of a thing and everything that depends on it. What it would have saved, and why it failed.

As built, every thing has its own unit, and a blind store's unit carries the part of a thing's closure that thing can read (spec/sync-set.md §2). So a commit is entered once per unit that carries it, and attaching a large thing costs in its size (issues/many-units-cost.md).

**The idea**: a unit is one thing H with keys of its own and the things reached from it by strongs whose keys derive from H's. A commit is entered once, under the unit of each thing it writes. It would have saved an entry and a stamp (about 1230 B) per commit per enclosing unit, and made attaching a thing one small commit instead of about 100 KB.

**Why it fails**: a dependent thing has no address of its own. Its tid does not say which unit holds it, so everything reaching it from outside its unit needs data on the side, and each piece brought a corner where a dependent thing behaved unlike an independent one:
- A dependent its unit stops referencing is lost to an outside referrer, or a unit keeps for good everything ever minted in it.
- A role held through an actor nothing references stopped counting (modelled).
- A blind store learned a stable mark per referenced thing, which anyone knowing the tid could test. Hiding a closure's shape from it (a flat list, peers telling it what to keep) failed each time.
- Turning a dependent into an independent thing lost or stranded content.
- A reference written from a bare ID brought nothing.

Whatever the unit is, a reference from a thing that only syncs its target brings nothing (issues/sync-only-reference.md). The model: `git show 3e98c5b9a:core/test/held-model/src/unit.rs`.

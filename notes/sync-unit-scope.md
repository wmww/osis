# A rejected sync unit: one independent thing and its dependents
> Summary: A rejected design, kept because the question returns and its answer was costly: a sync unit made of a thing and everything that depends on it. What it would have saved, why it failed, what stands whatever the unit is.

**Not built.** As built, every thing has its own unit, and a blind store's unit carries the part of a thing's closure that thing can read (spec/sync-set.md §2). So a commit is entered once per unit that carries it, and attaching a large thing costs in its size. This note uses the rejected design's words: an **independent** thing has keys of its own and a **dependent** one takes its mint admin's.

## The idea
A unit is one independent thing H and the dependents reached from it by strongs. A closure is a set of units, synced by walking from one to the next. A commit is entered once, under the unit of each thing it writes. To let blind stores walk too, a unit carried sealed names of the things it references and keys for the units its thing was granted.

It would have saved an entry and a stamp (about 1230 B) per commit per enclosing unit, and made attaching a thing one small commit instead of about 100 KB.

## Why it fails
**A dependent thing has no address of its own.** Its tid does not say which unit holds it. So everything reaching it from outside its unit needs data on the side, and each piece brought a corner where a dependent thing behaved unlike an independent one:
1. **A dependent its unit stops referencing is lost to an outside referrer.** Either it leaves, and other readers lose it, or a unit keeps for good everything ever minted in it. Holds that expire and are renewed needed three more rules and still lost things.
2. **Naming a referenced thing's unit** took two rewrites and ended as three kinds of entry, each with its own rules for logging, deletion and forks.
3. **A role held through a holder nothing references stopped counting.** In the model the root's role fell short in 16,740 of 186,624 worlds.
4. **A blind store learned more**: a stable mark per referenced thing, which anyone knowing the tid could test.
5. **Turning a dependent into an independent thing** lost or stranded content in several shapes.
6. **A reference written from a bare ID brought nothing.**

Ways of hiding a closure's shape from a blind store (a flat list, peers telling it what to keep, marks cut to what the referrer can sync) each failed. Syncing the closure as one encrypted bag is what is built.

## What stands whatever the unit is
The costs of many units and of attaching a thing (issues/many-units-cost.md); a reference from a thing that only syncs its target brings nothing (issues/sync-only-reference.md). The model is in git: `git show 3e98c5b9a:core/test/held-model/src/unit.rs`.

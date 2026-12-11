# A rejected sync unit: one independent thing and its dependents
> Summary: A rejected design kept on purpose: a sync unit per independent thing and its dependents; why it sank, and what stands whatever the unit is.

**This note records a design that is not built** (a deliberate exception to notes holding no past states: the question returns, and its answer was costly). The built design gives every thing its own unit under its tid, and a kept unit carries the part of a thing's closure that thing can itself read, so a thing is carried under every kept unit that references it and can read it (spec/sync-set.md §2, spec/sync-judgement.md §1-§3). The record below uses the words of the design it rejected (dependent and independent things, promotion), which no longer exist (notes/representation.md).

## What the built unit costs
- An entry and stamp per enclosing unit on every commit: measured at about 1230 B on the wire, a sign and two stamp checks per commit per enclosing unit per reader pair, against a bare entry of about 153 B.
- Work in the size of a thing when a reference to it changes (retag: its live blobs added under, or deleted from, the enclosing unit); attaching an existing thing measured at 83 to 146 KB (issues/many-units-cost.md (an attach)).
- Deposits into enclosing units by a nested thing's writers that cannot stamp there, and their promotion; per-unit copies where a unit's readers cannot open every section of a shared blob. These paths are among the least settled code (issues/differential-classes.md and the sync leftovers, notes/priorities.md).
- What it buys is real only in part: a node keeping one root in a blind store sees one bag of blobs and nothing of its inside, but only while it keeps none of the inner independent things under their own units (nor two overlapping roots); where it does, the same blobs under both show exactly which thing sits inside which. Bursts of entries when a thing is attached or detached show its extent to a node that watches.

## The rejected model
Its design note, the expiring-hold study and its issues are folded in here; its model (held-model unit) is out of the tree: `git show 3e98c5b9a:core/test/held-model/src/unit.rs`.

### What it was
A sync unit is one independent thing H and the dependents of H reached from H by strongs inside the unit; a closure is a set of units synced by walking it; a commit is entered once, under the unit of each thing it writes. So that readers and nodes keeping units in a blind store walk alike, each unit holds for its sync holders derived blobs, each a function of what every reader of the unit holds: a **handle** (`kdf("handle", tid)`, the same in every unit) for each thing its strongs target outside it, and a **key** for each unit its thing was granted sync or above on, naming that unit's unit, sealed so that only a holder of the target's handle opens it. A strong to a dependent of another unit carried a **home** (its independent's tid) as hidden delta metadata, so the strong could bring that unit. A unit was entered while an entered unit listed its handle and an entered unit held its key, by a secret of a thing its own step listed (steps listing every holder thing). Writers judged the blobs at a store after a complete pass; under a fork a blob stood while either side's view asked for it.

### What it was meant to win
- A commit entered once: about 1230 B, a sign and two stamp checks saved per commit per enclosing unit per reader pair [measured].
- No retag: an attach of 83 to 146 KB and 42 to 92 signs becoming one commit and one or two handle blobs of about 280 B; a detach of 17 to 80 entries becoming one.
- No nesting deposits, no per-unit body copies, one walk rule for readers and nodes keeping units in a blind store, evidence, removals and status stated once per unit, fewer states for the differential and the sim.
- The argument for it: the bag's privacy (above) is lost exactly where independent things are synced on their own, which is what they are for. That stays true; it does not outweigh what follows. Not won in any case: the cost of many units, which the change made central.

### Why it fails
One root: **a dependent thing has no address of its own.** Its tid says nothing of which unit holds it, so everything touching it from outside its unit needs side-data, and each piece brought a corner where a dependent behaves unlike an independent thing (X a dependent of H, G a thing of another unit):
1. **A dependent its unit stops referencing is lost to an outside referrer** (G -> X, H drops H -> X): either X leaves and G's holders lose it, or a unit keeps every dependent ever minted in it (against release, spec/sync-set.md §3). The rescue tried, expiring external holds renewed by G's readers that may write H, needed three more rules (holds counted per source, reads gated by the same closure, purges kept as header-only blobs for good), steady renewals while nothing changes, late release, and still lost X outright where no holder of G may write H.
2. **Naming a referenced thing's unit** took two rewrites and ended as three kinds of derived entry (handle blobs, key blobs, homes as hidden delta metadata), each with its own logging, deletion, judging and fork rules; a name logged by whoever could name it was no function of the referring unit, so the blob set depended on who had once known.
3. **A role held through a holder nothing references stopped counting**: key paths missed chains the root holds and the referrer does not, looped under forked grants, and in the model's family the root's role through the closure's units fell short in 16740 of 186624 worlds.
4. **A node keeping data in a blind store learned more**: a handle per referenced thing, the same in every unit and testable by anyone knowing the tid, grant counts per kept unit, the closure's shape and activity per independent thing.
5. **Promotion lost or stranded content** in several modelled shapes (a dependent left in no unit, moved into a unit nobody enters, frozen under forked promotions).
6. **A reference written from a bare ID brought nothing**, and whether a re-added reference got its home depended on held history.

Ways tried of hiding a closure's shape from a node keeping units in a blind store (a flat list at the root, peers telling it what to keep, handles cut to what the referrer can sync, handles in the clear) each failed; a closure synced as one encrypted bag is the built model already.

## What the work found that stands whatever the unit is
- The cost defects of many units: issues/many-units-cost.md.
- Attaching a thing costs in the size of what it is attached to: issues/many-units-cost.md (an attach).
- A reference from a thing holding only sync on its target should bring it: issues/sync-only-reference.md.
- What a node keeping data in a blind store may know (its account; that units share a writer): spec/sync-store.md §2 What a sync holder learns; issues/blind-store-learns-past-promise.md.

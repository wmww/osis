# A store has no way to read another side
> Summary: Fork piece 5 (a unit kept unread judged by every side, notes/forks-principle.md The store) needs each side's head and which side takes a stamp, but the engine keeps one reading: validity from the walk with the trust set, `ThingEpochs` built from what applies, exclusion as waiting parts. Reading another side is a hypothetical switch (piece 6's re-judgement) or a second, side-parametrized establishment. Pick one before piece 5 is built.
> Priority: normal
> Tags: engine, sync

Checked against the code (cause checked):
- A `keys.0` part's validity is `Meta::valid_at`, from the walk under the node's one trust set (`apply::keys::rebuild_keysets`: invalid bodies go to `Indexes::keysets_invalid`, with names but no lists).
- An epoch's rotations, lists and supersession come from the applied `secrets.0`/`keys.0` state, kept incrementally in `Indexes::secrets` (`Core::view_epochs`, `ThingEpochs::establish`); the other side's rotations at a store are invalid or waiting there, so they are not in it.
- A choice is not one input move: `Engine::choose` feeds the trust set and re-judges, then `reexamine` runs again to join what the new side takes in.
- `Engine::unit_head` is computed in a read (`Memo::get_in`), where nothing can be re-judged.

Ways:
1. **Hypothetical switch**: per side, inside a step rolled back (`Tx::step`), feed that side's trust set, re-judge and reexamine, read the heads of the units kept unread, keep them in an index refreshed after each run touching the fight's reach. One code path for every side. Needs a choice to be an input move (piece 6, notes/convergence-design.md piece 2) and costs a re-judgement of the reach per side per update at a store holding a fight, more than the "one walk per side" the design priced.
2. **Side-parametrized establishment**: per side, a copy of the timeline with that side's trust set gives each held `keys.0` body's validity and the defeated set; heads computed from held bodies of every validity as ForkStore does (`Counts`, `Head`), with coverage and derived epochs. Cheaper, but a second route beside `Core::epochs` that must agree with it on the node's own side (floors, frozen and derived epochs, headroom), or a store serves a head its readers do not hold.

Either way the sync store needs per-side groups of write keys (head and taken stamps) for Delete, where `Head` now holds one flat list.


## Choice (Davit)
Option 1, a trial switch per side, rolled back: one code path for every side (one mechanism), and with persistent state (snapshot reads piece 3) a trial is a clone and a restore. Its cost falls only on nodes holding a fight, which are rare. Order: fork piece 6 first (a choice as one input move), then piece 5 on it.

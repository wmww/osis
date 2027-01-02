# roles-model
> Summary: The reference model of who may do what, osis-perm's oracle: its modules, what it does not model, and how to run it.

Independent of any osis crate and written from spec/actors.md, spec/validity.md and spec/permissions.md, never patched to match the implementation (notes/testing.md, Models). osis-perm's `tests/it/live.rs` reads each world here and there and compares every answer (notes/perm.md, Checking).

- `model.rs`: a world of commits (`World`), what a node holds and goes by (`View`), and its reading (`Model`), worked out from nothing each time: whose a commit is, what stands, which content counts, what is hidden and matters.
- `case.rs`: acts and words that uphold and strike each other, settled by reasons and then loop by loop (spec/validity.md §1.4, §1.5). It knows nothing of grants or keys.
- `worlds.rs`: random worlds of anybody's commits at any date.
- `tests/dated.rs`: what a succession takes by its date (spec/actors.md §4.2): one revoked who replaces its own keys, and an honest succession beside what the old keys made up, of an actor that may only add others too; and what whoever has a link's text does to others as the link. Taking out the act of the date fails the first in a third of the worlds.
- `tests/public.rs`: what strangers do to a thing by each role of the public, and what a revoke leaves of it (notes/permissions.md, The public).
- `tests/sides.rs`: what may be on some side (spec/validity.md §5.3) is never less than a side gives, over all the sides of random worlds; and how often it is more. By hand, past the default worlds: issues/design-pass.md, What is wrong until it is built, 6.
- `tests/names.rs`: which sets of keys a node goes by. `tests/attack.rs`: small stories by hand, each rule beside its absence (`Off`). `tests/settle.rs`, by hand: people behind actors, honest, and beside somebody who makes things up. Rules that were tried and fell: notes/impossible.md.

## Not modelled
- Snapshots and copies, limits, clocks ahead, the bytes of anything.
- Who made a succession, so which rivals are left out for that: osis-perm's `tests/it/honest.rs` runs it.

# roles-model
> Summary: The reference model of the role rules along stated paths, osis-perm's oracle: its modules, worlds and controls, what it does not model, and how to run it.

Independent of any osis crate and written from spec/, never patched to match the implementation (notes/testing.md, Models). osis-perm's `paths::` tests read each world here and there and compare every answer (notes/perm-paths.md, The comparison).

## Modules
- `paths.rs`: a world of commits (`World`), what a node holds and trusts (`View`), and its reading (`judge`): what stands, which content is valid, what copies show and what requests may purge.
- `paths/loops.rs`: what stands (`Judging::Spec`, spec/validity.md §1, §5), on a node's own side and on every side of an open fork. The other values of `Judging` are controls and variants: notes/studies/what-stands.md.
- `paths/vouch.rs`: stories and searches of vouches (spec/validity.md §1.7, §1.8), read by the rule of `loops`. `tests/play.rs` has the writer's rule. Control `Judging::WordsLast`: a word stands once given; `Judging::Shown`: what no side can hold stays an open fork.
- `paths/tiny.rs`, `paths/loops/worlds.rs`: small worlds of anybody's writes at any date. `paths/close.rs`, `paths/purge.rs`: worlds of closes and of purge requests, with the properties each must hold; `Rules` holds their controls.

Findings that still bind the design: notes/reference-models.md.

## Running
Hand worlds are default tests. Each random search is a property, `_plain` at small size: `cargo test -p roles-model -- --ignored _plain` after changing the model, as nothing else can move them. A by-hand test names its variables.

## Not modelled
- Sync below read is judged as read. Derived keys: a descent of one step is the direct grant.
- Limits, clocks ahead, the bytes of anything.
- What a snapshot carries is known to every node, held or not (issues/list-naming-a-snapshot-not-held.md).

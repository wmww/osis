# Reading-only refusals: parts no test reaches
> Summary: four parts of the refused-read-again path (notes/keys-impl.md, Refused, read again) survive mutation: `reread_caps` with reexamine's `continue` (a taken commit giving nothing), `forget_awaiting`'s reexamine, and `load_reading`'s rebuild of `reading`/`reading_signed`; and a drift between the take's room and the read's loops reexamine forever.
> Priority: low
> Tags: engine, tests

Survivors of `tools/mutate.py` over `apply::keys::tests apply::waits::tests`:
- `waits::refused_with_room`: `core.waits.reread_caps.insert(a)` → `false`, and `Engine::reexamine`'s `if !reread.is_empty() { continue }` → off. Reached only when a commit taken for room gives nothing (no longer pending, its epoch already held, or refused by another cap of the same role): no test sets that up. The role cap (`MAX_READING`) refusing after an author budget had room is the natural case; it needs 256 reading epochs.
- `Engine::forget_awaiting`'s `self.reexamine()` (callers: `LocalPeer` standing in for sync).
- `waits::load_reading`'s `core.waits.read_from(u)`: nothing reopens a store with reading-only sources and then frees room or brings a source author's chain.

Fragility: the loop ends because a re-read commit either fits, leaves, or is noted again only under caps with no room. If `RoleEpochs::room` as `take_room` sees it (its view's chainless set from `Core::set_chainless`) ever differs from the read's (`reading_room`), the same commits are taken and refused every round, and the test hangs rather than failing (both such mutants hung). A bound or an assertion that each round shrinks the lists would turn that into a failure.

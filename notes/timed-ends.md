# Timed ends and finalizes
> Summary: Why a role past its `until` goes on counting for keys until a writer finalizes it, and how a finalize is judged.

Rules: spec/permissions.md §2.3 Finalize, spec/keys.md §4.

**Principle: keys read no clock.** Were a timed end to change whose boxes are asked for by itself, nodes whose clocks differ would rotate and re-seal against each other. So it ends for keys by a signed write that every node judges alike.

- **Any writer finalizes** (Tess), before it next encrypts under the thing, and at once where the thing is an actor: a removal with no list, carrying the rotation. Until then the party past its time still opens what is written. If this ever hurts, the fallback is that only admins finalize.
- **A removal of another's grant with no list is judged only as a finalize.** So a renewal ordered before it wins, and a finalize that loses a race never turns into a removal that lists nothing. Test harnesses give an explicit removal an empty list for that reason.
- **Its header is enough to judge it.** It turns on the `until` of the grant it ends, so while a role commit on the thing is held without its part, one that fails is undecided, not void: else a server hiding the `until` write has the next writer hand the key to whom it ended.
- **Every grant write resets the entry the walk says is in force**, not what the aspect's state shows live: a void finalize resets the state's entry while the grant stands, and a later removal must still name it. One reset per write, so an actor's k-th write costs no more than its first. A reset decides nothing.
- **Checked**: a writer ending a grant before its time (invalid); a writer with a fast clock (at most `MAX_DRIFT` early, and it could rotate leaving anyone out anyway); a renewal raced by a finalize (the timeline decides, and whoever the void one's key overlooked is re-sealed); two finalizes at once (two current keys, as any two rotations).

Tests: core/engine/tests/it/keys/finalize.rs.

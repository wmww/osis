# Reference index
> Summary: The engine's rebuildable index of references in held data (`engine/refs.rs`, `refs/kept.rs`): what counts, large values read once, how a join keeps rows at O(reach), history holds; serving backlinks and the closure walk.

## Principle
A row says exactly what the source's held state on that aspect holds: it changes in the transaction that changes the state and never outlives the value it came from.

## Rows
- Store index tables, rebuildable: `node/refs to` (target-first, so one aspect's rows naming a target are one range, and whether a source holds a strong to a target is one seek per aspect referencing it) and `node/refs from` with counts. A strong and a weak from one source are two rows. No in-memory copy: an open loads nothing; a read is a prefix scan. An ephemeral aspect's rows are memory rows, as its state is.
- Indexed: every aspect with a state, core aspects included (their references are weaks: backlinks that hold nothing, spec/data-model.md §9).
- **Counted**: every strong and weak at any depth of a value as the state reads it (`Fragment::each_read_value`): a set's equal values once, visible list items, map keys, an enum's live case, at a position written in several encodings the slot the read chooses. A write the read hides holds none. Not counted: resets, flags, invalid writes, tids spelled in strings.
- A durable signal's rows are what its held valid fires hold (spec/data-model.md §8 Known references); ephemeral fires are not indexed.

## Large values
A link counts as the references of the value it reads as, once the node holds its chunks (spec/data-model.md §8 What counts). They are read when the link is first read by `(source, AK)` and kept in its `node/refs links` row with read counts (the state's and held history's), never read again; the row goes when both are 0. A missing blob leaves a wait row; storing that blob reads the link again. Equal large values are one value.
- Cost: a large value's content is read once per aspect reading it, O(its size); removal and rebuilds read its row alone.
- Gap: content is read within `MAX_VALUE_DEPTH` whatever room its position leaves (issues/refs-large-value-depth-room.md).

## Reading it
`Engine::references_page` pages a target's backlinks, O(n) rows. `Event::References` is queued when a row appears or goes, only once `Engine::watch_references` turned it on (else a resync would list every target with no one to tell).

## Keeping it
- A join notes the difference at the delta's reach before and after (`Fragment::reach`, all a join can change): in a map every record sharing a key with those reached, in a set every element whose value equals one the delta names. O(the reach).
- A whole write (every rebuild) resyncs the whole state against the rows. A dropped aspect clears its rows. A fire joins or drops its own references, O(the fire). Rollback is the store's savepoint.
- Checks: debug `refs::check` in `check_rebuilt`; the property `known_references_are_a_scan_of_held_values_plain`; crdt's law that a join changes read values only at its reach.

## History holds (`refs/kept.rs`; spec/data-model.md §8 Held history)
On a thing whose newest held valid setting has `history_holds_targets`, every strong in a held valid body of a counted aspect (durable, governed by the setting), a held fire's included, holds its target while the body is held; a weak brings nothing. Live bodies count too: one rule, no replaced-at judgement, so the hold is a function of the held set.
- Why held bodies, not exactly the promised history: a body in history is never dropped by a cover, so the promise is the lower bound; ending the hold at the history bound would hang it on leaving rows, a schedule that may fire late by arrival order, making the closure differ by order. Past the bound the hold lasts until a cover drops the body; a purge or the flag off ends it at once.
- Rows: `node/refs kept parts` per held part, `kept from`/`kept to` counts per target. They feed the closure and `needed`, not backlinks. Each commit's rows are a verdict (a `memo::Verdicts` table over the held commits and those with rows) brought to the stored rows at the start of each `units::settle`: O(bodies whose reads moved). The flag is read through a cutoff row per thing (`State::kept_on`): turning it on or off judges every commit of the thing once, any other setting change none.
- Cost per kept body: about 24 B a target, 40 B a large value. Ephemeral aspects are not counted (memory bodies, memory settles).

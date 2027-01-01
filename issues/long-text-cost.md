# A long text costs its length where an edit should cost itself
> Summary: Saving a text of 10 kB takes 17 ms and one of 100 kB hundreds, nearly all of it decoding every visible char into a record of its own. Some edits also place every element again.
> Priority: normal
> Tags: performance, crdt, engine, osis, bench

Found by profile: three quarters of the time of typing into a 12 kB text and saving is `osis_crdt::stream::stream`. What reads the whole text:
- A text session reads its field again at every change, its own save's echo included (`merge` in libs/kit/src/text_session.rs).
- A writer compacts each time what a snapshot frees passes twice its size: in a text typed a line a commit, every few dozen saves.
- Sync's reading of what the save changed (`Read::settle`).

**Direction**: hold a run of visible chars as one record with its string, as deleted ones are held (`seq_span`) and as the wire writes them. Then a text costs its runs, in every reader at once. The rule "a visible element is a node of its own" (`seq_lin::Row`, `seq::visible`) goes. Not tried. Lists keep a record an element.

**Edits that still place everything again** (module doc of osis-crdt's `seq_lin`): moves around a cycle; 256 or more siblings at one anchor, and deltas too large to follow; a delta written where a reset lies above the position; a join that changes the register of a text at a `Slots` position. Not checked since c720ead263.

**Size**: a text's snapshot is 7.22 times the plain text at ten edits a commit, against a budget of 7 (osis-bench `budget_text_snapshot_ratio`, by hand, fails). Untraced: the snapshot grew, or the budget was always too tight.

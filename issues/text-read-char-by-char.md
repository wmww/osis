# A long text is read whole several times a save, a record a char
> Summary: Saving a text of 10 kB takes 17 ms and one of 100 kB hundreds, nearly all of it decoding every visible char into a record of its own (some 300 bytes): the echo of a session's own save, compaction and sync each read all of it.
> Priority: normal
> Tags: performance, crdt, engine, osis

Found by profile (release build): three quarters of the time of typing into a 12 kB text and saving is `osis_crdt::stream::stream`. An edit alone is cheap (the placement is followed: osis-crdt `seq_lin`). What reads the whole text:
- A text session reads its field again at every change, its own save's echo included (`merge` in core/osis/src/text.rs). A keystroke does not wait for it, but the node does.
- A writer compacts each time what a snapshot frees passes twice its size: it builds the snapshot from the state, and checks and joins it. In a text typed a line a commit that is every few dozen saves.
- Sync's reading of what the save changed (`Read::settle`).

**Direction**: hold a run of visible chars as one range record with its string, as deleted ones are held already (`seq_span`) and as the wire writes them. Then a text costs its runs, not its chars, in every reader at once, and a whole pass over an ordinary note becomes cheap. The rule "a visible element is a node of its own" (`seq_lin::Row`, `seq::visible`) is what goes. Not tried. Lists keep a record an element.

Second: a session could know its own save's echo without reading the field.

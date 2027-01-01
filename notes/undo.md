# Undo
> Summary: Undo and redo as a library over the API (`libs/undo`): what it remembers, when it looks into history, and why it refuses rather than take back an older act.

osis reverts any one commit that its things' history tells enough of (`Write::revert`, spec/history.md §14). Which commit a user's Undo takes back is an arrangement above (notes/api-design.md, statement 9), shared by the app and the CLI.

**Nothing but the user's last act in the place asked about is ever taken back.** Where that act cannot be reverted, or cannot be told, Undo fails `NotUndoable` and goes on to no older one. This follows from statement 7: an older act in its place is a guess.
- **It remembers** the commits an app makes through `Undo::write`, with the aspects each was on. An app makes every write of its user's so (kit: `Data::write`, and the text sessions), since one made beside it is not known to be the last. What the user did not do as an edit, such as what window is open, is on other things and so in nobody's way.
- **History** is asked only for what was made before that, and within one thing or one aspect, the one in front of the user. There it takes the newest commit that the handle's actor wrote, as whichever actor; for a node's, none that a client of it wrote.
- **History that may hide a newer act is no answer.** An aspect keeping none, or a setting written since the act, or an act older than what is kept: each may hide one that was replaced and is gone. So a whole thing is undone from history only where its setting keeps every aspect, and no further back than it keeps.
- The making of a thing is no act on it: taking it back would let the thing go.
- Redo is a revert of the newest undo, unless something was done there since. How deep a commit is in reverts tells an undo from a redo.

**The CLI** is a process per act and remembers nothing. Each write prints its commit, and `osis revert` takes that; `osis undo T [AK]` goes by history.

**Open**: a write that says `purge_on_replace` for itself, over its thing's setting, leaves the history once replaced, and Undo from history then does not see it.

Rejected: undo in osis, by what a node holds of its own commits (two nodes, or one before and after a compaction, would differ); going on to an older act where the last cannot be undone.

# Undo
> Summary: Undo and redo as a library over the API (`libs/undo`): what it remembers, when it looks into history, and why it refuses rather than take back an older act.

osis reverts any one commit that its things' history tells enough of (`Write::revert`, spec/history.md §14). Which commit a user's Undo takes back is an arrangement above (notes/api-design.md, statement 9), shared by the app and the CLI.

**Nothing but the user's last act in the place asked about is ever taken back.** Where that act cannot be reverted, or cannot be told, Undo fails `NotUndoable` and goes on to no older one. This follows from statement 7: an older act in its place is a guess.
- **It remembers** the commits an app makes through `Undo::write`, with the aspects each was on. An app makes every write of its user's so. In the app there is no other way: `Data` gives `Reads` and `Data::write`, never an `Osis` (the text sessions write through the same). What the user did not do as an edit, such as what window is open, is on other things and so in nobody's way.
- A write whose outcome nobody knows (`OutcomeUnknown`) may be the last act, so nothing at its aspects is taken back or made again until the user did something there again.
- **History** is asked only for what was made before that, and within the thing or the aspects in front of the user. There it takes the newest commit that the handle's actor wrote, as whichever actor; for a node's, none that a client of it wrote.
- **History that may hide a newer act is no answer**, and no clock is asked. A newer act is gone from it only once something took its place, and that shows. So every newer commit of somebody else must be one that could be taken back, which needs what it replaced to be kept still. Besides, every aspect asked about has to keep history, and the thing's setting be older than the act. This refuses too much: where somebody else wrote twice at one place since, their first cannot be taken back, as it is written over.
- The making of a thing is no act on it: taking it back would let the thing go.
- Redo is a revert of the newest undo, unless something was done there since. How deep a commit is in reverts tells an undo from a redo, and where one of those it reverts is gone, neither is told. Taking back what somebody else wrote is an act, not an undo.
- An act that ended by itself (`ends`) has been taken back by that.

**The CLI** is a process per act and remembers nothing. Each write prints its commit, and `osis revert` takes that; `osis undo` goes by history, over a thing or any aspects, and `--next` says what it would take.

Rejected: undo in osis, by what a node holds of its own commits (two nodes, or one before and after a compaction, would differ); going on to an older act where the last cannot be undone.

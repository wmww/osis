# Undoing a move among crossed moves may misplace an element
> Summary: Where concurrent moves crossed (an anchor cycle), undoing a later move or delete there can leave an element at another place than before: what an undo writes is newer than what it restores, so the cycle may break elsewhere.
> Priority: low
> Tags: crdt

Spec/history.md §14 wants the read before. An undo writes the anchor an element was placed by, with its old sibling key (`seq_ops::undo`), but at a stamp of its own. Cycles break at the least stamp (spec/crdt.md §6.2), and an element that had no write left stands on `END`, a place no write names. So two cases are left: an element that stood on `END`, and one whose restored write meets a cycle that broke at it before (by reading; which makes how many is not traced). Nodes still read alike, and nothing is lost but the order.

**How often**: 10 of 159,000 random histories of three to five writers with such an undo (40 before the undo went by the place read). Found by `undo_and_redo_restore_the_read` run over more seeds on texts and lists, as `history_honest` gives them.

Direction: break cycles by the sibling key, which an undo carries over, in place of the stamp. To check: that a later move then still wins over what an undo restored, and the model's cycle laws.

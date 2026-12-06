# An ended open on a derived sync epoch is served no ending entries
> Summary: An open by a proof at a derived sync epoch of D ends when D's mint admin M rotates, which writes no entry in D's units (spec/crypto.md §4 Derived epochs: nothing re-boxes it), so by spec/sync-opens.md §6 (ending entries: bodies of rotations of S's thing superseding e) the ended member is served nothing, and a holder behind never learns D's head moved. Not checked in code or tests.
> Priority: low
> Tags: sync, keys

Read from the spec only. A holder of D's derived sync role follows M (it holds M's secrets, and so M's rotations through M's units), so a reader is likely fine; a store keeping D unread through a derived epoch is the case to check: whether it can reach M's rotation, and whether the ending entries should name M's rotation commits that supersede the epoch D's epoch derives from.

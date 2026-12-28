# Fork state as data on the node root
> Summary: Forks are read by a call of their own, `forks()`. They could be a value on the node root, read and watched like any data, with a side perhaps chosen by writing it.
> Priority: low
> Tags: tess-call, osis

**For Tess**: worth it? `forks()`, its types and maybe `choose_side` go. Against it: every side taken becomes a commit; a revoked admin can sign any number of forks, so the map needs a limit as `forks()` has; and if a side is chosen by writing, the role walk reads an aspect as input, which is new. Sync status has the same shape and changes too often to be commits.

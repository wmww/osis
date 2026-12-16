# Fork state as data on the node thing
> Summary: Forks are read by a call of their own, `forks()`. They could be a value on the node thing, read and watched like any data, with a side perhaps chosen by writing it.
> Priority: low
> Tags: tess-call, osis, keys-rethink

**Today**: `forks()` lists open forks and `choose_side` takes one. A notification says when a fork is found, but it expires and merges with others, so it cannot replace the list.

**Proposed**: the node writes a map from fork to its facts and side on its node thing. An app reads it and hears changes as with any value. `forks()`, its types and maybe `choose_side` go.

**For Tess**
- Every side taken becomes a commit on the node thing. Forks are rare, but a removed admin can sign any number, so the map needs a limit as `forks()` has.
- If a side is chosen by writing, the role walk reads an aspect as input, which is new. Nobody else holds a role on the node thing, so the choice stays this node's.
- Sync status has the same shape and changes too often to be commits, so the two would be read differently.

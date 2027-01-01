# What still waits on a busy node
> Summary: Reads and watches run on committed views and wait for no writer. Left: a user's act waits its turn, how a thing syncs asked outside a watch, and the cost of watching how everything does.
> Priority: normal
> Tags: kit, app, osis, engine

- **An act of the user's** is a write on the UI thread and waits for the write or sync step in hand, and then until osis marked what it changed (`Ui::run`). Doing it elsewhere needs the act to show before it is done.
- **`status` outside a watch** takes the node's lock.
- **`status` of the node root in a watch** is worked out from every unit held, at each sync step. A count kept of the units that stand badly would make it cost what changed.
- **Untested**: `State::freeze` must freeze every cutoff. Dropping one fails no test.

Tess has not seen two answers given for her: a shred is complete once the reads open at it have ended, each lasting one call or a watch's reading of ten seconds at most; a read during a sync round shows the state before the round.

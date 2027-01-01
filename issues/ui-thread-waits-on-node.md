# What still waits on a busy node
> Summary: Reads and watches run on committed views and wait for no writer. Left: a user's act waits its turn, the Undo chip asks whether a commit can be reverted, and how a thing syncs asked outside a watch.
> Priority: normal
> Tags: kit, app, osis, engine

- **An act of the user's** is a write on the UI thread and waits for the write or sync step in hand. Doing it elsewhere needs the act to show before it is done.
- **The Undo chip** is drawn from `Undo::next` (libs/undo), which waits twice, by reading the code: `Write::revert` asks under the node's lock whether the commit can be taken back, and the acts remembered are locked while another thread commits (a text session's pause). So every page with a chip waits for a busy writer. First osis has to answer `revert`'s question from a committed view. Then the acts need no lock across a commit: a reader that finds a commit of its own user's in history and not among the acts waits for the one in flight.
- **`status` outside a watch** takes the node's lock.
- **Untested**: `State::freeze` must freeze every cutoff. Dropping one fails no test.

Tess has not seen two answers given for her: a shred is complete once the reads open at it have ended, each lasting one call, as a watch's reading lets go of its view where something is erased; a read during a sync round shows the state before the round.

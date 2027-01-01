# What still waits on a busy node
> Summary: Reads and watches run on committed views and wait for no writer. Left: a user's act waits its turn, the Undo chip asks whether a commit can be reverted, and how a thing syncs asked outside a watch.
> Priority: normal
> Tags: kit, app, osis, engine

- **An act of the user's** is a write on the UI thread and waits for the write or sync step in hand. Doing it elsewhere needs the act to show before it is done.
- **The Undo chip** is drawn from `Undo::next` (libs/undo), which waits twice, by reading the code: `Write::revert` asks under the node's lock whether the commit can be taken back, and the acts remembered are locked while another thread commits (a text session's pause). So every page with a chip waits for a busy writer. First osis has to answer `revert`'s question from a committed view.
  - **The shape**, by notes/api-design.md: whether a commit can be taken back turns on data, so it is a call of `Reads` that takes the commit and answers yes or no, watched as any. `Write::revert` then only says what to do, and is judged at `commit`, as roles are. `Undo::next` needs no page of history read to be called again.
  - **What is in the way**, by reading: `undo_writes` (core/engine/src/undo) needs a writer's transaction for little: its counter, which a question does not need, the cached state, and the undo index (`undo/touch.rs`). That index is the work. It is built by the writer as it is first asked and kept outside the stamped state, and without it a question takes up to 1.4 s on a text of 4,000 kept commits, against 0.2 ms. So a view needs one it can read and add to. To take the node's lock in a read meanwhile would change nothing for the chip.
  - **Its size**: no small change. What decides (`undone_parts`, `kept_before`, `history_tells`, `inverse`) takes a `Tx` all through: to read held parts at positions, to load pages of a state and to settle the new deltas. So each needs a form that reads a view, as `Judge` has for the rest, or there are two answers to one question. How a state in pages is loaded is being rebuilt (issues/paged-state-loaded-whole.md): after that.
  - **After that** the acts need no lock across a commit: a reader that finds a commit of its own user's in history and not among the acts waits for the one in flight.
- **`status` outside a watch** takes the node's lock.
- **Untested**: `State::freeze` must freeze every cutoff. Dropping one fails no test.

Tess has not seen two answers given for her: a shred is complete once the reads open at it have ended, each lasting one call, as a watch's reading lets go of its view where something is erased; a read during a sync round shows the state before the round.

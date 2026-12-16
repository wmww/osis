# Engine: verdict tables
> Summary: How the engine judges again what it decided when an input moves: verdicts as pure functions with recorded reads, acts that reconcile, the order tables run in, the tables and what is special about each, how to add one, what is still kept by hand.

## The rule
Every refusal, drop, wait and debt is a verdict over what the node holds, judged again when an input moves (notes/convergence-design.md). The memo system does the judging again, never the caller.
- **A verdict is a pure function** `judge(view, key) -> V` over `engine::judge::Judge`, which offers only stamped containers and the memo clock. A read of the raw time, a work list or anything unstamped does not compile. So the inputs of a verdict are exactly what its function read.
- **A table** (`memo::Verdicts`) has as its keys those of a container: the held commits, the pending set, the aspects. A subject entering is judged, one leaving is dropped. No caller asks for a key.
- **Acts reconcile.** An act makes held state agree with the verdict, and checks that state first. It is never "on change, do X": a rollback, a restart or a second settle would break that.
- **Absence is a read.** "No such commit is held" records a stamp that the commit's arrival moves.
- **Time is an interval** on the answer, and the clock wakes the node at its end. No verdict registers a timer.
- Tables are memory only: an open judges every key once. The flags an open finds stored are the state the acts reconcile, so that judging changes nothing.

## Order
Tables run at each transaction's end, in a fixed order, until no input has moved since it was judged (`engine::tables`). So no table's place in the order can change the outcome. Acts that need a transaction of their own run at the writer step's end (notes/engine.md, Transactions and rollback). A loop guard names a table whose act keeps moving its own input.

## Cost
- Memory: one dependency per distinct read, per key. A write costs its followers, never the keys followed.
- A spurious judgement means a read wider than the answer (issues/derived-state-recomputed.md). Narrow the read, or put a `Cutoff` row where many verdicts read one derived value.
- **Reads at the answer's grain**: `Stamps::read_range` records a range of an ordered run, so only writes inside it move the reader. Range reads of the engine's maps are still whole-container reads. A finer index kept by hand beside a coarse container is the thing to avoid.
- Count each table at n and 10n.

## The tables
Each file's doc says what its table judges. What they do not say:
- **Pend** (`apply::pend`; a stored copy: what it waits for). The waits are one function, read by the examination and the verdict alike, so a part waits exactly while its verdict says so.
- **Walks** (`apply::walks`): the blobs a waiting part still lacks, taken on from as each blob is held.
- **Validity** (`apply::validity`), with **purge rights** beside it. Keying purge rights by aspect was rejected: every write there would judge every part.
- **Drop** (`retention::drops`; a dropped, invalid or timed part: the reason it stays dropped). One rule, `bounds::cover_due`, decides every covered drop, whoever makes it.
- **Listing ends** (`engine::listing`): a listing may end with nothing held changing.
- **Retention**: covers handed on, forgotten marks and names, carriers, who may write a snapshot, purge on replace, history cursors, freed links, owed snapshots, what nothing needs (`retention::needed`), the compaction trigger.
- **Needed** waits for every pass in flight when a thing arrived, as the engine cannot tell which one brought it.
- **Addenda** (`flows::addenda`): which commits a removal left out, then whether this node writes the list.
- **Paths** (`apply::paths`): the path entries of a split commit this node can open.
- **Retake**: boxes kept out for want of a role, opened when the role comes.
- **For sync**: asks for missing parts (`waits::missing`), loose records, redelivery.

## Adding one
Use a stamped map's keys as subjects. Write `judge` over `Judge`, give `agrees` from the act's own state, and place the act at the transaction's end. Add a `costs` count for the n and 10n check. A fact no node stores cannot be derived: store it first. When testing that an input is read, let the table settle twice first: a fresh key is judged again whatever moved.

## Still by hand
- Engine: a joined part waiting again as its epoch does, caps on reading-only secrets, and the drops made by writer paths, which the drop verdict then judges.
- Sync: a repair the engine refused (issues/verdict-remnants.md), the dial entry (issues/fault-classes.md). Nearly every other sync verdict is an `Effects`.
- Plain things' class should be pulled on demand (issues/plain-class-per-thing.md).
- A secret's status is fixed when taken (issues/void-grant-secret-status.md).

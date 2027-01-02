# Engine: verdict tables
> Summary: How the engine judges again what it decided when an input moves: verdicts as pure functions with recorded reads, acts that reconcile, the order tables run in, what is special about each table, how to add one, what is still kept by hand.

## The rule
Every refusal, drop, wait and debt is a verdict over what the node holds, judged again when an input moves (notes/convergence-design.md). The memo system does the judging again, never the caller.
- **A verdict is a pure function** `judge(view, key) -> V` over `engine::judge::Judge`, which offers only stamped containers and the memo clock. A read of the raw time or anything unstamped does not compile.
- **A table** (`memo::Verdicts`) has as its keys those of a container: the held commits, the pending set, the aspects. A subject entering is judged, one leaving is dropped. No caller asks for a key.
- **Acts reconcile.** An act makes held state agree with the verdict, and checks that state first. It is never "on change, do X": a rollback, a restart or a second settle would break that.
- **Absence is a read.** "No such commit is held" records a stamp that the commit's arrival moves.
- **Time is an interval** on the answer, and the clock wakes the node at its end. No verdict registers a timer.
- Tables are memory only: an open judges every key once, and changes nothing.

**Order**: tables run at each transaction's end, in a fixed order, until no input has moved since it was judged (`engine::tables`), so no table's place can change the outcome. Acts that need a transaction of their own run at the writer step's end.

## Cost
- Memory: one dependency per distinct read, per key. A write costs its followers, never the keys followed.
- A spurious judgement means a read wider than the answer (issues/derived-state-recomputed.md). Narrow the read, or put a `Cutoff` row where many verdicts read one derived value. Range reads of the engine's maps are whole-container reads, or of a run (`JMap::by_run`).
- Count each table at n and 10n.

## The tables
Each file's doc says what its table judges. What they do not say:
- **Pend** (`apply::pend`): the waits are one function, read by the examination and the verdict alike, so a part waits exactly while its verdict says so.
- **Validity**, with **who may purge** beside it. Keying that by aspect was rejected: every write there would judge every part.
- **Drop** (`retention::drops`): one rule, `bounds::cover_due`, decides every covered drop, whoever makes it.
- **Listing ends** (`engine::listing`): a listing may end with nothing held changing.
- **Needed** (`retention::needed`) waits for every pass in flight when a thing arrived, as the engine cannot tell which one brought it.

## Adding one
Use a stamped map's keys as subjects: those that the verdict can say something of, where an index has them, as each subject costs memory and a judgement at an open. Write `judge` over `Judge`, give `agrees` from the act's own state, and place the act at the transaction's end. Add a `costs` count for the n and 10n check. A fact no node stores cannot be derived: store it first. When testing that an input is read, let the table settle twice first: a fresh key is judged again whatever moved.

## Still by hand
The drops made by writer paths, which the drop verdict then judges; a repair that waits for a commit pending on its aspect (`Engine::relink`); the dial entry (issues/core-structure.md, Judgements kept by hand); how each thing is held that the node has through one actor, judged thing by thing (issues/work-grows-past-change.md, Faces).

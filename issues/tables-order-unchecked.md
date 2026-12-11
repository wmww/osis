# The transaction's end runs the verdict tables in a hand order nothing checks
> Summary: `engine::tables` declares the 14 tables once, but `end_flows`, `end_drops` and `end_settle` call each table's settle by name in a fixed order, and nothing checks that a later settle moves nothing an earlier one reads. A key so made due waits for the next transaction, which an idle node may never run. Direction: a debug check that a committed transaction's end leaves no table with a key due, then the order derived from what each table reads (or the end looping over the table list to a fixpoint).
> Priority: normal
> Tags: engine, tests

`Tables::may_be_due` is conservative (a container read since changed), so it is no such check: the check runs each table's `due` and asserts it gives nothing. Suspects to check first: the needed loop in `end_drops` runs before `end_settle`'s `freed`, `names`, `forgotten`, `handed` and `sync::units::settle`, each of which can move what holds a thing; `leaving::settle` runs in both and `drops::settle` three times, by hand.

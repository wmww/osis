# The whole index check does not run per transaction
> Summary: `Engine::check_index` compares memory with a fresh open, at the cost of all history held, so it runs only at some engines' ends. An index row derived wrongly is found late, or in a copied engine not at all. Derivations per record would let each transaction check what it changed.
> Priority: low
> Tags: tests, engine

Only the whole check finds a row derived wrongly from records other than those just changed, a stored row unlike memory, or memory unlike the store. With it run only where an engine's own work covers its history (`Engine::whole_check_due`), planted faults of that kind are all still caught.

Direction: as indexes become memos over the records (notes/engine-verdicts.md), each row can be checked against its own inputs in the transaction. Build it with that work, not apart. Rejected: reusing the live engine's decoded states or opened sealed keys in the check.

Not checked since c46d77fe7d.

# Callers choose a row's storage by hand
> Summary: About fifty places in the engine say whether a row goes to disk or memory, though the commit or aspect it belongs to already decides that. A wrong choice is silent. Derive it from the owner.
> Priority: low
> Tags: engine, store, ephemeral

`Tx::set_memory` and `Tx::in_class(..)` set a mode on the transaction, and `Core::memory_tx` mirrors it. The mode also decides whether the clock is saved and which work runs at the end.

Direction: a commit's rows and timers follow its header's ephemeral mark, an aspect's its key, a blob's the commit that lists it. "Did this change anything durable" becomes whether a durable row was written. Then the modes go. A row in the wrong place is lost, or outlives a restart, so add a check that compares each row's place with its owner's.

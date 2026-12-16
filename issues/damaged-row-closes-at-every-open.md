# A row damaged on disk can close the node at every open
> Summary: A store read that fails in the work after a commit closes the node. A row that fails at every read, and that this work reads each time, closes it again after each open. Read from code, not reproduced.
> Priority: low
> Tags: engine, store

`Engine::after_commit` closes on any store failure, as the step's end took its work out of memory (notes/local-store.md, Failed reads). An open heals a failure that passes. For a row damaged for good nothing sets its one thing aside, and a transaction that reads it fails each time. No peer can cause it: the store holds only what this node sealed.

Direction: say what a node does with a damaged row (tell it, and refuse what reads it), before any code.

Also owed: no test fails a read under the client port (`clients` in core/osis/src/port/serve.rs). The store's cache, 16 MB and fixed in osis, answers before the disk does.
